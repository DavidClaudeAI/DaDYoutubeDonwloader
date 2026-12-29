//! Les projets : un nom et un dossier de rangement (cadrage §6.3, « Projets »).
//!
//! - l'identifiant est stable et indépendant du nom ; renommer ne change que l'affichage ;
//! - deux projets n'ont jamais le même dossier, ni un dossier inclus dans celui d'un autre (chemins normalisés, sans
//!   tenir compte de la casse) ;
//! - terminer est refusé tant que le projet a des vidéos dans la file ; on n'ajoute pas à un projet terminé ;
//! - supprimer retire le projet du logiciel seulement : ni le dossier ni les vidéos ne sont touchés.

use std::path::Path;

use crate::memoire::{Memoire, Projet};
use crate::noms::{self, NOM_PROJET_MAX};
use crate::refus::Refus;

/// Forme comparable d'un chemin Windows : minuscules, `\`, sans séparateur final.
pub fn normaliser(chemin: &str) -> String {
    let mut s = chemin.trim().replace('/', "\\").to_lowercase();
    while s.ends_with('\\') && s.len() > 3 {
        s.pop();
    }
    s
}

/// Vrai si les deux dossiers sont le même ou si l'un contient l'autre.
pub fn dossiers_en_conflit(a: &str, b: &str) -> bool {
    let (a, b) = (normaliser(a), normaliser(b));
    let inclus = |x: &str, y: &str| x == y || x.starts_with(&format!("{}\\", y.trim_end_matches('\\')));
    inclus(&a, &b) || inclus(&b, &a)
}

fn absolu_windows(chemin: &str) -> bool {
    let o = chemin.as_bytes();
    (o.len() >= 3 && o[0].is_ascii_alphabetic() && o[1] == b':' && (o[2] == b'\\' || o[2] == b'/'))
        || chemin.starts_with(r"\\")
}

/// La racine d'un disque (`E:\`) : jamais le dossier d'un projet, sinon plus aucun autre projet ne pourrait aller sur
/// ce disque (relecture du 28/12).
fn racine_de_disque(chemin: &str) -> bool {
    let c = chemin.trim_end_matches(['\\', '/']);
    c.len() == 2 && c.as_bytes()[0].is_ascii_alphabetic() && c.as_bytes()[1] == b':'
}

impl Memoire {
    /// Le dossier proposé pour un nouveau projet, d'après le dossier des montages.
    pub fn dossier_propose(&self, nom: &str) -> Option<String> {
        let montages = self.reglages.dossier_montages.as_deref()?;
        let nom = noms::nettoyer(nom, NOM_PROJET_MAX);
        (!nom.is_empty()).then(|| noms::dossier_propose(Path::new(montages), &nom).to_string_lossy().into_owned())
    }

    /// Crée un projet. `dossier` absent → dossier proposé. `creer_dossier` fabrique le dossier sur le disque.
    /// Le nouveau projet devient le projet actif.
    pub fn creer_projet(
        &mut self,
        nom: &str,
        dossier: Option<&str>,
        maintenant: u64,
        creer_dossier: impl FnOnce(&Path) -> Result<(), String>,
    ) -> Result<String, Refus> {
        let nom = self.verifier_nom(nom)?;
        let dossier = match dossier {
            Some(d) => d.trim().to_string(),
            None => self
                .dossier_propose(&nom)
                .ok_or_else(|| Refus::DossierImpossible("le dossier des montages n'est pas réglé".into()))?,
        };
        self.verifier_dossier(&dossier, None)?;
        creer_dossier(Path::new(&dossier)).map_err(Refus::DossierImpossible)?;
        let id = format!("p{}", self.prochain_projet);
        self.prochain_projet += 1;
        self.projets.push(Projet { id: id.clone(), nom, dossier, termine: false, cree_le: maintenant });
        self.actif = Some(id.clone());
        Ok(id)
    }

    /// Le nom nettoyé d'un nouveau projet, s'il est utilisable (non vide, pas déjà pris).
    pub fn verifier_nom(&self, nom: &str) -> Result<String, Refus> {
        let nom = noms::nettoyer(nom, NOM_PROJET_MAX);
        if nom.is_empty() {
            return Err(Refus::NomVide);
        }
        if self.projets.iter().any(|p| p.nom.to_lowercase() == nom.to_lowercase()) {
            return Err(Refus::NomPris);
        }
        Ok(nom)
    }

    fn verifier_dossier(&self, dossier: &str, sauf: Option<&str>) -> Result<(), Refus> {
        if !absolu_windows(dossier) {
            return Err(Refus::DossierImpossible(format!("« {dossier} » n'est pas un chemin complet")));
        }
        if racine_de_disque(dossier) {
            return Err(Refus::DossierImpossible(format!("« {dossier} » est la racine d'un disque : choisis ou crée un dossier dedans")));
        }
        if let Some(autre) =
            self.projets.iter().find(|p| Some(p.id.as_str()) != sauf && dossiers_en_conflit(&p.dossier, dossier))
        {
            return Err(Refus::DossierImpossible(format!("ce dossier est déjà celui du projet « {} »", autre.nom)));
        }
        Ok(())
    }

    fn projet_mut(&mut self, id: &str) -> Result<&mut Projet, Refus> {
        self.projets.iter_mut().find(|p| p.id == id).ok_or(Refus::ProjetInconnu)
    }

    fn a_des_videos_en_cours(&self, id: &str) -> bool {
        self.lignes.iter().any(|l| l.projet == id && l.etape.dans_la_file())
    }

    pub fn renommer_projet(&mut self, id: &str, nom: &str) -> Result<(), Refus> {
        let nom = noms::nettoyer(nom, NOM_PROJET_MAX);
        if nom.is_empty() {
            return Err(Refus::NomVide);
        }
        if self.projets.iter().any(|p| p.id != id && p.nom.to_lowercase() == nom.to_lowercase()) {
            return Err(Refus::NomPris);
        }
        self.projet_mut(id)?.nom = nom;
        Ok(())
    }

    /// Le dossier a été déplacé par David : on pointe le projet vers le nouvel emplacement.
    pub fn relocaliser_projet(&mut self, id: &str, dossier: &str) -> Result<(), Refus> {
        self.projet(id).ok_or(Refus::ProjetInconnu)?;
        self.verifier_dossier(dossier, Some(id))?;
        self.projet_mut(id)?.dossier = dossier.trim().to_string();
        Ok(())
    }

    pub fn terminer_projet(&mut self, id: &str) -> Result<(), Refus> {
        self.projet(id).ok_or(Refus::ProjetInconnu)?;
        if self.a_des_videos_en_cours(id) {
            return Err(Refus::VideosEnCours);
        }
        self.projet_mut(id)?.termine = true;
        if self.actif.as_deref() == Some(id) {
            self.actif = None;
        }
        Ok(())
    }

    pub fn rouvrir_projet(&mut self, id: &str) -> Result<(), Refus> {
        self.projet_mut(id)?.termine = false;
        Ok(())
    }

    /// Retire le projet et ses lignes du logiciel. Le dossier et les fichiers restent sur le disque.
    pub fn supprimer_projet(&mut self, id: &str) -> Result<(), Refus> {
        self.projet(id).ok_or(Refus::ProjetInconnu)?;
        if self.a_des_videos_en_cours(id) {
            return Err(Refus::VideosEnCours);
        }
        self.projets.retain(|p| p.id != id);
        self.lignes.retain(|l| l.projet != id);
        if self.actif.as_deref() == Some(id) {
            self.actif = None;
        }
        Ok(())
    }

    /// Le projet actif est global (le même dans le popup, la page et la fenêtre).
    pub fn choisir_actif(&mut self, id: &str) -> Result<(), Refus> {
        let p = self.projet(id).ok_or(Refus::ProjetInconnu)?;
        if p.termine {
            return Err(Refus::ProjetTermine);
        }
        self.actif = Some(id.to_string());
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::memoire::{Etape, Ligne};
    use crate::video_id::VideoId;

    fn ok(_: &Path) -> Result<(), String> {
        Ok(())
    }

    fn memoire() -> Memoire {
        let mut m = Memoire::default();
        m.reglages.dossier_montages = Some(r"D:\Montages".into());
        m
    }

    #[test]
    fn racine_de_disque_refusee() {
        let mut m = memoire();
        for d in [r"E:\", "E:/", r"e:\\"] {
            assert!(matches!(m.creer_projet("A", Some(d), 0, ok), Err(Refus::DossierImpossible(_))), "{d}");
        }
        assert!(m.creer_projet("A", Some(r"E:\Vidéos"), 0, ok).is_ok());
    }

    #[test]
    fn creer_avec_le_dossier_propose_et_devenir_actif() {
        let mut m = memoire();
        let id = m.creer_projet("Vidéo 19", None, 5, ok).expect("créé");
        let p = m.projet(&id).expect("présent");
        assert_eq!(p.dossier, r"D:\Montages\Vidéo 19");
        assert_eq!(m.actif.as_deref(), Some(id.as_str()));
    }

    #[test]
    fn les_identifiants_sont_stables_et_independants_du_nom() {
        let mut m = memoire();
        let a = m.creer_projet("A", None, 0, ok).expect("A");
        let b = m.creer_projet("B", None, 0, ok).expect("B");
        assert_ne!(a, b);
        m.renommer_projet(&a, "A bis").expect("renommé");
        assert_eq!(m.projet(&a).expect("A").nom, "A bis");
        assert_eq!(m.projet(&a).expect("A").dossier, r"D:\Montages\A");
    }

    #[test]
    fn nom_vide_ou_pris_refuse() {
        let mut m = memoire();
        assert_eq!(m.creer_projet("  |?  ", None, 0, ok), Err(Refus::NomVide));
        m.creer_projet("Vidéo 19", None, 0, ok).expect("créé");
        assert_eq!(m.creer_projet("vidéo 19", None, 0, ok), Err(Refus::NomPris));
    }

    #[test]
    fn sans_dossier_des_montages_il_faut_un_dossier() {
        let mut m = Memoire::default();
        assert!(matches!(m.creer_projet("X", None, 0, ok), Err(Refus::DossierImpossible(_))));
        assert!(m.creer_projet("X", Some(r"E:\Ailleurs"), 0, ok).is_ok());
    }

    #[test]
    fn dossier_identique_ou_inclus_refuse_casse_et_separateurs_compris() {
        let mut m = memoire();
        m.creer_projet("A", Some(r"D:\Projets\A"), 0, ok).expect("A");
        for d in [r"d:\projets\a", r"D:/Projets/A/", r"D:\Projets\A\Sous", r"D:\Projets"] {
            assert!(matches!(m.creer_projet("B", Some(d), 0, ok), Err(Refus::DossierImpossible(_))), "{d}");
        }
        assert!(m.creer_projet("B", Some(r"D:\Projets\AB"), 0, ok).is_ok(), "AB n'est pas dans A");
    }

    #[test]
    fn chemin_relatif_refuse() {
        let mut m = memoire();
        assert!(matches!(m.creer_projet("B", Some(r"..\B"), 0, ok), Err(Refus::DossierImpossible(_))));
        assert!(matches!(m.creer_projet("B", Some("B"), 0, ok), Err(Refus::DossierImpossible(_))));
    }

    #[test]
    fn echec_de_creation_du_dossier_ne_cree_pas_le_projet() {
        let mut m = memoire();
        let r = m.creer_projet("A", None, 0, |_| Err("disque absent".into()));
        assert_eq!(r, Err(Refus::DossierImpossible("disque absent".into())));
        assert!(m.projets.is_empty());
    }

    fn ligne(projet: &str, etape: Etape) -> Ligne {
        Ligne {
            cle: 1,
            video: VideoId::nouveau("dQw4w9WgXcQ").expect("valide"),
            projet: projet.into(),
            etape,
            reprendre: None,
            essai: 1,
            infos: None,
            nom_final: None,
            erreur: None,
            ajoutee_le: 0,
            rangee_le: None,
            prochain_essai_a: None,
            progression: 0.0,
            execution: 0,
            source: None,
            passage: None,
        }
    }

    #[test]
    fn terminer_refuse_tant_qu_il_reste_des_videos_dans_la_file() {
        let mut m = memoire();
        let a = m.creer_projet("A", None, 0, ok).expect("A");
        m.lignes.push(ligne(&a, Etape::EnAttente));
        assert_eq!(m.terminer_projet(&a), Err(Refus::VideosEnCours));
        m.lignes[0].etape = Etape::Rangee;
        m.terminer_projet(&a).expect("terminé");
        assert!(m.actif.is_none());
        assert_eq!(m.choisir_actif(&a), Err(Refus::ProjetTermine));
        m.rouvrir_projet(&a).expect("rouvert");
        m.choisir_actif(&a).expect("actif");
    }

    #[test]
    fn supprimer_retire_le_projet_et_ses_lignes_seulement() {
        let mut m = memoire();
        let a = m.creer_projet("A", None, 0, ok).expect("A");
        let b = m.creer_projet("B", None, 0, ok).expect("B");
        m.lignes.push(ligne(&a, Etape::Rangee));
        let mut lb = ligne(&b, Etape::Rangee);
        lb.cle = 2;
        m.lignes.push(lb);
        m.supprimer_projet(&a).expect("supprimé");
        assert!(m.projet(&a).is_none());
        assert_eq!(m.lignes.len(), 1);
        assert_eq!(m.lignes[0].projet, b);
    }

    #[test]
    fn relocaliser_verifie_les_conflits_mais_pas_avec_soi_meme() {
        let mut m = memoire();
        let a = m.creer_projet("A", Some(r"D:\P\A"), 0, ok).expect("A");
        m.creer_projet("B", Some(r"D:\P\B"), 0, ok).expect("B");
        m.relocaliser_projet(&a, r"D:\P\A\Sources").expect("dans son ancien dossier : permis");
        assert!(matches!(m.relocaliser_projet(&a, r"D:\P\B"), Err(Refus::DossierImpossible(_))));
    }
}
