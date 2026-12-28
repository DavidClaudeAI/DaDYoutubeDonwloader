//! Les cookies du compte de secours (§12 D1) : gardés sur disque **chiffrés pour l'utilisateur Windows** (DPAPI) dans
//! `%LOCALAPPDATA%\YTD\secours.bin`, en clair seulement dans la copie donnée à yt-dlp le temps d'un essai (effacée sur
//! tous les chemins, et balayée au démarrage). Leurs valeurs sont déclarées au journal pour y être masquées.

use std::fs;
use std::path::PathBuf;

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
    let clair = cookies::en_netscape(liste);
    let chiffre = dpapi(clair.as_bytes(), true)?;
    fs::create_dir_all(config::dossier_donnees())?;
    let tmp = chemin().with_extension("bin.tmp");
    fs::write(&tmp, chiffre)?;
    fs::rename(&tmp, chemin())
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
