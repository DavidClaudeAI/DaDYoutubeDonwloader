//! Noms et emplacements : dossier de données, tube, verrou, origine attendue de l'extension.
//!
//! `YTD_ESSAI` (lettres minuscules, chiffres, tirets ; 20 au plus) isole une instance d'essai : autre tube, autre verrou,
//! autre dossier. Il ne donne aucun droit de plus : un programme qui peut le poser tourne déjà sous le compte de David
//! (limite assumée, cadrage §6.1).

use std::path::PathBuf;

/// L'identifiant de l'extension, fixé par la clé publique `key` de son manifeste (essai L0-⑨).
pub const ID_EXTENSION: &str = "padgpenildahhcohgoicobmgcmgniocp";

pub fn origine_attendue() -> String {
    format!("chrome-extension://{ID_EXTENSION}/")
}

/// Le suffixe d'une instance d'essai, s'il est valide.
pub fn suffixe_essai() -> Option<String> {
    let s = std::env::var("YTD_ESSAI").ok()?;
    let ok = !s.is_empty() && s.len() <= 20 && s.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-');
    ok.then_some(s)
}

fn avec_suffixe(base: String) -> String {
    match suffixe_essai() {
        Some(s) => format!("{base}-essai-{s}"),
        None => base,
    }
}

/// `%LOCALAPPDATA%\YTD` (ou `YTD-essai-<suffixe>`).
pub fn dossier_donnees() -> PathBuf {
    // Jamais le dossier temporaire (partageable) : %LOCALAPPDATA%, sinon %USERPROFILE%\AppData\Local.
    let base = std::env::var_os("LOCALAPPDATA").map(PathBuf::from).unwrap_or_else(|| {
        std::env::var_os("USERPROFILE").map(|u| PathBuf::from(u).join("AppData").join("Local")).unwrap_or_default()
    });
    // Les tests unitaires n'écrivent jamais dans les vraies données (ni dans le vrai journal) de David (banc du 28/12).
    if cfg!(test) {
        return base.join("YTD-essai-tests-unitaires");
    }
    base.join(avec_suffixe("YTD".into()))
}

pub fn chemin_memoire() -> PathBuf {
    dossier_donnees().join("etat.json")
}

pub fn dossier_journal() -> PathBuf {
    dossier_donnees().join("journal")
}

pub fn nom_tube(sid: &str) -> String {
    avec_suffixe(format!(r"\\.\pipe\ytd-{sid}"))
}

pub fn nom_verrou(sid: &str) -> String {
    avec_suffixe(format!(r"Local\ytd-instance-{sid}"))
}
