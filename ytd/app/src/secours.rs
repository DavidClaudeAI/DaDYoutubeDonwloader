//! Les cookies du compte de secours (§12 D1) : gardés sur disque **chiffrés pour l'utilisateur Windows** (DPAPI) dans
//! `%LOCALAPPDATA%\YTD\secours.bin`, en clair seulement dans la copie donnée à yt-dlp le temps d'un essai (effacée sur
//! tous les chemins, et balayée au démarrage). Leurs valeurs sont déclarées au journal pour y être masquées.

use std::fs;
use std::path::{Path, PathBuf};

use windows::Win32::Foundation::{HLOCAL, LocalFree};
use windows::Win32::Security::Cryptography::{
    CRYPT_INTEGER_BLOB, CRYPTPROTECT_UI_FORBIDDEN, CryptProtectData, CryptUnprotectData,
};
use windows::core::PCWSTR;
use ytd_coeur::cookies::{self, Cookie};

use crate::{config, journal};

fn chemin() -> PathBuf {
    config::dossier_donnees().join("secours.bin")
}

fn dpapi(entree: &[u8], chiffrer: bool) -> std::io::Result<Vec<u8>> {
    let blob = CRYPT_INTEGER_BLOB { cbData: entree.len() as u32, pbData: entree.as_ptr() as *mut u8 };
    let mut sortie = CRYPT_INTEGER_BLOB::default();
    unsafe {
        if chiffrer {
            CryptProtectData(&blob, PCWSTR::null(), None, None, None, CRYPTPROTECT_UI_FORBIDDEN, &mut sortie)
        } else {
            CryptUnprotectData(&blob, None, None, None, None, CRYPTPROTECT_UI_FORBIDDEN, &mut sortie)
        }
        .map_err(std::io::Error::other)?;
        let v = std::slice::from_raw_parts(sortie.pbData, sortie.cbData as usize).to_vec();
        let _ = LocalFree(Some(HLOCAL(sortie.pbData.cast())));
        Ok(v)
    }
}

/// Garde les cookies reçus de l'extension (remplace les précédents).
pub fn garder(liste: &[Cookie]) -> std::io::Result<()> {
    journal::proteger(liste.iter().map(|c| c.valeur.clone()));
    let mut clair = cookies::en_netscape(liste).into_bytes();
    let chiffre = dpapi(&clair, true);
    // Le texte en clair ne traîne pas en mémoire après le chiffrement.
    for o in clair.iter_mut() {
        // Écriture volatile : le compilateur ne peut pas la supprimer comme inutile.
        unsafe { std::ptr::write_volatile(o, 0) };
    }
    let chiffre = chiffre?;
    fs::create_dir_all(config::dossier_donnees())?;
    let tmp = chemin().with_extension("bin.tmp");
    fs::write(&tmp, chiffre)?;
    fs::rename(&tmp, chemin())
}

/// Le texte Netscape déchiffré, s'il y a un compte de secours connecté.
fn lire() -> Option<String> {
    let chiffre = fs::read(chemin()).ok()?;
    let clair = dpapi(&chiffre, false).ok()?;
    let texte = String::from_utf8(clair).ok()?;
    // Les valeurs relues sont masquées dans le journal pour toute la vie du processus.
    journal::proteger(
        texte.lines().filter(|l| !l.starts_with("# ")).filter_map(|l| l.rsplit('\t').next().map(str::to_string)),
    );
    Some(texte)
}

/// Au démarrage : déclare au journal les valeurs gardées, pour qu'elles y soient masquées dès la première ligne.
pub fn proteger_valeurs() {
    let _ = lire();
}

/// Un compte de secours est-il connecté ?
pub fn connecte() -> bool {
    chemin().exists()
}

/// Efface le compte de secours (bouton « Effacer » des réglages, ou cookies refusés par YouTube).
pub fn effacer() -> std::io::Result<()> {
    match fs::remove_file(chemin()) {
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e),
        _ => Ok(()),
    }
}

/// Copie en clair pour un essai yt-dlp, effacée quand la garde disparaît (succès, échec, annulation, panique).
#[derive(Debug)]
pub struct CopieEssai(PathBuf);

impl CopieEssai {
    pub fn chemin(&self) -> &Path {
        &self.0
    }
}

impl Drop for CopieEssai {
    fn drop(&mut self) {
        if let Err(e) = ytd_coeur::travail::supprimer_avec_reessais(&self.0) {
            journal::ecrire("moteur", &format!("⚠️ copie de cookies NON effacée ({e})"));
        }
    }
}

/// Écrit la copie d'essai dans le dossier de travail, sous `cookies-<préfixe>.txt` (balayé au démarrage).
pub fn copie_pour_essai(dossier_travail: &Path, prefixe: &str) -> Option<CopieEssai> {
    let texte = lire()?;
    let c = dossier_travail.join(format!("{}{prefixe}.txt", ytd_coeur::travail::PREFIXE_COOKIES));
    fs::write(&c, texte).ok()?;
    Some(CopieEssai(c))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dpapi_aller_retour() {
        let c = dpapi(b"VALEUR-SENTINELLE", true).expect("chiffré");
        assert!(!c.windows(17).any(|w| w == b"VALEUR-SENTINELLE"));
        assert_eq!(dpapi(&c, false).expect("déchiffré"), b"VALEUR-SENTINELLE");
    }
}
