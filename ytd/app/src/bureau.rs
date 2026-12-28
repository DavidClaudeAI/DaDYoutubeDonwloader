//! Le bureau Windows : presse-papiers, Explorateur, démarrage avec Windows, boîte de question, notifications.

use std::path::Path;

use windows::Win32::Foundation::{HANDLE, HWND};
use windows::Win32::System::DataExchange::{CloseClipboard, EmptyClipboard, OpenClipboard, SetClipboardData};
use windows::Win32::System::Memory::{GMEM_MOVEABLE, GlobalAlloc, GlobalLock, GlobalUnlock};
use windows::Win32::System::Ole::CF_UNICODETEXT;
use windows::Win32::System::Registry::{
    HKEY, HKEY_CURRENT_USER, KEY_SET_VALUE, REG_SZ, RegCloseKey, RegCreateKeyExW, RegDeleteValueW, RegOpenKeyExW,
    RegSetValueExW, REG_OPTION_NON_VOLATILE,
};
use windows::Win32::UI::WindowsAndMessaging::{IDYES, MB_ICONQUESTION, MB_YESNO, MessageBoxW};
use windows::core::HSTRING;

use crate::journal;

/// Identité d'application des notifications (aussi déclarée par l'installeur).
pub const AUMID: &str = "YTD.YouTubeDownloader";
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

/// Déclare l'identité d'application des notifications (nom affiché), pour l'utilisateur courant.
pub fn declarer_notifications() {
    unsafe {
        let mut cle = HKEY::default();
        let chemin = format!(r"Software\Classes\AppUserModelId\{AUMID}");
        if RegCreateKeyExW(HKEY_CURRENT_USER, &HSTRING::from(chemin), None, None, REG_OPTION_NON_VOLATILE, KEY_SET_VALUE, None, &mut cle, None)
            .is_ok()
        {
            let large: Vec<u16> = "YouTube Downloader".encode_utf16().chain(Some(0)).collect();
            let octets = std::slice::from_raw_parts(large.as_ptr().cast::<u8>(), large.len() * 2);
            let _ = RegSetValueExW(cle, &HSTRING::from("DisplayName"), None, REG_SZ, Some(octets));
            let _ = RegCloseKey(cle);
        }
    }
}

fn echapper_xml(t: &str) -> String {
    t.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;").replace('\'', "&apos;")
}

/// Une notification Windows (essai L0-⑧ : identité déclarée, sans raccourci).
pub fn notifier(titre: &str, texte: &str) {
    use windows::Data::Xml::Dom::XmlDocument;
    use windows::UI::Notifications::{ToastNotification, ToastNotificationManager};
    use windows::Win32::System::WinRT::{RO_INIT_MULTITHREADED, RoInitialize};
    let r = (|| -> windows::core::Result<()> {
        unsafe {
            let _ = RoInitialize(RO_INIT_MULTITHREADED);
        }
        let xml = XmlDocument::new()?;
        xml.LoadXml(&HSTRING::from(format!(
            "<toast><visual><binding template='ToastGeneric'><text>{}</text><text>{}</text></binding></visual></toast>",
            echapper_xml(titre),
            echapper_xml(texte)
        )))?;
        let toast = ToastNotification::CreateToastNotification(&xml)?;
        ToastNotificationManager::CreateToastNotifierWithId(&HSTRING::from(AUMID))?.Show(&toast)
    })();
    if let Err(e) = r {
        journal::ecrire("logiciel", &format!("notification impossible ({e})"));
    }
}

/// Question oui / non (« Quitter pendant que la file tourne »).
pub fn demander(titre: &str, question: &str) -> bool {
    unsafe { MessageBoxW(None::<HWND>, &HSTRING::from(question), &HSTRING::from(titre), MB_YESNO | MB_ICONQUESTION) == IDYES }
}

/// Message d'erreur bloquant au démarrage (mémoire illisible, tube pris…) : une panne n'est jamais muette.
pub fn alerter(titre: &str, texte: &str) {
    use windows::Win32::UI::WindowsAndMessaging::{MB_ICONWARNING, MB_OK};
    unsafe {
        MessageBoxW(None::<HWND>, &HSTRING::from(texte), &HSTRING::from(titre), MB_OK | MB_ICONWARNING);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn xml_echappe() {
        assert_eq!(echapper_xml(r#"<a & "b">'"#), "&lt;a &amp; &quot;b&quot;&gt;&apos;");
    }
}
