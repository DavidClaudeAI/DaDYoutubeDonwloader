//! Les toasts de YTD (banc du 28/12) : de petites fenêtres en bas à droite de l'écran, cliquables, qui remplacent les
//! notifications Windows. Ici, la partie sans fenêtre : ce qu'on annonce, comment plusieurs annonces se regroupent, le
//! texte affiché, où cliquer mène, et la place de chaque toast dans la pile. L'affichage vit dans `fenetre.rs`.

use std::time::Duration;

/// Ce qui mérite un toast.
#[derive(Debug, Clone, PartialEq)]
pub enum Annonce {
    /// Une vidéo arrivée de l'extension est dans la file.
    Ajoutee { projet_id: String, projet: String, position: usize },
    /// Une vidéo est rangée dans le dossier de son projet.
    Rangee { projet_id: String, projet: String, titre: String },
    /// Une vidéo s'est arrêtée sur une erreur.
    Erreur { projet_id: String, titre: String, message: String },
    /// Un projet créé depuis « Choisir un autre dossier… » du popup ; `video` : son rang dans la file, ou pourquoi elle
    /// n'a pas été ajoutée (rien si aucune vidéo n'était ouverte).
    ProjetCree { projet_id: String, nom: String, dossier: String, video: Option<Result<usize, String>> },
    /// Le projet demandé depuis le popup n'a pas pu être créé.
    ProjetNonCree { nom: String, raison: String },
}

/// La couleur de la barre de gauche (maquette, planche 4).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Teinte {
    Ajout,
    Rangee,
    Erreur,
}

/// Où mène un clic sur le toast : un projet, et l'onglet de sa liste (0 tout, 2 rangés, 3 erreurs).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Cible {
    pub projet_id: Option<String>,
    pub onglet: i32,
}

/// Ce que montre un toast.
#[derive(Debug, Clone, PartialEq)]
pub struct Rendu {
    pub titre: String,
    pub texte: String,
    pub teinte: Teinte,
    pub cible: Cible,
    pub duree: Duration,
}

/// Toasts visibles en même temps ; au-delà, le plus ancien s'efface.
pub const PILE_MAX: usize = 3;
/// Taille d'un toast et écarts, en pixels logiques (maquette, planche 4).
pub const LARGEUR: f32 = 340.0;
pub const HAUTEUR: f32 = 66.0;
pub const ECART: f32 = 8.0;
pub const MARGE: f32 = 12.0;

const DUREE: Duration = Duration::from_secs(6);
const DUREE_ERREUR: Duration = Duration::from_secs(10);

/// Les annonces d'un même genre arrivées pendant qu'un toast est affiché le rejoignent (« 3 vidéos rangées »,
/// « 4 vidéos en erreur » : une rafale ne chasse pas les autres toasts). Les projets ont chacun leur toast.
pub fn regroupement(a: &Annonce) -> Option<&'static str> {
    match a {
        Annonce::Ajoutee { .. } => Some("ajoutee"),
        Annonce::Rangee { .. } => Some("rangee"),
        Annonce::Erreur { .. } => Some("erreur"),
        _ => None,
    }
}

/// Les réponses à un geste de David (projet créé ou non depuis le popup) s'affichent même quand la case
/// « Notifications » est décochée : sinon rien ne lui dirait ce qu'est devenu son clic (relecture du 28/12).
pub fn toujours_montree(a: &Annonce) -> bool {
    matches!(a, Annonce::ProjetCree { .. } | Annonce::ProjetNonCree { .. })
}

pub fn rang(n: usize) -> String {
    if n == 1 { "1ʳᵉ".into() } else { format!("{n}ᵉ") }
}

/// Le projet commun à toutes les annonces, s'il y en a un.
fn projet_commun<'a>(liste: impl Iterator<Item = (&'a str, &'a str)>) -> Option<(&'a str, &'a str)> {
    let mut commun: Option<(&str, &str)> = None;
    for (id, nom) in liste {
        match commun {
            None => commun = Some((id, nom)),
            Some((c, _)) if c == id => {}
            Some(_) => return None,
        }
    }
    commun
}

/// Le texte d'un toast pour une ou plusieurs annonces du même genre (la plus récente en dernier).
pub fn rendu(annonces: &[Annonce]) -> Rendu {
    let derniere = annonces.last().expect("un toast a au moins une annonce");
    let simple = |titre: String, texte: String, teinte, projet_id: Option<&str>, onglet, duree| Rendu {
        titre,
        texte,
        teinte,
        cible: Cible { projet_id: projet_id.map(str::to_string), onglet },
        duree,
    };
    match derniere {
        Annonce::Ajoutee { .. } => {
            let liste: Vec<(&str, &str, usize)> = annonces
                .iter()
                .filter_map(|a| match a {
                    Annonce::Ajoutee { projet_id, projet, position } => Some((projet_id.as_str(), projet.as_str(), *position)),
                    _ => None,
                })
                .collect();
            let commun = projet_commun(liste.iter().map(|(i, n, _)| (*i, *n)));
            let (id, nom, position) = liste[liste.len() - 1];
            if liste.len() == 1 {
                return simple(format!("＋ Ajoutée à {nom}"), format!("{} dans la file", rang(position)), Teinte::Ajout, Some(id), 0, DUREE);
            }
            let titre = match commun {
                Some((_, nom)) => format!("＋ {} vidéos ajoutées à {nom}", liste.len()),
                None => format!("＋ {} vidéos ajoutées", liste.len()),
            };
            simple(titre, format!("La dernière est {} dans la file", rang(position)), Teinte::Ajout, Some(id), 0, DUREE)
        }
        Annonce::Rangee { .. } => {
            let liste: Vec<(&str, &str, &str)> = annonces
                .iter()
                .filter_map(|a| match a {
                    Annonce::Rangee { projet_id, projet, titre } => Some((projet_id.as_str(), projet.as_str(), titre.as_str())),
                    _ => None,
                })
                .collect();
            let commun = projet_commun(liste.iter().map(|(i, n, _)| (*i, *n)));
            let (id, nom, titre) = liste[liste.len() - 1];
            if liste.len() == 1 {
                return simple(format!("✓ Rangée dans {nom}"), titre.to_string(), Teinte::Rangee, Some(id), 2, DUREE);
            }
            let entete = match commun {
                Some((_, nom)) => format!("✓ {} vidéos rangées dans {nom}", liste.len()),
                None => format!("✓ {} vidéos rangées", liste.len()),
            };
            let titres: Vec<&str> = liste.iter().map(|(_, _, t)| *t).collect();
            simple(entete, titres.join(" · "), Teinte::Rangee, Some(id), 2, DUREE)
        }
        Annonce::Erreur { projet_id, titre, message } => {
            let titres: Vec<&str> = annonces
                .iter()
                .filter_map(|a| match a {
                    Annonce::Erreur { titre, .. } => Some(titre.as_str()),
                    _ => None,
                })
                .collect();
            if titres.len() == 1 {
                return simple(format!("⚠ Erreur — {titre}"), message.clone(), Teinte::Erreur, Some(projet_id), 3, DUREE_ERREUR);
            }
            simple(format!("⚠ {} vidéos en erreur", titres.len()), titres.join(" · "), Teinte::Erreur, Some(projet_id), 3, DUREE_ERREUR)
        }
        Annonce::ProjetCree { projet_id, nom, dossier, video } => {
            let texte = match video {
                Some(Ok(p)) => format!("Vidéo ajoutée, {} dans la file · {dossier}", rang(*p)),
                Some(Err(raison)) => format!("Vidéo non ajoutée ({raison}) · {dossier}"),
                None => format!("Ses vidéos iront dans {dossier}"),
            };
            simple(format!("＋ Projet « {nom} » créé"), texte, Teinte::Ajout, Some(projet_id), 0, DUREE)
        }
        Annonce::ProjetNonCree { nom, raison } => {
            simple(format!("⚠ Projet « {nom} » non créé"), raison.clone(), Teinte::Erreur, None, 0, DUREE_ERREUR)
        }
    }
}

/// Le coin haut-gauche (pixels physiques) du toast `rang_depuis_le_bas` (0 = le plus récent, tout en bas), dans la zone
/// de travail de l'écran (`droite`, `bas` : bords sans la barre des tâches) à l'échelle d'affichage `echelle`.
pub fn position(droite: i32, bas: i32, echelle: f32, rang_depuis_le_bas: usize) -> (i32, i32) {
    let px = |v: f32| (v * echelle).round() as i32;
    let x = droite - px(MARGE) - px(LARGEUR);
    let y = bas - px(MARGE) - px(HAUTEUR) - rang_depuis_le_bas as i32 * (px(HAUTEUR) + px(ECART));
    (x, y)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ajout(id: &str, nom: &str, pos: usize) -> Annonce {
        Annonce::Ajoutee { projet_id: id.into(), projet: nom.into(), position: pos }
    }
    fn rangee(id: &str, nom: &str, titre: &str) -> Annonce {
        Annonce::Rangee { projet_id: id.into(), projet: nom.into(), titre: titre.into() }
    }

    #[test]
    fn une_video_seule() {
        let r = rendu(&[ajout("p1", "Vidéo 19", 2)]);
        assert_eq!((r.titre.as_str(), r.texte.as_str()), ("＋ Ajoutée à Vidéo 19", "2ᵉ dans la file"));
        assert_eq!(r.cible, Cible { projet_id: Some("p1".into()), onglet: 0 });
        assert_eq!(r.duree, Duration::from_secs(6));
    }

    #[test]
    fn ajouts_regroupes() {
        let r = rendu(&[ajout("p1", "P", 1), ajout("p1", "P", 2)]);
        assert_eq!((r.titre.as_str(), r.texte.as_str()), ("＋ 2 vidéos ajoutées à P", "La dernière est 2ᵉ dans la file"));
        let r = rendu(&[ajout("p1", "P", 1), ajout("p2", "Q", 1)]);
        assert_eq!(r.titre, "＋ 2 vidéos ajoutées");
        assert_eq!(r.cible.projet_id.as_deref(), Some("p2"), "le clic mène au projet de la plus récente");
    }

    #[test]
    fn rangees_regroupees_et_cible_l_onglet_ranges() {
        let r = rendu(&[rangee("p1", "Vidéo 18", "Me at the zoo")]);
        assert_eq!((r.titre.as_str(), r.texte.as_str(), r.cible.onglet), ("✓ Rangée dans Vidéo 18", "Me at the zoo", 2));
        let r = rendu(&[rangee("p1", "V", "A"), rangee("p1", "V", "B"), rangee("p1", "V", "C")]);
        assert_eq!((r.titre.as_str(), r.texte.as_str()), ("✓ 3 vidéos rangées dans V", "A · B · C"));
    }

    #[test]
    fn erreur_et_projets() {
        let r = rendu(&[Annonce::Erreur { projet_id: "p3".into(), titre: "Review".into(), message: "Vidéo privée".into() }]);
        assert_eq!((r.titre.as_str(), r.teinte, r.cible.onglet, r.duree), ("⚠ Erreur — Review", Teinte::Erreur, 3, Duration::from_secs(10)));
        let r = rendu(&[Annonce::ProjetCree { projet_id: "p4".into(), nom: "Vidéo 20".into(), dossier: r"E:\V20".into(), video: Some(Ok(1)) }]);
        assert_eq!((r.titre.as_str(), r.texte.as_str()), ("＋ Projet « Vidéo 20 » créé", r"Vidéo ajoutée, 1ʳᵉ dans la file · E:\V20"));
        let r = rendu(&[Annonce::ProjetCree { projet_id: "p4".into(), nom: "V".into(), dossier: r"E:\V".into(), video: Some(Err("refusée".into())) }]);
        assert_eq!(r.texte, r"Vidéo non ajoutée (refusée) · E:\V");
        let e = |t: &str| Annonce::Erreur { projet_id: "p1".into(), titre: t.into(), message: "m".into() };
        let r = rendu(&[e("A"), e("B")]);
        assert_eq!((r.titre.as_str(), r.texte.as_str()), ("⚠ 2 vidéos en erreur", "A · B"));
        assert!(toujours_montree(&Annonce::ProjetNonCree { nom: "X".into(), raison: "y".into() }));
        assert!(!toujours_montree(&e("A")));
        let r = rendu(&[Annonce::ProjetNonCree { nom: "X".into(), raison: "Ce nom est déjà pris.".into() }]);
        assert_eq!((r.titre.as_str(), r.cible.projet_id), ("⚠ Projet « X » non créé", None));
    }

    #[test]
    fn regroupement_sauf_les_projets() {
        assert_eq!(regroupement(&ajout("p", "P", 1)), Some("ajoutee"));
        assert_eq!(regroupement(&rangee("p", "P", "t")), Some("rangee"));
        assert_eq!(regroupement(&Annonce::ProjetNonCree { nom: "x".into(), raison: "y".into() }), None);
        assert_eq!(regroupement(&Annonce::Erreur { projet_id: "p".into(), titre: "t".into(), message: "m".into() }), Some("erreur"));
    }

    #[test]
    fn pile_en_bas_a_droite() {
        // Écran 1920 × 1080, barre des tâches de 48 px, échelle 100 % puis 150 %.
        assert_eq!(position(1920, 1032, 1.0, 0), (1920 - 12 - 340, 1032 - 12 - 66));
        assert_eq!(position(1920, 1032, 1.0, 1), (1568, 1032 - 12 - 66 - 74));
        assert_eq!(position(2880, 1548, 1.5, 0), (2880 - 18 - 510, 1548 - 18 - 99));
    }
}
