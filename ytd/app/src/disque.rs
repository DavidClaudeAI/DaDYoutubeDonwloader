//! Disque : place libre, déplacement **sans écrasement** (garantie G5), dossier de travail caché.

use std::io;
use std::path::Path;

use windows::Win32::Foundation::{ERROR_ALREADY_EXISTS, ERROR_FILE_EXISTS};
use windows::Win32::Storage::FileSystem::{
    FILE_ATTRIBUTE_HIDDEN, GetDiskFreeSpaceExW, GetFileAttributesW, MOVEFILE_WRITE_THROUGH, MoveFileExW, SetFileAttributesW,
    FILE_FLAGS_AND_ATTRIBUTES,
};
use windows::core::HSTRING;

/// Octets libres pour l'utilisateur sur le disque de `chemin`.
pub fn place_libre(chemin: &Path) -> io::Result<u64> {
    let mut libre = 0u64;
    unsafe { GetDiskFreeSpaceExW(&HSTRING::from(chemin.as_os_str()), Some(&mut libre), None, None) }
        .map_err(io::Error::other)?;
    Ok(libre)
}

/// Résultat d'un déplacement sans écrasement.
#[derive(Debug)]
pub enum Deplacement {
    Fait,
    /// Un fichier porte déjà ce nom (comparaison de Windows, donc sans tenir compte de la casse).
    NomPris,
    Echec(io::Error),
}

/// Renomme `source` en `cible` **sans** `MOVEFILE_REPLACE_EXISTING` : si `cible` existe, rien n'est touché.
/// `MOVEFILE_WRITE_THROUGH` : le renommage est sur le disque avant que la mémoire dise « rangée ».
pub fn deplacer_sans_ecraser(source: &Path, cible: &Path) -> Deplacement {
    match unsafe { MoveFileExW(&HSTRING::from(source.as_os_str()), &HSTRING::from(cible.as_os_str()), MOVEFILE_WRITE_THROUGH) } {
        Ok(()) => Deplacement::Fait,
        Err(e) if e.code() == ERROR_ALREADY_EXISTS.to_hresult() || e.code() == ERROR_FILE_EXISTS.to_hresult() => {
            Deplacement::NomPris
        }
        Err(e) => Deplacement::Echec(io::Error::other(e)),
    }
}

/// Cache le dossier de travail dans l'Explorateur (il reste visible avec « éléments masqués »).
pub fn cacher(dossier: &Path) {
    let h = HSTRING::from(dossier.as_os_str());
    unsafe {
        let a = GetFileAttributesW(&h);
        if a != u32::MAX && a & FILE_ATTRIBUTE_HIDDEN.0 == 0 {
            let _ = SetFileAttributesW(&h, FILE_FLAGS_AND_ATTRIBUTES(a | FILE_ATTRIBUTE_HIDDEN.0));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp(nom: &str) -> std::path::PathBuf {
        let d = std::env::temp_dir().join(format!("ytd-disque-{}-{nom}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).expect("temp");
        d
    }

    /// G5 : un fichier posé à la main au même nom, ou ne différant que par la casse, n'est jamais écrasé.
    #[test]
    fn g5_jamais_d_ecrasement_casse_comprise() {
        let d = temp("g5");
        std::fs::write(d.join("Titre.mp4"), b"fichier de David").expect("posé à la main");
        std::fs::write(d.join("travail.mp4"), b"nouveau").expect("travail");
        assert!(matches!(deplacer_sans_ecraser(&d.join("travail.mp4"), &d.join("Titre.mp4")), Deplacement::NomPris));
        assert!(matches!(deplacer_sans_ecraser(&d.join("travail.mp4"), &d.join("titre.MP4")), Deplacement::NomPris));
        assert_eq!(std::fs::read(d.join("Titre.mp4")).expect("intact"), b"fichier de David");
        assert!(matches!(deplacer_sans_ecraser(&d.join("travail.mp4"), &d.join("Titre (2).mp4")), Deplacement::Fait));
        assert_eq!(std::fs::read(d.join("Titre (2).mp4")).expect("rangé"), b"nouveau");
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn place_libre_lisible() {
        assert!(place_libre(&std::env::temp_dir()).expect("place") > 0);
    }
}
