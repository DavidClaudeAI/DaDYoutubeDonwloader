//! Le journal : `%LOCALAPPDATA%\YTD\journal\ytd-AAAA-MM-JJ.txt`, gardé 14 jours (cadrage §6.4).
//! Règles : jamais le contenu d'un message de l'extension, jamais une valeur de cookie ; les appelants n'écrivent que
//! des types, des identifiants et des messages d'erreur de programmes, filtrés par [`masquer`].

use std::fs::{self, OpenOptions};
use std::io::Write;
use std::sync::{Mutex, OnceLock};

use crate::config;

const JOURS_GARDES: u64 = 14;

/// Valeurs connues à masquer partout (valeurs des cookies du compte de secours).
fn secrets() -> &'static Mutex<Vec<String>> {
    static S: OnceLock<Mutex<Vec<String>>> = OnceLock::new();
    S.get_or_init(|| Mutex::new(Vec::new()))
}

/// Déclare des valeurs à ne jamais écrire (masquage par valeur connue, pas par motif).
pub fn proteger(valeurs: impl IntoIterator<Item = String>) {
    let mut s = secrets().lock().unwrap_or_else(|e| e.into_inner());
    for v in valeurs {
        if v.len() >= 6 && !s.contains(&v) {
            s.push(v);
        }
    }
}

pub fn masquer(texte: &str) -> String {
    let s = secrets().lock().unwrap_or_else(|e| e.into_inner());
    let mut t = texte.to_string();
    for v in s.iter() {
        if t.contains(v.as_str()) {
            t = t.replace(v.as_str(), "[masqué]");
        }
    }
    t
}

/// Écrit une ligne. `qui` : « logiciel », « relais », « moteur »…
pub fn ecrire(qui: &str, ligne: &str) {
    let (date, heure) = crate::systeme::date_heure_locales();
    let d = config::dossier_journal();
    if fs::create_dir_all(&d).is_err() {
        return;
    }
    if let Ok(mut f) = OpenOptions::new().create(true).append(true).open(d.join(format!("ytd-{date}.txt"))) {
        let _ = writeln!(f, "{heure} [{qui} {}] {}", std::process::id(), masquer(ligne));
    }
}

/// Efface les journaux de plus de 14 jours.
pub fn nettoyer() {
    let Ok(entrees) = fs::read_dir(config::dossier_journal()) else { return };
    let limite = std::time::Duration::from_secs(JOURS_GARDES * 24 * 3600);
    for e in entrees.flatten() {
        let vieux = e.metadata().and_then(|m| m.modified()).ok().and_then(|t| t.elapsed().ok()).is_some_and(|a| a > limite);
        let nom = e.file_name().to_string_lossy().into_owned();
        if vieux && nom.starts_with("ytd-") && nom.ends_with(".txt") {
            let _ = fs::remove_file(e.path());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn g9_masquage_par_valeur_connue() {
        proteger(["VALEUR-SENTINELLE-JOURNAL".to_string(), "court".to_string()]);
        assert_eq!(masquer("erreur avec VALEUR-SENTINELLE-JOURNAL dedans"), "erreur avec [masqué] dedans");
        assert_eq!(masquer("un mot court reste"), "un mot court reste", "valeurs trop courtes ignorées");
    }
}
