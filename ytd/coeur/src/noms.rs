//! Noms de fichiers et de dossiers acceptés par Windows (garantie G6).
//!
//! Règles : caractères interdits `< > : " / \ | ? *`, caractères de contrôle et caractères invisibles de mise en forme
//! retirés ; espaces multiples ramenés à une seule (**les espaces sont gardées**, comme le titre affiché) ; ni point ni
//! espace aux extrémités ; noms réservés de Windows (`CON`, `NUL`, `COM1`…, y compris suivis d'une extension) refusés ;
//! coupe par caractère entier (jamais au milieu d'un emoji) ; longueur contrôlée sur le **chemin complet** (200
//! caractères au plus : Resolve et l'Explorateur n'aiment pas les chemins plus longs). Si le titre ne laisse rien,
//! repli sur `youtube_<id>`.

use std::path::{Path, PathBuf};

use crate::video_id::VideoId;

/// Longueur maximale d'un chemin complet de fichier rangé, en caractères.
pub const CHEMIN_MAX: usize = 200;
/// Place gardée pour un suffixe de doublon « (99) ».
const RESERVE_DOUBLON: usize = 5;
/// Longueur maximale d'un nom de projet (et donc de son dossier).
pub const NOM_PROJET_MAX: usize = 80;

/// Caractères invisibles de mise en forme (catégorie Unicode Cf) : la bibliothèque standard ne donne pas la catégorie,
/// d'où cette liste des plages assignées.
fn est_mise_en_forme(c: char) -> bool {
    matches!(c as u32,
        0x00AD | 0x0600..=0x0605 | 0x061C | 0x06DD | 0x070F | 0x0890..=0x0891 | 0x08E2 | 0x180E
        | 0x200B..=0x200F | 0x202A..=0x202E | 0x2060..=0x2064 | 0x2066..=0x206F | 0xFEFF | 0xFFF9..=0xFFFB
        | 0x110BD | 0x110CD | 0x13430..=0x1343F | 0x1BCA0..=0x1BCA3 | 0x1D173..=0x1D17A | 0xE0001 | 0xE0020..=0xE007F)
}

fn interdit(c: char) -> bool {
    matches!(c, '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*') || (c.is_control() && !c.is_whitespace())
        || est_mise_en_forme(c)
}

fn reserve_windows(nom: &str) -> bool {
    // Windows réserve le nom avant le premier point, espaces finales ignorées : « CON.mp4 », « nul .txt ».
    let racine = nom.split('.').next().unwrap_or("").trim_end().to_ascii_uppercase();
    matches!(racine.as_str(), "CON" | "PRN" | "AUX" | "NUL")
        || ((racine.starts_with("COM") || racine.starts_with("LPT"))
            && racine.chars().count() == 4
            && racine.chars().nth(3).is_some_and(|c| matches!(c, '1'..='9' | '¹' | '²' | '³')))
}

/// Nettoie un texte libre (titre, nom de projet) en nom acceptable, coupé à `max` caractères. Vide si rien ne reste.
pub fn nettoyer(texte: &str, max: usize) -> String {
    let mut propre = String::with_capacity(texte.len());
    let mut espace = false;
    for c in texte.chars() {
        if c.is_whitespace() {
            espace = true;
            continue;
        }
        if interdit(c) {
            continue;
        }
        if espace && !propre.is_empty() {
            propre.push(' ');
        }
        espace = false;
        propre.push(c);
    }
    let coupe: String = propre.chars().take(max).collect();
    let net = coupe.trim_matches(|c: char| c == '.' || c == ' ').to_string();
    if net.is_empty() || reserve_windows(&net) { String::new() } else { net }
}

/// Le nom de repli, fait uniquement de caractères sûrs.
pub fn nom_de_repli(id: &VideoId) -> String {
    format!("youtube_{id}")
}

/// Le nom de base (sans extension) du fichier rangé, pour que `dossier\<nom> (99).<ext>` tienne dans [`CHEMIN_MAX`].
pub fn nom_de_base(titre: &str, id: &VideoId, dossier: &Path, extension: &str) -> String {
    nom_de_base_passage(titre, id, dossier, extension, None)
}

/// Pareil, avec le suffixe d'un passage (`[12m34-12m39]`) : réservé dans le budget et ajouté **après** la coupe du titre,
/// pour ne jamais être tronqué (cadrage passage, règle 8).
pub fn nom_de_base_passage(titre: &str, id: &VideoId, dossier: &Path, extension: &str, suffixe: Option<&str>) -> String {
    let ajout = suffixe.map_or(0, |s| s.chars().count() + 1);
    let fixe = dossier.as_os_str().to_string_lossy().chars().count() + 1 + 1 + extension.chars().count() + ajout;
    let budget = CHEMIN_MAX.saturating_sub(fixe + RESERVE_DOUBLON).max(12);
    let nom = nettoyer(titre, budget);
    let nom = if nom.is_empty() { nom_de_repli(id).chars().take(budget.max(19)).collect() } else { nom };
    match suffixe {
        Some(s) => format!("{nom} {s}"),
        None => nom,
    }
}

/// Les noms à essayer dans l'ordre : `base.ext`, `base (2).ext`, `base (3).ext`… (jamais d'écrasement, G5).
pub fn candidats(base: &str, extension: &str) -> impl Iterator<Item = String> {
    let (base, extension) = (base.to_string(), extension.to_string());
    (1..=99u32).map(move |n| if n == 1 { format!("{base}.{extension}") } else { format!("{base} ({n}).{extension}") })
}

/// Le dossier proposé pour un nouveau projet : `<dossier des montages>\<nom>`, sans sous-dossier imposé (banc du
/// 28/12 : David ne nomme pas toujours ce dossier « Sources » ; pour un autre, il le choisit lui-même).
pub fn dossier_propose(montages: &Path, nom_projet: &str) -> PathBuf {
    montages.join(nom_projet)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn id() -> VideoId {
        VideoId::nouveau("ZFtY0ZWHlec").expect("valide")
    }

    /// Ce que Windows ou l'Explorateur refuseraient.
    fn windows_refuserait(nom: &str) -> bool {
        nom.is_empty()
            || nom.chars().any(interdit)
            || nom.starts_with(' ')
            || nom.ends_with(' ')
            || nom.ends_with('.')
            || reserve_windows(nom)
    }

    #[test]
    fn le_titre_du_24_11_garde_ses_espaces() {
        let n = nettoyer("Meet Wild Hornets - Ukrainian FPV Manufacture | @69thSniffingBrigade", 200);
        assert_eq!(n, "Meet Wild Hornets - Ukrainian FPV Manufacture @69thSniffingBrigade");
    }

    #[test]
    fn caracteres_interdits_et_invisibles_retires() {
        assert_eq!(nettoyer("Test: \"quotes\" <tags> & more?", 200), "Test quotes tags & more");
        assert_eq!(nettoyer("Drone\u{200B}\u{200F}test\u{2066} fin", 200), "Dronetest fin");
        assert_eq!(nettoyer("Tabulation\tet\nretour", 200), "Tabulation et retour");
        assert_eq!(nettoyer("\u{202E}à l'envers", 200), "à l'envers");
    }

    #[test]
    fn points_et_espaces_aux_extremites_retires() {
        assert_eq!(nettoyer("Episode 12...", 200), "Episode 12");
        assert_eq!(nettoyer("...caché", 200), "caché");
        assert_eq!(nettoyer("  espaces autour  ", 200), "espaces autour");
    }

    #[test]
    fn noms_reserves_refuses_meme_avec_extension() {
        for r in ["CON", "nul", "Com1", "LPT9", "CON.mp4", "nul .txt", "COM²"] {
            assert_eq!(nettoyer(r, 200), "", "{r}");
        }
        assert_eq!(nettoyer("CONTROLE", 200), "CONTROLE");
        assert_eq!(nettoyer("COM10", 200), "COM10");
    }

    #[test]
    fn la_coupe_ne_separe_jamais_un_emoji() {
        let titre = format!("{}🚁🚁", "a".repeat(99));
        let n = nettoyer(&titre, 100);
        assert_eq!(n.chars().count(), 100);
        assert!(n.ends_with('🚁'));
    }

    #[test]
    fn titre_vide_donne_le_repli() {
        let d = Path::new(r"D:\Montages\Vidéo 18\Sources");
        assert_eq!(nom_de_base("", &id(), d, "mp4"), "youtube_ZFtY0ZWHlec");
        assert_eq!(nom_de_base("|||???", &id(), d, "mp4"), "youtube_ZFtY0ZWHlec");
        assert_eq!(nom_de_base("CON", &id(), d, "mp4"), "youtube_ZFtY0ZWHlec");
        assert_eq!(nom_de_base_passage("CON", &id(), d, "mp4", Some("[1m00-1m05]")), "youtube_ZFtY0ZWHlec [1m00-1m05]");
    }

    #[test]
    fn le_chemin_complet_tient_dans_200_caracteres_meme_avec_un_doublon() {
        let d = Path::new(r"D:\Montages\Une chaîne assez longue\Vidéo 18 — le grand comparatif\Sources");
        let base = nom_de_base(&"Titre très long ".repeat(30), &id(), d, "mp4");
        let pire = candidats(&base, "mp4").nth(98).expect("99e candidat");
        let chemin = d.join(pire);
        assert!(chemin.as_os_str().to_string_lossy().chars().count() <= CHEMIN_MAX);
    }

    #[test]
    fn dossier_profond_donne_quand_meme_un_nom_valide() {
        let d = PathBuf::from(format!(r"D:\{}", "dossier\\".repeat(20)));
        let base = nom_de_base("Un titre normal", &id(), &d, "mp4");
        assert!(!windows_refuserait(&base), "{base}");
        assert!(base.chars().count() >= 12);
    }

    #[test]
    fn des_titres_varies_donnent_toujours_un_nom_accepte() {
        let d = Path::new(r"D:\M\Sources");
        for t in [
            "Ми сидимо в окопі | Пілоти БПЛА", "Test: \"quotes\" <tags> & more?", "  espaces  ", "\u{202E}x",
            "a\u{0000}b", ". . .", "🚁", "nul", "a.b.c.", "\u{FEFF}titre", "~tilde~",
        ] {
            let b = nom_de_base(t, &id(), d, "mp4");
            assert!(!windows_refuserait(&b), "{t:?} → {b:?}");
        }
    }

    #[test]
    fn candidats_sans_ecrasement() {
        let v: Vec<String> = candidats("Titre", "mp4").take(3).collect();
        assert_eq!(v, ["Titre.mp4", "Titre (2).mp4", "Titre (3).mp4"]);
    }

    #[test]
    fn dossier_propose_suit_la_regle() {
        assert_eq!(
            dossier_propose(Path::new(r"D:\Montages"), "Vidéo 19"),
            PathBuf::from(r"D:\Montages\Vidéo 19")
        );
    }

    #[test]
    fn le_suffixe_du_passage_n_est_jamais_tronque() {
        let d = Path::new(r"D:\Montages\Vidéo 18");
        let base = nom_de_base_passage(&"Titre très long ".repeat(30), &id(), d, "mp4", Some("[1h02m34-1h02m39]"));
        assert!(base.ends_with(" [1h02m34-1h02m39]"));
        let chemin = d.join(format!("{base} (99).mp4"));
        assert!(chemin.as_os_str().to_string_lossy().chars().count() <= CHEMIN_MAX);
        assert_eq!(nom_de_base_passage("Un titre", &id(), d, "mp4", Some("[12m34-fin]")), "Un titre [12m34-fin]");
    }
}
