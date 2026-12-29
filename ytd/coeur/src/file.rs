//! La file globale : ajouts, actions de David, avancement signalé par le moteur, reprise après redémarrage
//! (cadrage §6.3). Le cœur ne lance aucun programme : il dit quoi démarrer ([`Memoire::demarrer_suivantes`]) et le
//! moteur lui rapporte ce qui s'est passé. Les fichiers sont effacés par le moteur d'après ce que renvoient
//! [`Memoire::annuler`] et [`Memoire::retirer`].

use crate::memoire::{Etape, Infos, Ligne, Memoire};
use crate::refus::Refus;
use crate::video_id::VideoId;

/// Résultat d'un ajout.
#[derive(Debug, Clone, PartialEq)]
pub enum Ajout {
    Ajoutee { cle: u64, position: usize },
    DejaPresente { etape: Etape, date: u64 },
}

/// Ce que le moteur doit démarrer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Action {
    /// Informations puis téléchargement (une place de téléchargement).
    Telecharger(u64),
    /// Préparation puis vérification et rangement (la place de préparation).
    Preparer(u64),
}

/// Ce qui suit un échec, décidé par le moteur selon le message de yt-dlp ou de ffmpeg.
#[derive(Debug, Clone, PartialEq)]
pub enum Suite {
    /// Nouvel essai (2 = format de repli, 3 = compte de secours), sans passer par « erreur ».
    EssaiSuivant(u8),
    /// Erreur affichée, avec « Réessayer ».
    Definitive,
    /// Carte graphique occupée (D3) : la vidéo reste téléchargée, nouvel essai à cette heure (secondes Unix).
    PlusTard(u64),
    /// Le fichier téléchargé est absent ou illisible : erreur, et « Réessayer » repart du téléchargement.
    Retelecharger,
    /// YouTube demande une connexion et le compte de secours n'est pas connecté : la vidéo attend la reconnexion, puis
    /// repart seule à l'essai 3 ([`Memoire::compte_de_secours_revenu`]).
    AttendreConnexion,
}

/// La forme « en attente » d'une étape : où une vidéo reprend quand on la relance.
fn forme_attente(e: Etape) -> Etape {
    match e {
        Etape::Informations | Etape::Telechargement | Etape::EnAttente => Etape::EnAttente,
        Etape::Preparation | Etape::Verification | Etape::Telechargee => Etape::Telechargee,
        autre => autre,
    }
}

impl Memoire {
    /// Rang (1, 2, …) de la vidéo parmi celles encore dans la file globale.
    pub fn position(&self, cle: u64) -> Option<usize> {
        self.lignes.iter().filter(|l| l.etape.dans_la_file()).position(|l| l.cle == cle).map(|p| p + 1)
    }

    /// Ajoute une vidéo à un projet. Déjà présente (hors annulée) et sans `forcer` → on le dit sans rien ajouter.
    pub fn ajouter(&mut self, video: VideoId, projet: &str, forcer: bool, maintenant: u64) -> Result<Ajout, Refus> {
        self.ajouter_passage(video, None, projet, forcer, maintenant)
    }

    /// Ajoute une vidéo, ou seulement un passage (`passage`). La clé de doublon est vidéo + projet + passage : un autre
    /// passage de la même vidéo est une nouvelle ligne (cadrage passage, règle 4).
    pub fn ajouter_passage(
        &mut self,
        video: VideoId,
        passage: Option<crate::Passage>,
        projet: &str,
        forcer: bool,
        maintenant: u64,
    ) -> Result<Ajout, Refus> {
        let p = self.projet(projet).ok_or(Refus::ProjetInconnu)?;
        if p.termine {
            return Err(Refus::ProjetTermine);
        }
        if !forcer
            && let Some(l) = self
                .lignes
                .iter()
                .rev()
                .find(|l| l.video == video && l.passage == passage && l.projet == projet && l.etape != Etape::Annulee)
        {
            return Ok(Ajout::DejaPresente { etape: l.etape, date: l.rangee_le.unwrap_or(l.ajoutee_le) });
        }
        // Une ligne annulée de la même vidéo est relancée plutôt que doublée.
        let ancienne = self
            .lignes
            .iter()
            .position(|l| l.video == video && l.passage == passage && l.projet == projet && l.etape == Etape::Annulee);
        let ligne = match ancienne {
            Some(i) => {
                let mut l = self.lignes.remove(i);
                l.etape = Etape::EnAttente;
                l.essai = 1;
                l.erreur = None;
                l.reprendre = None;
                l.ajoutee_le = maintenant;
                l.progression = 0.0;
                l
            }
            None => {
                let cle = self.prochaine_cle;
                self.prochaine_cle += 1;
                Ligne {
                    cle,
                    video,
                    projet: projet.to_string(),
                    etape: Etape::EnAttente,
                    reprendre: None,
                    essai: 1,
                    infos: None,
                    nom_final: None,
                    erreur: None,
                    ajoutee_le: maintenant,
                    rangee_le: None,
                    prochain_essai_a: None,
                    progression: 0.0,
                    execution: 0,
                    source: None,
                    passage,
                }
            }
        };
        let cle = ligne.cle;
        self.lignes.push(ligne);
        Ok(Ajout::Ajoutee { cle, position: self.position(cle).unwrap_or(0) })
    }

    fn ligne_ou_refus(&mut self, cle: u64) -> Result<&mut Ligne, Refus> {
        self.ligne_mut(cle).ok_or(Refus::LigneInconnue)
    }

    /// Met une vidéo en pause. Renvoie l'étape quittée (le moteur arrête alors ce qui tourne pour elle ; les `.part`
    /// sont gardés). En préparation, la préparation est abandonnée et la vidéo repartira de « téléchargée ».
    pub fn pause(&mut self, cle: u64) -> Result<Etape, Refus> {
        let l = self.ligne_ou_refus(cle)?;
        let avant = l.etape;
        let reprendre = match avant {
            Etape::EnAttente | Etape::Informations | Etape::Telechargement => Etape::EnAttente,
            Etape::Telechargee | Etape::Preparation => Etape::Telechargee,
            Etape::ProjetInjoignable => l.reprendre.unwrap_or(Etape::EnAttente),
            Etape::AttendConnexion => Etape::AttendConnexion,
            Etape::Verification => return Err(Refus::Impossible("La vérification se termine dans un instant.")),
            _ => return Err(Refus::Impossible("Cette vidéo ne peut pas être mise en pause.")),
        };
        l.etape = Etape::EnPause;
        l.reprendre = Some(reprendre);
        l.progression = 0.0;
        Ok(avant)
    }

    pub fn reprendre(&mut self, cle: u64) -> Result<(), Refus> {
        let l = self.ligne_ou_refus(cle)?;
        if l.etape != Etape::EnPause {
            return Err(Refus::Impossible("Cette vidéo n'est pas en pause."));
        }
        l.etape = l.reprendre.take().unwrap_or(Etape::EnAttente);
        Ok(())
    }

    /// Annule : la vidéo disparaît de l'affichage, ses fichiers de travail sont à effacer. Renvoie l'étape quittée.
    pub fn annuler(&mut self, cle: u64) -> Result<Etape, Refus> {
        let l = self.ligne_ou_refus(cle)?;
        let avant = l.etape;
        if matches!(avant, Etape::Rangee | Etape::Annulee) {
            return Err(Refus::Impossible("Cette vidéo ne peut pas être annulée."));
        }
        l.etape = Etape::Annulee;
        l.reprendre = None;
        l.erreur = None;
        l.essai = 1;
        l.progression = 0.0;
        l.prochain_essai_a = None;
        Ok(avant)
    }

    /// Réessayer : une vidéo en erreur reprend à l'étape qui a échoué ; une annulée repart du début.
    pub fn reessayer(&mut self, cle: u64) -> Result<(), Refus> {
        let l = self.ligne_ou_refus(cle)?;
        let etape = match l.etape {
            Etape::Erreur => forme_attente(l.reprendre.unwrap_or(Etape::EnAttente)),
            Etape::Annulee => Etape::EnAttente,
            _ => return Err(Refus::Impossible("Rien à réessayer pour cette vidéo.")),
        };
        l.etape = etape;
        l.reprendre = None;
        l.erreur = None;
        l.essai = 1;
        l.prochain_essai_a = None;
        Ok(())
    }

    /// « Retirer du projet » (D2) : la ligne sort de la liste et donc de `sources.txt`. Le fichier rangé reste sur le
    /// disque ; les fichiers de travail d'une vidéo non rangée sont à effacer par le moteur.
    pub fn retirer(&mut self, cle: u64) -> Result<Ligne, Refus> {
        let i = self.lignes.iter().position(|l| l.cle == cle).ok_or(Refus::LigneInconnue)?;
        Ok(self.lignes.remove(i))
    }

    /// Fait passer une vidéo de la file devant toutes les autres.
    pub fn mettre_en_tete(&mut self, cle: u64) -> Result<(), Refus> {
        let i = self.lignes.iter().position(|l| l.cle == cle).ok_or(Refus::LigneInconnue)?;
        if !self.lignes[i].etape.dans_la_file() {
            return Err(Refus::Impossible("Cette vidéo n'est plus dans la file."));
        }
        let l = self.lignes.remove(i);
        self.lignes.insert(0, l);
        Ok(())
    }

    /// Les lignes à arrêter pour « Tout mettre en pause » (téléchargements et préparation en cours).
    pub fn tout_mettre_en_pause(&mut self) -> Vec<u64> {
        self.tout_en_pause = true;
        let actives: Vec<u64> = self.lignes.iter().filter(|l| l.etape.active()).map(|l| l.cle).collect();
        for l in self.lignes.iter_mut().filter(|l| l.etape.active()) {
            l.etape = forme_attente(l.etape);
            l.progression = 0.0;
        }
        actives
    }

    pub fn tout_reprendre(&mut self) {
        self.tout_en_pause = false;
    }

    /// Démarre ce que les places libres permettent, dans l'ordre de la file : au plus `simultanes` téléchargements
    /// (informations comprises) et **une seule** préparation (garantie G3).
    pub fn demarrer_suivantes(&mut self, maintenant: u64) -> Vec<Action> {
        if self.tout_en_pause {
            return Vec::new();
        }
        let max = self.reglages.simultanes.clamp(1, 4) as usize;
        let mut telechargements = self.lignes.iter().filter(|l| l.etape.occupe_telechargement()).count();
        let mut preparation = self.lignes.iter().any(|l| l.etape.occupe_preparation());
        let mut actions = Vec::new();
        for l in &mut self.lignes {
            match l.etape {
                Etape::EnAttente if telechargements < max && l.prochain_essai_a.is_none_or(|t| t <= maintenant) => {
                    l.etape = Etape::Informations;
                    l.prochain_essai_a = None;
                    l.erreur = None;
                    l.execution += 1;
                    l.source = None;
                    l.progression = 0.0;
                    telechargements += 1;
                    actions.push(Action::Telecharger(l.cle));
                }
                Etape::Telechargee if !preparation && l.prochain_essai_a.is_none_or(|t| t <= maintenant) => {
                    l.etape = Etape::Preparation;
                    l.execution += 1;
                    l.nom_final = None;
                    l.progression = 0.0;
                    l.prochain_essai_a = None;
                    preparation = true;
                    actions.push(Action::Preparer(l.cle));
                }
                _ => {}
            }
        }
        actions
    }

    fn avancer(&mut self, cle: u64, attendu: Etape, suivante: Etape) -> Result<&mut Ligne, Refus> {
        let l = self.ligne_ou_refus(cle)?;
        if l.etape != attendu {
            // La vidéo a été mise en pause, annulée ou retirée entre-temps : le rapport du moteur est ignoré.
            return Err(Refus::Impossible("Rapport du moteur pour une étape quittée."));
        }
        l.etape = suivante;
        l.progression = 0.0;
        Ok(l)
    }

    pub fn infos_recues(&mut self, cle: u64, infos: Infos) -> Result<(), Refus> {
        self.avancer(cle, Etape::Informations, Etape::Telechargement)?.infos = Some(infos);
        Ok(())
    }

    pub fn progression(&mut self, cle: u64, p: f32) {
        if let Some(l) = self.ligne_mut(cle) {
            l.progression = p.clamp(0.0, 1.0);
        }
    }

    pub fn telechargement_fini(&mut self, cle: u64) -> Result<(), Refus> {
        self.avancer(cle, Etape::Telechargement, Etape::Telechargee).map(|_| ())
    }

    pub fn preparation_finie(&mut self, cle: u64) -> Result<(), Refus> {
        self.avancer(cle, Etape::Preparation, Etape::Verification).map(|_| ())
    }

    /// Le nom final, écrit dans la mémoire **avant** le renommage.
    pub fn nom_final_prevu(&mut self, cle: u64, nom: &str) -> Result<(), Refus> {
        let l = self.ligne_ou_refus(cle)?;
        if l.etape != Etape::Verification {
            return Err(Refus::Impossible("Nom final hors vérification."));
        }
        l.nom_final = Some(nom.to_string());
        Ok(())
    }

    pub fn rangee(&mut self, cle: u64, maintenant: u64) -> Result<(), Refus> {
        let l = self.avancer(cle, Etape::Verification, Etape::Rangee)?;
        l.rangee_le = Some(maintenant);
        l.progression = 1.0;
        l.erreur = None;
        Ok(())
    }

    /// Un échec signalé par le moteur pour la vidéo `cle`, à l'étape où elle se trouve.
    pub fn echec(&mut self, cle: u64, message: &str, suite: Suite) -> Result<(), Refus> {
        let l = self.ligne_ou_refus(cle)?;
        if !l.etape.active() {
            return Err(Refus::Impossible("Échec signalé pour une étape quittée."));
        }
        l.progression = 0.0;
        l.nom_final = None;
        match suite {
            Suite::Retelecharger => {
                l.reprendre = Some(Etape::EnAttente);
                l.etape = Etape::Erreur;
                l.erreur = Some(message.to_string());
                l.source = None;
            }
            Suite::EssaiSuivant(n) if l.etape.occupe_telechargement() && n > l.essai && n <= 3 => {
                l.etape = Etape::EnAttente;
                l.essai = n;
            }
            // Plafond du compte de secours atteint : la vidéo garde son essai et attend l'heure dite, sans erreur.
            Suite::PlusTard(t) if l.etape.occupe_telechargement() => {
                l.etape = Etape::EnAttente;
                l.prochain_essai_a = Some(t);
                l.erreur = Some(message.to_string());
            }
            Suite::AttendreConnexion if l.etape.occupe_telechargement() => {
                l.etape = Etape::AttendConnexion;
                l.essai = 3;
                l.erreur = Some(message.to_string());
            }
            Suite::PlusTard(t) if l.etape.occupe_preparation() => {
                l.etape = Etape::Telechargee;
                l.prochain_essai_a = Some(t);
                l.erreur = Some(message.to_string());
            }
            _ => {
                l.reprendre = Some(forme_attente(l.etape));
                l.etape = Etape::Erreur;
                l.erreur = Some(message.to_string());
            }
        }
        Ok(())
    }

    /// Disque absent ou plein : les vidéos du projet encore dans la file attendent, **sans consommer d'essai**.
    /// Renvoie les lignes actives à arrêter.
    pub fn projet_injoignable(&mut self, projet: &str, message: &str) -> Vec<u64> {
        let mut a_arreter = Vec::new();
        for l in self.lignes.iter_mut().filter(|l| l.projet == projet) {
            if l.etape.dans_la_file() && !matches!(l.etape, Etape::EnPause | Etape::ProjetInjoignable) {
                if l.etape != Etape::Verification {
                    l.nom_final = None;
                }
                if l.etape.active() {
                    a_arreter.push(l.cle);
                }
                l.reprendre = Some(forme_attente(l.etape));
                l.etape = Etape::ProjetInjoignable;
                l.erreur = Some(message.to_string());
                l.progression = 0.0;
            }
        }
        a_arreter
    }

    /// Réserve un essai avec le compte de secours, au plus `max` par heure glissante. `Ok(jeton)` : accordé (le jeton
    /// sert à le rendre, [`Memoire::rendre_essai_secours`]) ; `Err(t)` : plafond atteint, prochain essai libre à `t`.
    pub fn reserver_essai_secours(&mut self, maintenant: u64, max: usize) -> Result<u64, u64> {
        self.essais_secours.retain(|t| maintenant.saturating_sub(*t) <= 3600);
        if self.essais_secours.len() >= max.max(1) {
            let plus_ancien = self.essais_secours.iter().min().copied().unwrap_or(maintenant);
            return Err(plus_ancien + 3601);
        }
        self.essais_secours.push(maintenant);
        Ok(maintenant)
    }

    /// Rend un essai qui n'a pas servi (cookies refusés : YouTube n'a rien servi avec ce compte).
    pub fn rendre_essai_secours(&mut self, jeton: u64) {
        if let Some(i) = self.essais_secours.iter().rposition(|t| *t == jeton) {
            self.essais_secours.remove(i);
        }
    }

    /// Combien de vidéos attendent la reconnexion du compte de secours.
    pub fn lignes_attendant_connexion(&self) -> usize {
        self.lignes.iter().filter(|l| l.etape == Etape::AttendConnexion).count()
    }

    /// Le compte de secours vient d'être connecté : les vidéos qui l'attendaient repartent (essai 3), y compris celles
    /// mises en pause ou dont le disque est absent entre-temps (elles reprendront « en attente »). Renvoie le nombre de
    /// vidéos relancées tout de suite.
    pub fn compte_de_secours_revenu(&mut self) -> usize {
        let mut relancees = 0;
        for l in &mut self.lignes {
            if l.etape == Etape::AttendConnexion {
                l.etape = Etape::EnAttente;
                l.erreur = None;
                relancees += 1;
            } else if l.reprendre == Some(Etape::AttendConnexion) {
                l.reprendre = Some(Etape::EnAttente);
            }
        }
        relancees
    }

    /// Le disque est revenu : reprise automatique.
    pub fn projet_revenu(&mut self, projet: &str) {
        for l in self.lignes.iter_mut().filter(|l| l.projet == projet && l.etape == Etape::ProjetInjoignable) {
            l.etape = l.reprendre.take().unwrap_or(Etape::EnAttente);
            l.erreur = None;
        }
    }

    /// Reconnaît un rangement fait juste avant une coupure : **seulement** une vidéo en vérification dont le nom prévu
    /// est présent sur le disque et le fichier de travail absent (revue n° 2). `projet` : tous, ou un seul (retour
    /// d'un disque).
    pub fn reconnaitre_rangements(&mut self, projet: Option<&str>, maintenant: u64, rangee_sur_disque: &dyn Fn(&Ligne) -> bool) {
        for l in &mut self.lignes {
            if projet.is_some_and(|p| p != l.projet) {
                continue;
            }
            let en_verification = l.etape == Etape::Verification
                || (l.etape == Etape::ProjetInjoignable && l.reprendre == Some(Etape::Telechargee) && l.nom_final.is_some());
            if en_verification && l.nom_final.is_some() && rangee_sur_disque(l) {
                l.etape = Etape::Rangee;
                l.reprendre = None;
                l.rangee_le = Some(maintenant);
                l.progression = 1.0;
                l.erreur = None;
            }
        }
    }

    /// Remet la file d'aplomb au lancement : rien ne tourne encore. `rangee_sur_disque` dit si le fichier final est
    /// présent et le fichier de travail absent (coupure entre le renommage et l'écriture de l'état : pas de `(2)`).
    pub fn apres_redemarrage(&mut self, maintenant: u64, rangee_sur_disque: impl Fn(&Ligne) -> bool) {
        self.reconnaitre_rangements(None, maintenant, &rangee_sur_disque);
        for l in &mut self.lignes {
            if l.etape.active() {
                l.etape = forme_attente(l.etape);
                l.progression = 0.0;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn vid(n: u32) -> VideoId {
        VideoId::nouveau(&format!("video{n:06}")).expect("valide")
    }

    fn memoire() -> (Memoire, String) {
        let mut m = Memoire::default();
        let p = m.creer_projet("Vidéo 18", Some(r"D:\M\V18"), 0, |_| Ok(())).expect("projet");
        (m, p)
    }

    fn cle(a: Ajout) -> u64 {
        match a {
            Ajout::Ajoutee { cle, .. } => cle,
            autre => panic!("attendu un ajout, reçu {autre:?}"),
        }
    }

    #[test]
    fn ajout_et_position_dans_la_file_globale() {
        let (mut m, p) = memoire();
        let q = m.creer_projet("Autre", Some(r"D:\M\Autre"), 0, |_| Ok(())).expect("autre");
        m.ajouter(vid(1), &p, false, 1).expect("1");
        m.ajouter(vid(2), &q, false, 1).expect("2");
        assert_eq!(m.ajouter(vid(3), &p, false, 1).expect("3"), Ajout::Ajoutee { cle: 3, position: 3 });
    }

    #[test]
    fn deja_presente_sans_forcer_et_doublon_avec_forcer() {
        let (mut m, p) = memoire();
        let c = cle(m.ajouter(vid(1), &p, false, 7).expect("ajout"));
        assert_eq!(m.ajouter(vid(1), &p, false, 9), Ok(Ajout::DejaPresente { etape: Etape::EnAttente, date: 7 }));
        assert_eq!(m.lignes.len(), 1);
        let c2 = cle(m.ajouter(vid(1), &p, true, 9).expect("forcé"));
        assert_ne!(c, c2);
        assert_eq!(m.lignes.len(), 2);
    }

    #[test]
    fn projet_inconnu_ou_termine_refuse() {
        let (mut m, p) = memoire();
        assert_eq!(m.ajouter(vid(1), "p999", false, 0), Err(Refus::ProjetInconnu));
        m.terminer_projet(&p).expect("terminé");
        assert_eq!(m.ajouter(vid(1), &p, false, 0), Err(Refus::ProjetTermine));
    }

    #[test]
    fn une_annulee_est_relancee_au_lieu_d_etre_doublee() {
        let (mut m, p) = memoire();
        let c = cle(m.ajouter(vid(1), &p, false, 0).expect("ajout"));
        m.annuler(c).expect("annulée");
        assert_eq!(m.ajouter(vid(1), &p, false, 5), Ok(Ajout::Ajoutee { cle: c, position: 1 }));
        assert_eq!(m.lignes.len(), 1);
    }

    #[test]
    fn deux_telechargements_et_une_seule_preparation() {
        let (mut m, p) = memoire();
        for n in 1..=4 {
            m.ajouter(vid(n), &p, false, 0).expect("ajout");
        }
        assert_eq!(m.demarrer_suivantes(0), vec![Action::Telecharger(1), Action::Telecharger(2)]);
        assert!(m.demarrer_suivantes(0).is_empty());
        for c in [1, 2] {
            m.infos_recues(c, Infos::default()).expect("infos");
            m.telechargement_fini(c).expect("fini");
        }
        // Les deux libèrent leur place ; une seule préparation démarre.
        assert_eq!(m.demarrer_suivantes(0), vec![Action::Preparer(1), Action::Telecharger(3), Action::Telecharger(4)]);
    }

    #[test]
    fn le_cycle_complet_jusqu_au_rangement() {
        let (mut m, p) = memoire();
        let c = cle(m.ajouter(vid(1), &p, false, 0).expect("ajout"));
        m.demarrer_suivantes(0);
        m.infos_recues(c, Infos { titre: "T".into(), chaine: "C".into(), ..Infos::default() }).expect("infos");
        m.telechargement_fini(c).expect("dl");
        assert_eq!(m.demarrer_suivantes(0), vec![Action::Preparer(c)]);
        m.preparation_finie(c).expect("prép");
        m.nom_final_prevu(c, "T.mp4").expect("nom");
        m.rangee(c, 42).expect("rangée");
        let l = m.ligne(c).expect("ligne");
        assert_eq!((l.etape, l.rangee_le), (Etape::Rangee, Some(42)));
        assert_eq!(m.position(c), None);
    }

    #[test]
    fn rapport_du_moteur_ignore_apres_une_pause() {
        let (mut m, p) = memoire();
        let c = cle(m.ajouter(vid(1), &p, false, 0).expect("ajout"));
        m.demarrer_suivantes(0);
        assert_eq!(m.pause(c), Ok(Etape::Informations));
        assert!(m.infos_recues(c, Infos::default()).is_err());
        assert_eq!(m.ligne(c).expect("l").etape, Etape::EnPause);
    }

    #[test]
    fn pause_et_reprise_selon_l_etape() {
        let (mut m, p) = memoire();
        let c = cle(m.ajouter(vid(1), &p, false, 0).expect("ajout"));
        m.demarrer_suivantes(0);
        m.infos_recues(c, Infos::default()).expect("infos");
        m.pause(c).expect("pause en téléchargement");
        m.reprendre(c).expect("reprise");
        assert_eq!(m.ligne(c).expect("l").etape, Etape::EnAttente, "repart chercher une place (les .part restent)");
        m.demarrer_suivantes(0);
        m.infos_recues(c, Infos::default()).expect("infos");
        m.telechargement_fini(c).expect("dl");
        m.demarrer_suivantes(0);
        m.pause(c).expect("pause en préparation : abandonnée");
        m.reprendre(c).expect("reprise");
        assert_eq!(m.ligne(c).expect("l").etape, Etape::Telechargee);
        m.demarrer_suivantes(0);
        m.preparation_finie(c).expect("prép");
        assert!(m.pause(c).is_err(), "pas de pause pendant la vérification");
    }

    #[test]
    fn essais_successifs_puis_erreur_et_reessayer() {
        let (mut m, p) = memoire();
        let c = cle(m.ajouter(vid(1), &p, false, 0).expect("ajout"));
        m.demarrer_suivantes(0);
        m.echec(c, "nsig", Suite::EssaiSuivant(2)).expect("essai 2");
        assert_eq!((m.ligne(c).expect("l").etape, m.ligne(c).expect("l").essai), (Etape::EnAttente, 2));
        m.demarrer_suivantes(0);
        m.echec(c, "robot", Suite::EssaiSuivant(3)).expect("essai 3");
        m.demarrer_suivantes(0);
        m.echec(c, "toujours bloqué", Suite::EssaiSuivant(4)).expect("pas d'essai 4 : erreur");
        let l = m.ligne(c).expect("l");
        assert_eq!((l.etape, l.erreur.as_deref()), (Etape::Erreur, Some("toujours bloqué")));
        m.reessayer(c).expect("réessayer");
        let l = m.ligne(c).expect("l");
        assert_eq!((l.etape, l.essai), (Etape::EnAttente, 1));
    }

    #[test]
    fn un_essai_ne_recule_jamais() {
        let (mut m, p) = memoire();
        let c = cle(m.ajouter(vid(1), &p, false, 0).expect("ajout"));
        m.demarrer_suivantes(0);
        m.echec(c, "x", Suite::EssaiSuivant(3)).expect("3");
        m.demarrer_suivantes(0);
        m.echec(c, "y", Suite::EssaiSuivant(2)).expect("2 après 3 : erreur");
        assert_eq!(m.ligne(c).expect("l").etape, Etape::Erreur);
    }

    #[test]
    fn carte_graphique_occupee_reessai_plus_tard() {
        let (mut m, p) = memoire();
        let c = cle(m.ajouter(vid(1), &p, false, 0).expect("ajout"));
        m.demarrer_suivantes(0);
        m.infos_recues(c, Infos::default()).expect("infos");
        m.telechargement_fini(c).expect("dl");
        m.demarrer_suivantes(0);
        m.echec(c, "carte graphique occupée", Suite::PlusTard(600)).expect("D3");
        assert!(m.demarrer_suivantes(599).is_empty());
        assert_eq!(m.demarrer_suivantes(600), vec![Action::Preparer(c)]);
    }

    #[test]
    fn un_autre_passage_de_la_meme_video_est_une_nouvelle_ligne() {
        let (mut m, p) = memoire();
        let a = crate::Passage::nouveau(Some(754), Some(759)).expect("ok");
        let b = crate::Passage::nouveau(Some(800), None).expect("ok");
        let c1 = cle(m.ajouter_passage(vid(1), a, &p, false, 1).expect("a"));
        assert!(matches!(m.ajouter_passage(vid(1), a, &p, false, 2), Ok(Ajout::DejaPresente { .. })), "même passage");
        let c2 = cle(m.ajouter_passage(vid(1), b, &p, false, 3).expect("b"));
        let c3 = cle(m.ajouter(vid(1), &p, false, 4).expect("entière"));
        assert!(c1 != c2 && c2 != c3);
        assert_eq!(m.lignes.iter().find(|l| l.cle == c1).and_then(|l| l.passage), a);
        // Une ligne annulée n'est relancée que pour le même passage.
        m.annuler(c1).expect("annulée");
        let c4 = cle(m.ajouter_passage(vid(1), b, &p, true, 5).expect("b forcé"));
        assert_ne!(c4, c1);
        assert_eq!(cle(m.ajouter_passage(vid(1), a, &p, false, 6).expect("a relancé")), c1);
    }

    #[test]
    fn plafond_du_compte_de_secours_la_video_attend_sans_erreur_et_garde_son_essai() {
        let (mut m, p) = memoire();
        let c = cle(m.ajouter(vid(1), &p, false, 0).expect("ajout"));
        m.demarrer_suivantes(0);
        m.echec(c, "y", Suite::EssaiSuivant(3)).expect("3");
        m.demarrer_suivantes(0);
        m.echec(c, "attend un essai libre", Suite::PlusTard(900)).expect("plafond");
        let l = m.ligne(c).expect("l");
        assert_eq!((l.etape, l.essai, l.prochain_essai_a), (Etape::EnAttente, 3, Some(900)));
        assert!(m.demarrer_suivantes(899).is_empty());
        assert_eq!(m.demarrer_suivantes(900), vec![Action::Telecharger(c)]);
        let l = m.ligne(c).expect("l");
        assert_eq!((l.essai, l.prochain_essai_a, l.erreur.as_deref()), (3, None, None));
    }

    #[test]
    fn une_video_qui_attend_le_plafond_ne_bloque_pas_les_suivantes() {
        let (mut m, p) = memoire();
        let c = cle(m.ajouter(vid(1), &p, false, 0).expect("1"));
        m.reglages.simultanes = 1;
        m.demarrer_suivantes(0);
        m.echec(c, "plafond", Suite::PlusTard(900)).expect("plafond");
        let d = cle(m.ajouter(vid(2), &p, false, 0).expect("2"));
        assert_eq!(m.demarrer_suivantes(10), vec![Action::Telecharger(d)]);
    }

    #[test]
    fn attente_de_connexion_puis_reprise_a_l_essai_3_quand_le_compte_revient() {
        let (mut m, p) = memoire();
        let c = cle(m.ajouter(vid(1), &p, false, 0).expect("ajout"));
        let autre = cle(m.ajouter(vid(2), &p, false, 0).expect("autre"));
        m.demarrer_suivantes(0);
        m.echec(c, "YouTube demande une connexion", Suite::AttendreConnexion).expect("connexion");
        let l = m.ligne(c).expect("l");
        assert_eq!((l.etape, l.essai), (Etape::AttendConnexion, 3));
        assert!(m.lignes_attendant_connexion() == 1);
        assert!(!m.demarrer_suivantes(0).contains(&Action::Telecharger(c)), "n'est pas relancée sans le compte");
        assert_eq!(m.compte_de_secours_revenu(), 1);
        let l = m.ligne(c).expect("l");
        assert_eq!((l.etape, l.essai, l.erreur.as_deref()), (Etape::EnAttente, 3, None));
        assert_eq!(m.ligne(autre).expect("autre").etape, Etape::Informations);
    }

    #[test]
    fn attente_de_connexion_se_met_en_pause_et_s_annule() {
        let (mut m, p) = memoire();
        let c = cle(m.ajouter(vid(1), &p, false, 0).expect("ajout"));
        m.demarrer_suivantes(0);
        m.echec(c, "connexion", Suite::AttendreConnexion).expect("connexion");
        m.pause(c).expect("pause");
        m.reprendre(c).expect("reprendre");
        assert_eq!(m.ligne(c).expect("l").etape, Etape::AttendConnexion);
        m.annuler(c).expect("annuler");
        assert_eq!(m.compte_de_secours_revenu(), 0);
    }

    #[test]
    fn attente_de_connexion_survit_au_redemarrage() {
        let (mut m, p) = memoire();
        let c = cle(m.ajouter(vid(1), &p, false, 0).expect("ajout"));
        m.demarrer_suivantes(0);
        m.echec(c, "connexion", Suite::AttendreConnexion).expect("connexion");
        m.apres_redemarrage(5, |_| false);
        assert_eq!(m.ligne(c).expect("l").etape, Etape::AttendConnexion);
    }

    #[test]
    fn plafond_d_essais_avec_le_compte_de_secours_par_heure_glissante() {
        let mut m = Memoire::default();
        for i in 0..10 {
            assert_eq!(m.reserver_essai_secours(100 + i, 10), Ok(100 + i));
        }
        assert_eq!(m.reserver_essai_secours(200, 10), Err(100 + 3601), "le plus ancien libère sa place");
        assert_eq!(m.reserver_essai_secours(3701, 10), Ok(3701), "une heure après, la place est libre");
    }

    #[test]
    fn un_essai_rendu_ne_compte_plus() {
        let mut m = Memoire::default();
        let j = m.reserver_essai_secours(50, 1).expect("1er");
        assert!(m.reserver_essai_secours(60, 1).is_err());
        m.rendre_essai_secours(j);
        assert_eq!(m.reserver_essai_secours(60, 1), Ok(60));
        m.rendre_essai_secours(999);
        assert_eq!(m.essais_secours, vec![60], "un jeton inconnu ne retire rien");
    }

    #[test]
    fn erreur_en_preparation_reprend_a_la_preparation() {
        let (mut m, p) = memoire();
        let c = cle(m.ajouter(vid(1), &p, false, 0).expect("ajout"));
        m.demarrer_suivantes(0);
        m.infos_recues(c, Infos::default()).expect("infos");
        m.telechargement_fini(c).expect("dl");
        m.demarrer_suivantes(0);
        m.echec(c, "ffmpeg a échoué", Suite::Definitive).expect("erreur");
        m.reessayer(c).expect("réessayer");
        assert_eq!(m.ligne(c).expect("l").etape, Etape::Telechargee);
    }

    #[test]
    fn disque_absent_puis_revenu_sans_consommer_d_essai() {
        let (mut m, p) = memoire();
        let c1 = cle(m.ajouter(vid(1), &p, false, 0).expect("1"));
        let c2 = cle(m.ajouter(vid(2), &p, false, 0).expect("2"));
        m.demarrer_suivantes(0);
        m.pause(c2).expect("pause");
        assert_eq!(m.projet_injoignable(&p, "disque absent"), vec![c1]);
        assert_eq!(m.ligne(c1).expect("l").etape, Etape::ProjetInjoignable);
        assert_eq!(m.ligne(c2).expect("l").etape, Etape::EnPause, "une pause reste une pause");
        assert!(m.demarrer_suivantes(0).is_empty());
        m.projet_revenu(&p);
        let l = m.ligne(c1).expect("l");
        assert_eq!((l.etape, l.essai), (Etape::EnAttente, 1));
    }

    #[test]
    fn retirer_rend_la_ligne_et_l_enleve() {
        let (mut m, p) = memoire();
        let c = cle(m.ajouter(vid(1), &p, false, 0).expect("ajout"));
        let l = m.retirer(c).expect("retirée");
        assert_eq!(l.cle, c);
        assert!(m.lignes.is_empty());
        assert_eq!(m.retirer(c), Err(Refus::LigneInconnue));
    }

    #[test]
    fn mettre_en_tete() {
        let (mut m, p) = memoire();
        for n in 1..=3 {
            m.ajouter(vid(n), &p, false, 0).expect("ajout");
        }
        m.mettre_en_tete(3).expect("en tête");
        assert_eq!(m.position(3), Some(1));
        assert_eq!(m.demarrer_suivantes(0), vec![Action::Telecharger(3), Action::Telecharger(1)]);
    }

    #[test]
    fn tout_mettre_en_pause_arrete_et_bloque() {
        let (mut m, p) = memoire();
        for n in 1..=3 {
            m.ajouter(vid(n), &p, false, 0).expect("ajout");
        }
        m.demarrer_suivantes(0);
        assert_eq!(m.tout_mettre_en_pause(), vec![1, 2]);
        assert!(m.demarrer_suivantes(0).is_empty());
        m.tout_reprendre();
        assert_eq!(m.demarrer_suivantes(0).len(), 2);
    }

    #[test]
    fn redemarrage_remet_d_aplomb_et_reconnait_un_rangement_fait() {
        let (mut m, p) = memoire();
        for n in 1..=3 {
            m.ajouter(vid(n), &p, false, 0).expect("ajout");
        }
        m.demarrer_suivantes(0);
        m.infos_recues(1, Infos::default()).expect("infos");
        m.telechargement_fini(1).expect("dl");
        m.demarrer_suivantes(0);
        m.preparation_finie(1).expect("prép");
        m.nom_final_prevu(1, "Titre.mp4").expect("nom");
        // Coupure ici : renommé sur le disque, mémoire pas encore mise à jour.
        m.apres_redemarrage(99, |l| l.cle == 1);
        assert_eq!(m.ligne(1).expect("1").etape, Etape::Rangee);
        assert_eq!(m.ligne(2).expect("2").etape, Etape::EnAttente);
        assert_eq!(m.ligne(3).expect("3").etape, Etape::EnAttente);
    }

    #[test]
    fn redemarrage_sans_rangement_fait_reprend_la_preparation() {
        let (mut m, p) = memoire();
        m.ajouter(vid(1), &p, false, 0).expect("ajout");
        m.demarrer_suivantes(0);
        m.infos_recues(1, Infos::default()).expect("infos");
        m.telechargement_fini(1).expect("dl");
        m.demarrer_suivantes(0);
        m.preparation_finie(1).expect("prép");
        m.nom_final_prevu(1, "Titre.mp4").expect("nom");
        m.apres_redemarrage(99, |_| false);
        assert_eq!(m.ligne(1).expect("1").etape, Etape::Telechargee);
    }

    #[test]
    fn chaque_depart_change_d_execution_et_oublie_le_nom_prevu() {
        let (mut m, p) = memoire();
        let c = cle(m.ajouter(vid(1), &p, false, 0).expect("ajout"));
        m.demarrer_suivantes(0);
        let e1 = m.ligne(c).expect("l").execution;
        m.pause(c).expect("pause");
        m.reprendre(c).expect("reprise");
        m.demarrer_suivantes(0);
        assert!(m.ligne(c).expect("l").execution > e1);
        m.infos_recues(c, Infos::default()).expect("infos");
        m.telechargement_fini(c).expect("dl");
        m.demarrer_suivantes(0);
        m.preparation_finie(c).expect("prép");
        m.nom_final_prevu(c, "X.mp4").expect("nom");
        m.echec(c, "rangement impossible", Suite::Definitive).expect("échec");
        assert_eq!(m.ligne(c).expect("l").nom_final, None, "un nom prévu ne survit pas à un échec");
    }

    #[test]
    fn redemarrage_ne_reconnait_que_la_verification() {
        let (mut m, p) = memoire();
        let c = cle(m.ajouter(vid(1), &p, false, 0).expect("ajout"));
        m.demarrer_suivantes(0);
        m.infos_recues(c, Infos::default()).expect("infos");
        m.telechargement_fini(c).expect("dl");
        // Une vidéo téléchargée qui porterait un nom prévu (ancien format) n'est pas déclarée rangée.
        m.lignes[0].nom_final = Some("Fichier de David.mp4".into());
        m.apres_redemarrage(9, |_| true);
        assert_eq!(m.ligne(c).expect("l").etape, Etape::Telechargee);
    }

    #[test]
    fn retour_du_disque_reconnait_un_rangement_fait_avant_la_coupure() {
        let (mut m, p) = memoire();
        let c = cle(m.ajouter(vid(1), &p, false, 0).expect("ajout"));
        m.demarrer_suivantes(0);
        m.infos_recues(c, Infos::default()).expect("infos");
        m.telechargement_fini(c).expect("dl");
        m.demarrer_suivantes(0);
        m.preparation_finie(c).expect("prép");
        m.nom_final_prevu(c, "Titre.mp4").expect("nom");
        m.projet_injoignable(&p, "disque absent");
        m.reconnaitre_rangements(Some(&p), 5, &|_| true);
        assert_eq!(m.ligne(c).expect("l").etape, Etape::Rangee, "pas de doublon (2) au retour du disque");
    }

    #[test]
    fn source_illisible_reessayer_repart_du_telechargement() {
        let (mut m, p) = memoire();
        let c = cle(m.ajouter(vid(1), &p, false, 0).expect("ajout"));
        m.demarrer_suivantes(0);
        m.infos_recues(c, Infos::default()).expect("infos");
        m.telechargement_fini(c).expect("dl");
        m.demarrer_suivantes(0);
        m.echec(c, "source illisible", Suite::Retelecharger).expect("échec");
        m.reessayer(c).expect("réessayer");
        assert_eq!(m.ligne(c).expect("l").etape, Etape::EnAttente);
    }

    /// G3 : six vidéos à travers pause, reprise, redémarrages et réessais ; jamais plus de N téléchargements ni plus
    /// d'une préparation à la fois.
    #[test]
    fn g3_simultaneite_toujours_respectee() {
        let (mut m, p) = memoire();
        m.reglages.simultanes = 2;
        for n in 1..=6 {
            m.ajouter(vid(n), &p, false, 0).expect("ajout");
        }
        let verifier = |m: &Memoire| {
            let t = m.lignes.iter().filter(|l| l.etape.occupe_telechargement()).count();
            let pr = m.lignes.iter().filter(|l| l.etape.occupe_preparation()).count();
            assert!(t <= 2 && pr <= 1, "téléchargements {t}, préparations {pr}");
        };
        let mut graine: u64 = 12345;
        let mut hasard = |n: u64| {
            graine = graine.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
            (graine >> 33) % n
        };
        for tour in 0..2000u64 {
            m.demarrer_suivantes(tour);
            verifier(&m);
            let cle = 1 + hasard(6);
            let etape = m.ligne(cle).map(|l| l.etape);
            match (hasard(9), etape) {
                (0, Some(Etape::Informations)) => drop(m.infos_recues(cle, Infos::default())),
                (1, Some(Etape::Telechargement)) => drop(m.telechargement_fini(cle)),
                (2, Some(Etape::Preparation)) => drop(m.preparation_finie(cle)),
                (3, Some(Etape::Verification)) => drop(m.rangee(cle, tour)),
                (4, _) => drop(m.pause(cle)),
                (5, _) => drop(m.reprendre(cle)),
                (6, _) => m.apres_redemarrage(tour, |_| false),
                (7, _) => drop(m.echec(cle, "x", Suite::EssaiSuivant(m.ligne(cle).map_or(1, |l| l.essai + 1)))),
                (8, _) => drop(m.reessayer(cle)),
                _ => {}
            }
            verifier(&m);
        }
    }
}
