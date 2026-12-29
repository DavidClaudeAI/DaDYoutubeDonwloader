//! Le bureau Windows : presse-papiers, Explorateur, démarrage avec Windows, alerte de démarrage, lancement de Brave pour
//! reconnecter le compte de secours. Questions et notifications
//! sont des fenêtres du logiciel (banc du 28/12), plus celles de Windows.

use std::path::{Path, PathBuf};

use windows::Win32::Foundation::{HANDLE, HWND};
use windows::Win32::System::DataExchange::{CloseClipboard, EmptyClipboard, OpenClipboard, SetClipboardData};
use windows::Win32::System::Memory::{GMEM_MOVEABLE, GlobalAlloc, GlobalLock, GlobalUnlock};
use windows::Win32::System::Ole::CF_UNICODETEXT;
use windows::Win32::System::Registry::{
    HKEY, HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, KEY_SET_VALUE, REG_SZ, RRF_RT_REG_SZ, RegCloseKey, RegCreateKeyExW,
    RegDeleteValueW, RegGetValueW, RegOpenKeyExW, RegSetValueExW, REG_OPTION_NON_VOLATILE,
};
use windows::Win32::UI::WindowsAndMessaging::MessageBoxW;
use windows::core::{HSTRING, PCWSTR};

use crate::journal;

const CLE_RUN: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
const NOM_RUN: &str = "YouTube Downloader";

/// Met un texte dans le presse-papiers.
pub fn copier(texte: &str) -> Result<(), String> {
    let large: Vec<u16> = texte.replace('\n', "\r\n").encode_utf16().chain(Some(0)).collect();
    unsafe {
        OpenClipboard(None).map_err(|e| e.to_string())?;
        let r = (|| -> Result<(), String> {
            EmptyClipboard().map_err(|e| e.to_string())?;
            let mem = GlobalAlloc(GMEM_MOVEABLE, large.len() * 2).map_err(|e| e.to_string())?;
            let p = GlobalLock(mem) as *mut u16;
            if p.is_null() {
                return Err("mémoire du presse-papiers indisponible".into());
            }
            std::ptr::copy_nonoverlapping(large.as_ptr(), p, large.len());
            let _ = GlobalUnlock(mem);
            SetClipboardData(u32::from(CF_UNICODETEXT.0), Some(HANDLE(mem.0))).map_err(|e| e.to_string())?;
            Ok(())
        })();
        let _ = CloseClipboard();
        r
    }
}

/// Ouvre un dossier (ou montre un fichier) dans l'Explorateur.
pub fn ouvrir_dans_explorateur(chemin: &Path) {
    let mut c = std::process::Command::new("explorer.exe");
    if chemin.is_file() {
        c.arg(format!("/select,{}", chemin.display()));
    } else {
        c.arg(chemin);
    }
    if let Err(e) = c.spawn() {
        journal::ecrire("logiciel", &format!("Explorateur impossible à ouvrir ({e})"));
    }
}

/// Ouvre un fichier avec son programme habituel (le Bloc-notes pour `sources.txt`).
pub fn ouvrir_fichier(chemin: &Path) {
    let _ = std::process::Command::new("notepad.exe").arg(chemin).spawn();
}

/// Lancement avec Windows : la clé `Run` de l'utilisateur, avec `--demarrage` (icône seulement, pas de fenêtre).
pub fn demarrage_windows(actif: bool) -> Result<(), String> {
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    unsafe {
        let mut cle = HKEY::default();
        let r = if actif {
            RegCreateKeyExW(HKEY_CURRENT_USER, &HSTRING::from(CLE_RUN), None, None, REG_OPTION_NON_VOLATILE, KEY_SET_VALUE, None, &mut cle, None)
        } else {
            RegOpenKeyExW(HKEY_CURRENT_USER, &HSTRING::from(CLE_RUN), None, KEY_SET_VALUE, &mut cle)
        };
        if r.is_err() {
            return Err(format!("clé de démarrage inaccessible ({r:?})"));
        }
        let res = if actif {
            let valeur = format!("\"{}\" --demarrage", exe.display());
            let large: Vec<u16> = valeur.encode_utf16().chain(Some(0)).collect();
            let octets = std::slice::from_raw_parts(large.as_ptr().cast::<u8>(), large.len() * 2);
            RegSetValueExW(cle, &HSTRING::from(NOM_RUN), None, REG_SZ, Some(octets))
        } else {
            let r = RegDeleteValueW(cle, &HSTRING::from(NOM_RUN));
            if r.0 == 2 { windows::Win32::Foundation::ERROR_SUCCESS } else { r }
        };
        let _ = RegCloseKey(cle);
        if res.is_err() { Err(format!("démarrage avec Windows non réglé ({res:?})")) } else { Ok(()) }
    }
}

/// Message d'erreur bloquant au démarrage (mémoire illisible, tube pris…) : une panne n'est jamais muette.
pub fn alerter(titre: &str, texte: &str) {
    use windows::Win32::UI::WindowsAndMessaging::{MB_ICONWARNING, MB_OK};
    unsafe {
        MessageBoxW(None::<HWND>, &HSTRING::from(texte), &HSTRING::from(titre), MB_OK | MB_ICONWARNING);
    }
}

/// Où Windows dit que Brave est installé (« App Paths », utilisateur puis machine). Seul un `brave.exe` qui existe est
/// rendu.
fn chemin_brave() -> Option<PathBuf> {
    const CLE: &str = r"Software\Microsoft\Windows\CurrentVersion\App Paths\brave.exe";
    for racine in [HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE] {
        let mut tampon = vec![0u16; 1024];
        let mut taille = (tampon.len() * 2) as u32;
        let r = unsafe {
            RegGetValueW(racine, &HSTRING::from(CLE), PCWSTR::null(), RRF_RT_REG_SZ, None, Some(tampon.as_mut_ptr().cast()), Some(&mut taille))
        };
        if r.is_err() {
            continue;
        }
        let n = (taille as usize / 2).saturating_sub(1).min(tampon.len());
        let chemin = PathBuf::from(String::from_utf16_lossy(&tampon[..n]).trim_matches('"'));
        let bon_nom = chemin.file_name().is_some_and(|f| f.eq_ignore_ascii_case("brave.exe"));
        if bon_nom && chemin.is_file() {
            return Some(chemin);
        }
    }
    None
}

/// La page de connexion Google pour YouTube, qui revient sur YouTube avec la marque que l'extension reconnaît
/// (`ytd_secours=1`) : c'est à ce retour qu'elle sait que la connexion est faite. Adresse fixe, sans aucune donnée.
pub const URL_CONNEXION_SECOURS: &str =
    "https://accounts.google.com/ServiceLogin?service=youtube&continue=https%3A%2F%2Fwww.youtube.com%2F%3Fytd_secours%3D1";

/// Ouvre une fenêtre privée de Brave sur la page de connexion du compte de secours. Brave déjà lancé : la fenêtre
/// s'ouvre dans l'instance en cours ; fermé : il démarre (l'extension, autorisée en navigation privée, fait la suite).
pub fn ouvrir_connexion_secours() -> Result<(), String> {
    let brave = chemin_brave().ok_or("Brave est introuvable sur ce PC : connecte le compte de secours depuis l'extension.")?;
    std::process::Command::new(&brave)
        .args(["--incognito", URL_CONNEXION_SECOURS])
        .spawn()
        .map(|_| journal::ecrire("logiciel", "fenêtre privée de Brave ouverte pour le compte de secours"))
        .map_err(|e| format!("Brave ne s'est pas lancé ({e})."))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn la_page_de_connexion_revient_sur_youtube_avec_la_marque_de_l_extension() {
        // Doit rester identique à URL_CONNEXION de extension/background.js.
        assert!(URL_CONNEXION_SECOURS.starts_with("https://accounts.google.com/ServiceLogin?service=youtube&continue="));
        assert!(URL_CONNEXION_SECOURS.ends_with("https%3A%2F%2Fwww.youtube.com%2F%3Fytd_secours%3D1"));
        let js = include_str!("../../extension/background.js");
        assert!(js.contains(r#"encodeURIComponent("https://www.youtube.com/?ytd_secours=1")"#));
    }
}
