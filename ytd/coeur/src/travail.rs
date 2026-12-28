//! Le dossier de travail `<dossier du projet>\.ytd-en-cours\` (cadrage §6.3, garantie G13).
//!
//! Les fichiers de travail portent un nom fondé sur **l'identifiant de la vidéo et la clé de la ligne**, jamais sur le
//! titre. Au démarrage, ne sont effacés que les fichiers qu'aucune ligne ne référence, et les copies de cookies (qui ne
//! doivent jamais survivre). Rien n'est effacé hors de ce dossier ; aucun lien (symbolique ou jonction) n'est suivi ni
//! effacé ; aucun sous-dossier n'est parcouru.

use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::Duration;

use crate::memoire::{Etape, Ligne, Memoire};

pub const DOSSIER_TRAVAIL: &str = ".ytd-en-cours";
/// Préfixe des copies de cookies données à yt-dlp (§6.5) : toujours balayées.
pub const PREFIXE_COOKIES: &str = "cookies-";

pub fn dossier_travail(dossier_projet: &Path) -> PathBuf {
    dossier_projet.join(DOSSIER_TRAVAIL)
}

/// Le préfixe des fichiers de travail d'une ligne : `<id>-<clé>`.
pub fn prefixe(ligne: &Ligne) -> String {
    format!("{}-{}", ligne.video, ligne.cle)
}

/// Les fichiers de travail d'une ligne gardent-ils une raison d'exister ?
fn garde_ses_fichiers(e: Etape) -> bool {
    !matches!(e, Etape::Rangee | Etape::Annulee)
}

impl Memoire {
    /// Les préfixes encore référencés dans un projet.
    pub fn prefixes_references(&self, projet: &str) -> HashSet<String> {
        self.lignes.iter().filter(|l| l.projet == projet && garde_ses_fichiers(l.etape)).map(prefixe).collect()
    }
}

/// Un lien symbolique ou une jonction (point d'analyse), jamais suivi.
#[cfg(windows)]
pub fn est_un_lien(m: &fs::Metadata) -> bool {
    use std::os::windows::fs::MetadataExt;
    const FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x400;
    m.file_type().is_symlink() || m.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0
}
#[cfg(not(windows))]
pub fn est_un_lien(m: &fs::Metadata) -> bool {
    m.file_type().is_symlink()
}

/// Efface un fichier en réessayant tant que Windows le verrouille (10 × 200 ms, comme `server.js`).
pub fn supprimer_avec_reessais(chemin: &Path) -> std::io::Result<()> {
    let mut derniere = None;
    for _ in 0..10 {
        match fs::remove_file(chemin) {
            Ok(()) => return Ok(()),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(()),
            Err(e) => derniere = Some(e),
        }
        std::thread::sleep(Duration::from_millis(200));
    }
    Err(derniere.unwrap_or_else(|| std::io::Error::other("suppression impossible")))
}

/// Ce que le balayage a fait, pour le journal.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Balayage {
    pub effaces: Vec<String>,
    pub ignores: Vec<String>,
    pub echecs: Vec<String>,
}

/// Balaye le dossier de travail : efface les fichiers non référencés et toutes les copies de cookies. Ne touche ni aux
/// liens, ni aux sous-dossiers. Le dossier de travail lui-même ne doit pas être un lien.
pub fn balayer(dossier_travail: &Path, references: &HashSet<String>) -> Balayage {
    let mut b = Balayage::default();
    match fs::symlink_metadata(dossier_travail) {
        Ok(m) if m.is_dir() && !est_un_lien(&m) => {}
        Ok(_) => {
            b.ignores.push(format!("{} n'est pas un vrai dossier", dossier_travail.display()));
            return b;
        }
        Err(_) => return b,
    }
    let Ok(entrees) = fs::read_dir(dossier_travail) else { return b };
    for e in entrees.flatten() {
        let nom = e.file_name().to_string_lossy().into_owned();
        let Ok(m) = fs::symlink_metadata(e.path()) else { continue };
        if est_un_lien(&m) || m.is_dir() {
            b.ignores.push(nom);
            continue;
        }
        let reference = !nom.starts_with(PREFIXE_COOKIES)
            && references.iter().any(|p| nom.starts_with(&format!("{p}.")));
        if reference {
            continue;
        }
        match supprimer_avec_reessais(&e.path()) {
            Ok(()) => b.effaces.push(nom),
            Err(err) => b.echecs.push(format!("{nom} ({err})")),
        }
    }
    b
}

/// Efface tous les fichiers de travail d'une ligne (annulation, retrait). Mêmes précautions que [`balayer`].
pub fn effacer_ligne(dossier_travail: &Path, ligne: &Ligne) -> Balayage {
    effacer_ligne_sauf(dossier_travail, ligne, None)
}

/// Comme [`effacer_ligne`], en gardant un fichier (la source rendue par yt-dlp : les restes d'un essai précédent, comme
/// une image seule, ne doivent jamais être pris pour la source — revue n° 2).
pub fn effacer_ligne_sauf(dossier_travail: &Path, ligne: &Ligne, garder: Option<&str>) -> Balayage {
    let mut b = Balayage::default();
    match fs::symlink_metadata(dossier_travail) {
        Ok(m) if m.is_dir() && !est_un_lien(&m) => {}
        _ => return b,
    }
    let Ok(entrees) = fs::read_dir(dossier_travail) else { return b };
    let p = format!("{}.", prefixe(ligne));
    let cookies = format!("{PREFIXE_COOKIES}{}.", prefixe(ligne));
    for e in entrees.flatten() {
        let nom = e.file_name().to_string_lossy().into_owned();
        if !(nom.starts_with(&p) || nom.starts_with(&cookies)) || garder.is_some_and(|g| g.eq_ignore_ascii_case(&nom)) {
            continue;
        }
        let Ok(m) = fs::symlink_metadata(e.path()) else { continue };
        if est_un_lien(&m) || m.is_dir() {
            b.ignores.push(nom);
            continue;
        }
        match supprimer_avec_reessais(&e.path()) {
            Ok(()) => b.effaces.push(nom),
            Err(err) => b.echecs.push(format!("{nom} ({err})")),
        }
    }
    b
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::memoire::tests::Temp;

    fn ecrire(d: &Path, nom: &str) {
        fs::write(d.join(nom), b"x").expect("écrire");
    }

    #[test]
    fn efface_le_non_reference_et_les_cookies_seulement() {
        let t = Temp::nouveau("balayage");
        let d = t.0.join(DOSSIER_TRAVAIL);
        fs::create_dir_all(&d).expect("dossier");
        ecrire(&d, "aaaaaaaaaaa-1.source.webm.part");
        ecrire(&d, "aaaaaaaaaaa-1.mp4");
        ecrire(&d, "bbbbbbbbbbb-2.source.webm");
        ecrire(&d, "cookies-aaaaaaaaaaa-1.txt");
        let refs: HashSet<String> = ["aaaaaaaaaaa-1".to_string()].into();
        let mut b = balayer(&d, &refs);
        b.effaces.sort();
        assert_eq!(b.effaces, ["bbbbbbbbbbb-2.source.webm", "cookies-aaaaaaaaaaa-1.txt"]);
        assert!(d.join("aaaaaaaaaaa-1.mp4").exists());
    }

    #[test]
    fn un_prefixe_proche_n_est_pas_confondu() {
        let t = Temp::nouveau("prefixe");
        let d = t.0.join(DOSSIER_TRAVAIL);
        fs::create_dir_all(&d).expect("dossier");
        ecrire(&d, "aaaaaaaaaaa-12.mp4");
        let refs: HashSet<String> = ["aaaaaaaaaaa-1".to_string()].into();
        assert_eq!(balayer(&d, &refs).effaces, ["aaaaaaaaaaa-12.mp4"]);
    }

    /// G13 : une jonction posée dans le dossier de travail n'est ni suivie ni effacée, et sa cible reste intacte.
    #[cfg(windows)]
    #[test]
    fn g13_jonction_non_suivie() {
        let t = Temp::nouveau("jonction");
        let cible = t.0.join("precieux");
        fs::create_dir_all(&cible).expect("cible");
        ecrire(&cible, "film.mp4");
        let d = t.0.join(DOSSIER_TRAVAIL);
        fs::create_dir_all(&d).expect("dossier");
        let lien = d.join("piege");
        let s = std::process::Command::new("cmd")
            .args(["/C", "mklink", "/J"])
            .arg(&lien)
            .arg(&cible)
            .output()
            .expect("mklink");
        assert!(s.status.success(), "jonction non créée");
        let b = balayer(&d, &HashSet::new());
        assert!(b.effaces.is_empty());
        assert_eq!(b.ignores, ["piege"]);
        assert!(cible.join("film.mp4").exists());
    }

    /// G13 : si le dossier de travail lui-même est une jonction, rien n'est touché.
    #[cfg(windows)]
    #[test]
    fn g13_dossier_de_travail_jonction_refuse() {
        let t = Temp::nouveau("jonction2");
        let cible = t.0.join("ailleurs");
        fs::create_dir_all(&cible).expect("cible");
        ecrire(&cible, "film.mp4");
        let d = t.0.join(DOSSIER_TRAVAIL);
        let s = std::process::Command::new("cmd")
            .args(["/C", "mklink", "/J"])
            .arg(&d)
            .arg(&cible)
            .output()
            .expect("mklink");
        assert!(s.status.success());
        let b = balayer(&d, &HashSet::new());
        assert!(b.effaces.is_empty());
        assert!(cible.join("film.mp4").exists());
    }

    #[test]
    fn effacer_une_ligne_ne_touche_pas_aux_autres() {
        let t = Temp::nouveau("ligne");
        let d = t.0.join(DOSSIER_TRAVAIL);
        fs::create_dir_all(&d).expect("dossier");
        ecrire(&d, "aaaaaaaaaaa-1.source.webm.part");
        ecrire(&d, "aaaaaaaaaaa-1.mp4");
        ecrire(&d, "bbbbbbbbbbb-2.mp4");
        let mut m = Memoire::default();
        let p = m.creer_projet("P", Some(r"D:\P"), 0, |_| Ok(())).expect("p");
        m.ajouter(crate::video_id::VideoId::nouveau("aaaaaaaaaaa").expect("id"), &p, false, 0).expect("ajout");
        let l = m.ligne(1).expect("ligne").clone();
        let mut b = effacer_ligne(&d, &l);
        b.effaces.sort();
        assert_eq!(b.effaces, ["aaaaaaaaaaa-1.mp4", "aaaaaaaaaaa-1.source.webm.part"]);
        assert!(d.join("bbbbbbbbbbb-2.mp4").exists());
    }

    #[test]
    fn effacer_en_gardant_la_vraie_source() {
        let t = Temp::nouveau("sauf");
        let d = t.0.join(DOSSIER_TRAVAIL);
        fs::create_dir_all(&d).expect("dossier");
        ecrire(&d, "aaaaaaaaaaa-1.source.f401.mp4");
        ecrire(&d, "aaaaaaaaaaa-1.source.mkv");
        let mut m = Memoire::default();
        let p = m.creer_projet("P", Some(r"D:\P"), 0, |_| Ok(())).expect("p");
        m.ajouter(crate::video_id::VideoId::nouveau("aaaaaaaaaaa").expect("id"), &p, false, 0).expect("ajout");
        let l = m.ligne(1).expect("ligne").clone();
        let b = effacer_ligne_sauf(&d, &l, Some("aaaaaaaaaaa-1.source.mkv"));
        assert_eq!(b.effaces, ["aaaaaaaaaaa-1.source.f401.mp4"]);
        assert!(d.join("aaaaaaaaaaa-1.source.mkv").exists());
    }

    #[test]
    fn references_d_un_projet() {
        let mut m = Memoire::default();
        let p = m.creer_projet("P", Some(r"D:\P"), 0, |_| Ok(())).expect("p");
        m.ajouter(crate::video_id::VideoId::nouveau("aaaaaaaaaaa").expect("id"), &p, false, 0).expect("1");
        m.ajouter(crate::video_id::VideoId::nouveau("bbbbbbbbbbb").expect("id"), &p, false, 0).expect("2");
        m.annuler(2).expect("annulée");
        assert_eq!(m.prefixes_references(&p), ["aaaaaaaaaaa-1".to_string()].into());
    }
}
