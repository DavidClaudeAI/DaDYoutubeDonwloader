//! Les refus du cœur, avec leur code de contrat (cadrage §6.2) et un message en clair pour David.

use std::fmt;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Refus {
    NomVide,
    NomPris,
    DossierImpossible(String),
    ProjetInconnu,
    ProjetTermine,
    VideoInvalide,
    LigneInconnue,
    /// L'action n'est pas permise dans cet état (cadrage §6.3).
    Impossible(&'static str),
    /// Terminer ou supprimer un projet qui a encore des vidéos en cours.
    VideosEnCours,
}

impl Refus {
    pub fn code(&self) -> &'static str {
        match self {
            Refus::NomVide => "nom_vide",
            Refus::NomPris => "nom_pris",
            Refus::DossierImpossible(_) => "dossier_impossible",
            Refus::ProjetInconnu => "projet_inconnu",
            Refus::ProjetTermine => "projet_termine",
            Refus::VideoInvalide => "video_invalide",
            Refus::LigneInconnue => "ligne_inconnue",
            Refus::Impossible(_) => "action_impossible",
            Refus::VideosEnCours => "videos_en_cours",
        }
    }
}

impl fmt::Display for Refus {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Refus::NomVide => f.write_str("Le nom du projet est vide."),
            Refus::NomPris => f.write_str("Un projet porte déjà ce nom."),
            Refus::DossierImpossible(d) => write!(f, "Dossier impossible : {d}"),
            Refus::ProjetInconnu => f.write_str("Ce projet n'existe plus."),
            Refus::ProjetTermine => f.write_str("Ce projet est terminé : rouvre-le d'abord."),
            Refus::VideoInvalide => f.write_str("Ce n'est pas une vidéo YouTube valide."),
            Refus::LigneInconnue => f.write_str("Cette vidéo n'est plus dans la liste."),
            Refus::Impossible(pourquoi) => f.write_str(pourquoi),
            Refus::VideosEnCours => f.write_str("Des vidéos de ce projet sont encore en cours."),
        }
    }
}
