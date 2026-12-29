//! Le moteur (lot 3) : démarre ce que la file permet, fait travailler yt-dlp, ffprobe et ffmpeg, et rapporte au cœur.
//!
//! **Identité des tâches** (revue n° 2) : chaque départ d'étape porte un numéro d'exécution (`Ligne::execution`). La
//! tâche est inscrite dans `taches` **avant** son fil ; chaque programme est créé suspendu, et n'est relancé qu'après
//! avoir vérifié, sous le verrou des tâches, que l'arrêt n'a pas été demandé et que la vidéo est toujours à cette
//! exécution. Un rapport au cœur n'est appliqué que s'il vient de l'exécution en cours. Une pause ou une annulation
//! est donc toujours entendue, et un fil tué ne touche jamais une exécution relancée.
//!
//! Les fichiers de travail vivent dans `<dossier du projet>\.ytd-en-cours\` sous le préfixe `<id>-<clé>` ; seul ce
//! dossier est jamais effacé.

use std::collections::HashMap;
use std::io::{BufRead, BufReader, Read};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use std::time::Duration;

use ytd_coeur::file::Suite;
use ytd_coeur::{noms, recette, travail, Etape, Ligne, Memoire, Projet, Refus};

use crate::disque::{self, Deplacement};
use crate::outils::Outils;
use crate::processus::{Arreteur, Processus};
use crate::service::{Service, maintenant};
use crate::{journal, secours};

/// Carte graphique occupée (D3) : nouvel essai dans 10 min.
const ATTENTE_NVENC: u64 = 600;
/// Au plus 10 essais avec le compte de secours par heure, tous projets confondus (compteur gardé dans la mémoire ;
/// David, 29/12 : 3 était trop peu quand YouTube bloque tout). Plafond atteint : la vidéo attend, sans erreur.
const ESSAIS_SECOURS_PAR_HEURE: usize = 10;
/// La taille annoncée, proratisée à la durée d'un passage récupéré par morceau (règle 10).
fn taille_attendue(infos: &ytd_coeur::Infos, passage: Option<ytd_coeur::Passage>) -> Option<u64> {
    let t = infos.taille?;
    match (passage, infos.duree) {
        (Some(p), Some(d)) if d > 0.0 && p.par_morceau(d) => {
            let b = p.bornes(d).ok()?;
            let part = ((b.duree() + 2.0 * f64::from(ytd_coeur::passage::MARGE)) / d).min(1.0);
            Some((t as f64 * part) as u64)
        }
        _ => Some(t),
    }
}

/// Un essai avec le compte de secours : le jeton réservé dans le plafond, et la connexion dont viennent ses cookies.
#[derive(Debug, Clone, Copy)]
struct Essai {
    jeton: u64,
    connecte_le: Option<u64>,
}
/// Un projet injoignable n'est revérifié qu'une fois par minute (revue n° 2 : pas de boucle de requêtes).
const ATTENTE_REPRISE: u64 = 60;

/// Ce que le moteur signale à la fenêtre (toasts ; `projet_id` : où mène un clic).
#[derive(Debug, Clone)]
pub enum Evenement {
    Rangee { titre: String, projet_id: String, projet: String },
    Erreur { titre: String, projet_id: String, message: String },
}

/// Une tâche en cours pour une vidéo.
#[derive(Debug)]
struct Tache {
    execution: u64,
    arreteur: Option<Arreteur>,
    arret_demande: bool,
}

/// Pourquoi un projet attend : le dossier manque, ou la place (octets nécessaires).
#[derive(Debug, Clone, Copy)]
struct Attente {
    besoin: u64,
    depuis: u64,
}

pub struct Moteur {
    service: Arc<Service>,
    outils: Mutex<Outils>,
    taches: Mutex<HashMap<u64, Tache>>,
    injoignables: Mutex<HashMap<String, Attente>>,
    fermeture: AtomicBool,
    reveil: (Mutex<bool>, Condvar),
    sur_evenement: Box<dyn Fn(Evenement) + Send + Sync>,
    /// Version de yt-dlp, lue par le fil du moteur (jamais par celui de la fenêtre ; passe finale).
    version: Mutex<String>,
    /// « Vérifier » des réglages : faite par le moteur quand rien ne tourne ; aucun départ en attendant.
    maj_demandee: Mutex<Option<ReponseMaj>>,
}

/// Ce qu'on rend à la fenêtre après une vérification de yt-dlp.
pub type ReponseMaj = Box<dyn FnOnce(Result<String, String>) + Send>;

impl std::fmt::Debug for Moteur {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Moteur").finish_non_exhaustive()
    }
}

/// Rend l'heure locale `hh:mm` d'un instant proche (pour « nouvel essai à hh:mm »).
fn heure_dans(secondes: u64) -> String {
    let (_, h) = crate::systeme::date_heure_locales();
    let mut parties = h.split(':').map(|x| x.parse::<u64>().unwrap_or(0));
    let (hh, mm) = (parties.next().unwrap_or(0), parties.next().unwrap_or(0));
    let total = (hh * 60 + mm + secondes.div_ceil(60)) % (24 * 60);
    format!("{:02}:{:02}", total / 60, total % 60)
}

/// Le contexte d'une tâche : la vidéo, son exécution, son projet.
#[derive(Debug, Clone)]
struct Contexte {
    ligne: Ligne,
    projet: Projet,
}

impl Moteur {
    pub fn nouveau(service: Arc<Service>, outils: Outils, sur_evenement: Box<dyn Fn(Evenement) + Send + Sync>) -> Arc<Moteur> {
        Arc::new(Moteur {
            service,
            outils: Mutex::new(outils),
            taches: Mutex::new(HashMap::new()),
            injoignables: Mutex::new(HashMap::new()),
            fermeture: AtomicBool::new(false),
            reveil: (Mutex::new(false), Condvar::new()),
            sur_evenement,
            version: Mutex::new("…".into()),
            maj_demandee: Mutex::new(None),
        })
    }

    pub fn outils(&self) -> Outils {
        self.outils.lock().unwrap_or_else(|e| e.into_inner()).clone()
    }

    fn taches(&self) -> std::sync::MutexGuard<'_, HashMap<u64, Tache>> {
        self.taches.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Démarre la boucle : réveil à chaque changement de la file, et toutes les 5 s (disques revenus, D3).
    /// La version de yt-dlp connue (lue au démarrage et après chaque mise à jour).
    pub fn version_ytdlp(&self) -> String {
        self.version.lock().unwrap_or_else(|e| e.into_inner()).clone()
    }

    fn relire_version(&self) {
        let v = self.outils().version_ytdlp().unwrap_or_else(|| "absent".into());
        *self.version.lock().unwrap_or_else(|e| e.into_inner()) = v;
    }

    /// « Vérifier » : la mise à jour est faite par le moteur dès que rien ne tourne (aucun nouveau départ d'ici là).
    pub fn demander_mise_a_jour(&self, reponse: ReponseMaj) {
        *self.maj_demandee.lock().unwrap_or_else(|e| e.into_inner()) = Some(reponse);
        self.reveiller();
    }

    pub fn demarrer(self: &Arc<Self>) {
        let m = Arc::clone(self);
        let _ = std::thread::Builder::new().name("moteur".into()).spawn(move || {
            m.relire_version();
            while !m.fermeture.load(Ordering::SeqCst) {
                m.tour();
                let (verrou, cv) = &m.reveil;
                let mut r = verrou.lock().unwrap_or_else(|e| e.into_inner());
                if !*r {
                    r = cv.wait_timeout(r, Duration::from_secs(5)).unwrap_or_else(|e| e.into_inner()).0;
                }
                *r = false;
            }
        });
    }

    pub fn reveiller(&self) {
        let (verrou, cv) = &self.reveil;
        *verrou.lock().unwrap_or_else(|e| e.into_inner()) = true;
        cv.notify_one();
    }

    fn tour(self: &Arc<Self>) {
        self.reprendre_projets();
        // Filet (revue du 29/12) : une vidéo passée « attend la connexion » juste après l'arrivée des cookies repart
        // quand même.
        if self.secours_disponible() && self.service.lire(|m| m.lignes_attendant_connexion() > 0) {
            self.service.modifier(|m| m.compte_de_secours_revenu());
        }
        // Mise à jour de yt-dlp : décidée d'après la mémoire (aucune vidéo active), AVANT de démarrer quoi que ce
        // soit, et bornée dans le temps (revue n° 2).
        let rien_actif = self.service.lire(|m| !m.lignes.iter().any(|l| l.etape.active())) && self.taches().is_empty();
        let demandee = self.maj_demandee.lock().unwrap_or_else(|e| e.into_inner()).is_some();
        if rien_actif {
            let o = self.outils();
            if demandee || o.mise_a_jour_due() {
                let r = o.mettre_a_jour_ytdlp();
                self.relire_version();
                if let Some(reponse) = self.maj_demandee.lock().unwrap_or_else(|e| e.into_inner()).take() {
                    reponse(r);
                }
            }
        } else if demandee {
            // Une vérification attend que les vidéos en cours finissent : pas de nouveau départ.
            return;
        }
        if self.fermeture.load(Ordering::SeqCst) {
            return;
        }
        // Démarrage et inscription des tâches sous le même verrou que la mémoire : une tâche existe dans `taches`
        // avant même que son fil ne naisse.
        let departs = {
            let mut taches = self.taches();
            self.service.modifier(|m| {
                let actions = m.demarrer_suivantes(maintenant());
                actions
                    .into_iter()
                    .filter_map(|a| {
                        let (cle, telecharger) = match a {
                            ytd_coeur::file::Action::Telecharger(c) => (c, true),
                            ytd_coeur::file::Action::Preparer(c) => (c, false),
                        };
                        let execution = m.ligne(cle)?.execution;
                        taches.insert(cle, Tache { execution, arreteur: None, arret_demande: false });
                        Some((cle, execution, telecharger))
                    })
                    .collect::<Vec<_>>()
            })
        };
        for (cle, execution, telecharger) in departs {
            let m = Arc::clone(self);
            let _ = std::thread::Builder::new().name("tache".into()).spawn(move || {
                if telecharger {
                    m.telecharger(cle, execution);
                } else {
                    m.preparer(cle, execution);
                }
                m.fin_de_tache(cle, execution);
            });
        }
    }

    /// Projets injoignables : reprise seulement si le dossier est revenu **et** la place suffit, au plus une fois par
    /// minute ; les accès au disque se font hors du verrou de la mémoire.
    fn reprendre_projets(&self) {
        let candidats: Vec<(String, PathBuf)> = self.service.lire(|m| {
            m.projets
                .iter()
                .filter(|p| m.lignes.iter().any(|l| l.projet == p.id && l.etape == Etape::ProjetInjoignable))
                .map(|p| (p.id.clone(), PathBuf::from(&p.dossier)))
                .collect()
        });
        let maintenant = maintenant();
        for (id, dossier) in candidats {
            let attente = self.injoignables.lock().unwrap_or_else(|e| e.into_inner()).get(&id).copied();
            if let Some(a) = attente
                && maintenant.saturating_sub(a.depuis) < ATTENTE_REPRISE
            {
                continue;
            }
            let pret = dossier.is_dir()
                && attente.is_none_or(|a| a.besoin == 0 || disque::place_libre(&dossier).is_ok_and(|l| l >= a.besoin));
            if !pret {
                if let Some(a) = self.injoignables.lock().unwrap_or_else(|e| e.into_inner()).get_mut(&id) {
                    a.depuis = maintenant;
                }
                continue;
            }
            journal::ecrire("moteur", &format!("projet {id} de nouveau joignable"));
            self.injoignables.lock().unwrap_or_else(|e| e.into_inner()).remove(&id);
            let fichiers = self.fichiers_ranges(&id);
            self.service.modifier(|m| {
                m.reconnaitre_rangements(Some(&id), maintenant, &|l| fichiers.iter().any(|(c, oui)| *c == l.cle && *oui));
                m.projet_revenu(&id);
            });
        }
    }

    /// Pour chaque vidéo en vérification d'un projet : le nom prévu est-il sur le disque et le travail absent ?
    fn fichiers_ranges(&self, projet: &str) -> Vec<(u64, bool)> {
        let lignes: Vec<(u64, PathBuf, PathBuf)> = self.service.lire(|m| {
            let Some(p) = m.projet(projet) else { return Vec::new() };
            let d = PathBuf::from(&p.dossier);
            m.lignes
                .iter()
                .filter(|l| l.projet == projet && l.nom_final.is_some())
                .map(|l| {
                    let nom = l.nom_final.clone().unwrap_or_default();
                    (l.cle, d.join(nom), travail::dossier_travail(&d).join(format!("{}.mp4", travail::prefixe(l))))
                })
                .collect()
        });
        lignes.into_iter().map(|(c, final_, travail)| (c, final_.is_file() && !travail.exists())).collect()
    }

    // ─── Actions de David (fenêtre) ───

    /// Demande l'arrêt de la tâche d'une vidéo (son job entier, ou son lancement à venir).
    fn arreter(&self, cle: u64) {
        if let Some(t) = self.taches().get_mut(&cle) {
            t.arret_demande = true;
            if let Some(a) = &t.arreteur {
                a.arreter();
            }
        }
    }

    /// Attend la fin de l'ancienne tâche (10 s au plus), puis efface les fichiers de travail **si** la vidéo est
    /// toujours annulée ou retirée (une vidéo relancée entre-temps garde ses fichiers).
    fn effacer_apres_arret(self: &Arc<Self>, ligne: Ligne, dossier: PathBuf) {
        let m = Arc::clone(self);
        std::thread::spawn(move || {
            for _ in 0..100 {
                if m.taches().get(&ligne.cle).is_none_or(|t| t.execution != ligne.execution) {
                    break;
                }
                std::thread::sleep(Duration::from_millis(100));
            }
            let toujours_sans_suite =
                m.service.lire(|mem| mem.ligne(ligne.cle).is_none_or(|l| l.etape == Etape::Annulee));
            if !toujours_sans_suite {
                return;
            }
            let b = travail::effacer_ligne(&travail::dossier_travail(&dossier), &ligne);
            if !b.echecs.is_empty() {
                journal::ecrire("moteur", &format!("fichiers de travail non effacés : {}", b.echecs.join(", ")));
            }
        });
    }

    pub fn pause(&self, cle: u64) -> Result<(), String> {
        self.service.modifier(|m| m.pause(cle)).map_err(|e| e.to_string())?;
        self.arreter(cle);
        self.reveiller();
        Ok(())
    }

    pub fn reprendre(&self, cle: u64) -> Result<(), String> {
        self.service.modifier(|m| m.reprendre(cle)).map_err(|e| e.to_string())?;
        self.reveiller();
        Ok(())
    }

    pub fn annuler(self: &Arc<Self>, cle: u64) -> Result<(), String> {
        let (ligne, dossier) = self.ligne_et_dossier(cle).ok_or("vidéo inconnue")?;
        self.service.modifier(|m| m.annuler(cle)).map_err(|e| e.to_string())?;
        self.arreter(cle);
        self.effacer_apres_arret(ligne, dossier);
        self.reveiller();
        Ok(())
    }

    /// « Retirer du projet » (D2) : le fichier rangé reste ; les fichiers de travail d'une vidéo non rangée partent.
    pub fn retirer(self: &Arc<Self>, cle: u64) -> Result<(), String> {
        let (_, dossier) = self.ligne_et_dossier(cle).ok_or("vidéo inconnue")?;
        let ligne = self.service.modifier(|m| m.retirer(cle)).map_err(|e| e.to_string())?;
        self.arreter(cle);
        if ligne.etape != Etape::Rangee {
            self.effacer_apres_arret(ligne, dossier);
        }
        self.reveiller();
        Ok(())
    }

    pub fn reessayer(&self, cle: u64) -> Result<(), String> {
        self.service.modifier(|m| m.reessayer(cle)).map_err(|e| e.to_string())?;
        self.reveiller();
        Ok(())
    }

    pub fn tout_mettre_en_pause(&self) {
        let a_arreter = self.service.modifier(|m| m.tout_mettre_en_pause());
        for cle in a_arreter {
            self.arreter(cle);
        }
    }

    pub fn tout_reprendre(&self) {
        self.service.modifier(|m| m.tout_reprendre());
        self.reveiller();
    }

    /// « Quitter » : plus aucun rapport n'est écrit, tout s'arrête ; les vidéos actives reprendront au prochain
    /// lancement (la remise d'aplomb les ramène à leur forme d'attente), les `.part` sont gardés.
    pub fn arreter_tout(&self) {
        self.fermeture.store(true, Ordering::SeqCst);
        for t in self.taches().values_mut() {
            t.arret_demande = true;
            if let Some(a) = &t.arreteur {
                a.arreter();
            }
        }
        // Les fils lâchent leurs fichiers (3 s au plus), puis aucune copie des cookies ne reste (G9, passe finale).
        for _ in 0..30 {
            if self.taches().is_empty() {
                break;
            }
            std::thread::sleep(Duration::from_millis(100));
        }
        secours::balayer_copies();
    }

    pub fn nombre_actives(&self) -> usize {
        self.taches().len()
    }

    // ─── Le travail ───

    fn ligne_et_dossier(&self, cle: u64) -> Option<(Ligne, PathBuf)> {
        self.service.lire(|m| {
            let l = m.ligne(cle)?.clone();
            let p = m.projet(&l.projet)?;
            Some((l, PathBuf::from(&p.dossier)))
        })
    }

    /// Le contexte si la vidéo est toujours à cette exécution.
    fn contexte(&self, cle: u64, execution: u64) -> Option<Contexte> {
        self.service.lire(|m| {
            let l = m.ligne(cle).filter(|l| l.execution == execution)?.clone();
            let p = m.projet(&l.projet)?.clone();
            Some(Contexte { ligne: l, projet: p })
        })
    }

    /// Applique un rapport au cœur **seulement** s'il vient de l'exécution en cours, et pas pendant « Quitter ».
    fn rapporter<R>(&self, cle: u64, execution: u64, f: impl FnOnce(&mut Memoire) -> Result<R, Refus>) -> Result<R, Refus> {
        if self.fermeture.load(Ordering::SeqCst) {
            return Err(Refus::Impossible("fermeture en cours"));
        }
        self.service.modifier(|m| {
            if m.ligne(cle).is_some_and(|l| l.execution == execution) {
                f(m)
            } else {
                Err(Refus::Impossible("Rapport d'une exécution périmée."))
            }
        })
    }

    fn toujours(&self, cle: u64, execution: u64, etape: Etape) -> bool {
        self.service.lire(|m| m.ligne(cle).is_some_and(|l| l.execution == execution && l.etape == etape))
    }

    /// Le dossier de travail, prêt ; sinon le projet passe « injoignable » (disque débranché, dossier déplacé).
    fn preparer_dossier(&self, projet: &Projet) -> Option<PathBuf> {
        let dossier = Path::new(&projet.dossier);
        if !dossier.is_dir() {
            self.injoignable(projet, "Dossier du projet introuvable : disque débranché ou dossier déplacé ?", 0);
            return None;
        }
        let t = travail::dossier_travail(dossier);
        if let Err(e) = std::fs::create_dir_all(&t) {
            self.injoignable(projet, &format!("Dossier de travail impossible à créer ({e})"), 0);
            return None;
        }
        // Un dossier de travail qui serait un lien (jonction, lien symbolique) n'est jamais utilisé.
        if std::fs::symlink_metadata(&t).map(|m| travail::est_un_lien(&m)).unwrap_or(true) {
            self.injoignable(projet, "Le dossier .ytd-en-cours est un lien vers ailleurs : retire-le, la file reprendra.", 0);
            return None;
        }
        disque::cacher(&t);
        Some(t)
    }

    /// Met le projet en attente. `besoin` : octets à retrouver avant de reprendre (0 : le dossier suffit).
    fn injoignable(&self, projet: &Projet, message: &str, besoin: u64) {
        journal::ecrire("moteur", &format!("projet {} injoignable : {message}", projet.id));
        self.injoignables
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .insert(projet.id.clone(), Attente { besoin, depuis: maintenant() });
        if self.fermeture.load(Ordering::SeqCst) {
            return;
        }
        let a_arreter = self.service.modifier(|m| m.projet_injoignable(&projet.id, message));
        for c in a_arreter {
            self.arreter(c);
        }
    }

    fn assez_de_place(&self, projet: &Projet, besoin: u64) -> bool {
        match disque::place_libre(Path::new(&projet.dossier)) {
            Ok(libre) if libre < besoin => {
                self.injoignable(projet, "Disque plein : libère de la place, la file reprendra seule.", besoin);
                false
            }
            _ => true,
        }
    }

    fn echec(&self, ctx: &Contexte, message: &str, suite: Suite) {
        let ligne = &ctx.ligne;
        // Ni titre ni identifiant de vidéo au journal (un message de yt-dlp peut contenir l'identifiant).
        journal::ecrire("moteur", &format!("vidéo {} : {}", ligne.cle, message.replace(ligne.video.texte(), "<vidéo>")));
        // L'attente de connexion est annoncée comme une erreur : David doit agir (le toast mène à la fenêtre).
        let definitive = matches!(suite, Suite::Definitive | Suite::Retelecharger | Suite::AttendreConnexion);
        if self.rapporter(ligne.cle, ligne.execution, |m| m.echec(ligne.cle, message, suite)).is_ok() && definitive {
            let titre = ligne.infos.as_ref().map(|i| i.titre.clone()).unwrap_or_else(|| ligne.video.to_string());
            (self.sur_evenement)(Evenement::Erreur { titre, projet_id: ctx.projet.id.clone(), message: message.to_string() });
        }
    }

    /// Lance un programme pour une tâche : créé suspendu, puis relancé seulement si l'arrêt n'est pas demandé et que la
    /// vidéo est toujours à cette exécution et cette étape. Lit la sortie ligne par ligne (en octets : une ligne non
    /// UTF-8 n'arrête pas la lecture). Rend (code, fin de la sortie d'erreur), ou `None` si rien n'a tourné.
    fn lancer_suivi(
        &self,
        ctx: &Contexte,
        etape: Etape,
        exe: &Path,
        args: &[String],
        mut ligne_lue: impl FnMut(&str),
    ) -> Option<(u32, String)> {
        let (cle, execution) = (ctx.ligne.cle, ctx.ligne.execution);
        let mut p = match Processus::lancer_suspendu(exe, args) {
            Ok(p) => p,
            Err(e) => {
                // Jamais muet : la vidéo passe en erreur au lieu de rester bloquée sur son étape (passe finale).
                let nom = exe.file_stem().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
                self.echec(ctx, &format!("Impossible de lancer {nom} ({e}) : « Réessayer » dans un instant."), Suite::Definitive);
                return None;
            }
        };
        {
            let mut taches = self.taches();
            let permis = taches.get(&cle).is_some_and(|t| t.execution == execution && !t.arret_demande)
                && !self.fermeture.load(Ordering::SeqCst)
                && self.toujours(cle, execution, etape);
            if !permis {
                return None; // `p` est détruit sans avoir tourné : son job l'arrête.
            }
            if let Some(t) = taches.get_mut(&cle) {
                t.arreteur = Some(p.arreteur());
            }
            p.relancer();
        }
        let mut erreurs = p.erreurs.take();
        let fil = std::thread::spawn(move || {
            let mut o = Vec::new();
            if let Some(e) = erreurs.as_mut() {
                let _ = e.read_to_end(&mut o);
            }
            // Seule la fin compte, et reste bornée.
            let t = String::from_utf8_lossy(&o).into_owned();
            let debut = t.len().saturating_sub(16 * 1024);
            t[t.floor_char_boundary(debut)..].to_string()
        });
        if let Some(s) = p.sortie.take() {
            for brute in BufReader::new(s).split(b'\n').map_while(Result::ok) {
                ligne_lue(String::from_utf8_lossy(&brute).trim_end_matches('\r'));
            }
        }
        let code = p.attendre().unwrap_or(1);
        let erreurs = fil.join().unwrap_or_default();
        if let Some(t) = self.taches().get_mut(&cle)
            && t.execution == execution
        {
            t.arreteur = None;
        }
        // « Quitter » : on ne suit pas le chemin d'échec (il effacerait des .part ou une conversion finie).
        if self.fermeture.load(Ordering::SeqCst) {
            return None;
        }
        Some((code, erreurs))
    }

    /// Retire la tâche, seulement si c'est bien la sienne.
    fn fin_de_tache(&self, cle: u64, execution: u64) {
        let mut taches = self.taches();
        if taches.get(&cle).is_some_and(|t| t.execution == execution) {
            taches.remove(&cle);
        }
        drop(taches);
        self.reveiller();
    }

    /// Le compte de secours est utilisable : connecté selon la mémoire **et** présent sur le disque (un fichier resté
    /// après un « Effacer » raté n'est jamais utilisé).
    fn secours_disponible(&self) -> bool {
        self.service.lire(|m| m.secours_connecte_le.is_some()) && secours::connecte()
    }

    /// Une copie des cookies du compte de secours pour l'essai 3, avec le jeton de l'essai réservé (plafond par heure,
    /// compteur gardé dans la mémoire : il survit à un redémarrage). Sans compte, la vidéo attend la reconnexion ;
    /// plafond atteint, elle attend le prochain essai libre.
    fn cookies_pour(&self, ligne: &Ligne) -> Result<Option<(secours::CopieEssai, Essai)>, (String, Suite)> {
        if ligne.essai != 3 {
            return Ok(None);
        }
        let attendre_connexion =
            || ("YouTube demande une connexion : reconnecte le compte de secours, la vidéo repartira seule.".to_string(), Suite::AttendreConnexion);
        if !self.secours_disponible() {
            return Err(attendre_connexion());
        }
        let (jeton, connecte_le) = self
            .service
            .modifier(|m| m.reserver_essai_secours(maintenant(), ESSAIS_SECOURS_PAR_HEURE).map(|j| (j, m.secours_connecte_le)))
            .map_err(|libre_a| (format!("Attend un essai libre avec le compte de secours ({ESSAIS_SECOURS_PAR_HEURE} par heure)"), Suite::PlusTard(libre_a)))?;
        match secours::copie_pour_essai(&travail::prefixe(ligne)) {
            Some(c) => Ok(Some((c, Essai { jeton, connecte_le }))),
            // Compte connecté mais copie impossible (fichier illisible, disque C: plein) : erreur franche, jamais
            // « attend la connexion » — le filet de `tour` la relancerait sans fin (relecture n° 2).
            None => {
                self.service.modifier(|m| m.rendre_essai_secours(jeton));
                Err(("Cookies du compte de secours illisibles : reconnecte-le, ou libère de la place sur C:, puis « Réessayer ».".into(), Suite::Definitive))
            }
        }
    }

    /// Cookies refusés par YouTube (expirés) : l'essai réservé est rendu (rien n'a été servi avec ce compte), et les
    /// cookies sont effacés — sauf si David a reconnecté le compte pendant l'essai (revue du 29/12 : une tâche partie
    /// avec les anciens cookies n'efface jamais les nouveaux).
    /// Rend vrai si les cookies ont été renouvelés pendant l'essai (la vidéo réessaiera avec les nouveaux).
    fn cookies_refuses(&self, erreurs: &str, essai: Option<Essai>) -> bool {
        if !recette::cookies_expires(erreurs) {
            return false;
        }
        let effacer = self.service.modifier(|m| {
            if let Some(e) = essai {
                m.rendre_essai_secours(e.jeton);
            }
            let toujours_les_memes = essai.is_none_or(|e| m.secours_connecte_le == e.connecte_le);
            if toujours_les_memes {
                m.secours_connecte_le = None;
            }
            toujours_les_memes
        });
        if effacer {
            journal::ecrire("moteur", "cookies du compte de secours refusés par YouTube : effacés, à reconnecter");
            let _ = secours::effacer();
        }
        !effacer
    }

    /// Un échec de yt-dlp : disque plein → attente du projet ; sinon classement et essai suivant éventuel.
    fn echec_ytdlp(&self, ctx: &Contexte, erreurs: &str, dossier_travail: &Path, essai: Option<Essai>) {
        if recette::disque_plein(erreurs) {
            let besoin = ctx.ligne.infos.as_ref().and_then(|i| i.taille).map_or(1 << 30, |t| t + t / 5);
            return self.injoignable(&ctx.projet, "Disque plein : libère de la place, la file reprendra seule.", besoin);
        }
        if self.cookies_refuses(erreurs, essai) && self.secours_disponible() {
            // Anciens cookies refusés, mais David a reconnecté pendant l'essai : nouvel essai avec les nouveaux (le
            // filet de `tour` relance aussitôt la vidéo, le compte étant connecté).
            return self.echec(ctx, "cookies renouvelés pendant l'essai : nouvel essai", Suite::AttendreConnexion);
        }
        let (m, s) = recette::classer_echec_ytdlp(erreurs, ctx.ligne.essai, self.secours_disponible());
        if matches!(s, Suite::EssaiSuivant(_)) {
            // Les restes d'un essai ne correspondent plus au suivant (format de repli, ou essai avec cookies).
            travail::effacer_ligne(dossier_travail, &ctx.ligne);
        }
        self.echec(ctx, &m, s);
    }

    fn telecharger(&self, cle: u64, execution: u64) {
        let Some(ctx) = self.contexte(cle, execution) else { return };
        let ligne = &ctx.ligne;
        let Some(dossier_travail) = self.preparer_dossier(&ctx.projet) else { return };
        if let Some(t) = ligne.infos.as_ref().and_then(|i| taille_attendue(i, ligne.passage))
            && !self.assez_de_place(&ctx.projet, t + t / 5)
        {
            return;
        }
        let outils = self.outils();
        let Some(ytdlp) = outils.ytdlp.clone() else {
            return self.echec(&ctx, "yt-dlp est absent : réinstalle YouTube Downloader.", Suite::Definitive);
        };
        let (cookies, essai) = match self.cookies_pour(ligne) {
            Ok(Some((c, j))) => (Some(c), Some(j)),
            Ok(None) => (None, None),
            Err((m, suite)) => return self.echec(&ctx, &m, suite),
        };
        let chemin_cookies = cookies.as_ref().map(|c| c.chemin().to_path_buf());
        let url = ligne.video.url();
        let node = outils.node.as_deref();

        // 1. Informations.
        let mut sortie = String::new();
        let args = recette::args_infos(&url, chemin_cookies.as_deref(), node);
        let Some((code, erreurs)) = self.lancer_suivi(&ctx, Etape::Informations, &ytdlp, &args, |l| {
            sortie.push_str(l);
            sortie.push('\n');
        }) else {
            return;
        };
        if !self.toujours(cle, execution, Etape::Informations) {
            return;
        }
        if code != 0 {
            return self.echec_ytdlp(&ctx, &erreurs, &dossier_travail, essai);
        }
        let infos = match recette::lire_infos(&sortie) {
            Ok(i) => i,
            Err(m) => return self.echec(&ctx, &m, Suite::Definitive),
        };
        // Un passage : bornes vérifiées dès que la durée est connue ; récupéré par morceau s'il est court (règle 9).
        let mut section: Option<(String, f64)> = None;
        if let (Some(p), Some(d)) = (ligne.passage, infos.duree) {
            if let Err(m) = p.bornes(d) {
                return self.echec(&ctx, &m, Suite::Definitive);
            }
            if p.par_morceau(d)
                && let (Some(s), Ok(c)) = (p.section(d), recette::coupe(&p, d, None))
            {
                let longueur = c.duree + c.depuis + f64::from(ytd_coeur::passage::MARGE);
                section = Some((s, longueur));
            }
        }
        if let Some(t) = taille_attendue(&infos, ligne.passage)
            && !self.assez_de_place(&ctx.projet, t + t / 5)
        {
            return;
        }
        if self.rapporter(cle, execution, |m| m.infos_recues(cle, infos)).is_err() {
            return;
        }

        // 2. Téléchargement.
        let modele = dossier_travail.join(format!("{}.source.%(ext)s", travail::prefixe(ligne)));
        let ffmpeg_dossier = outils.ffmpeg.as_ref().and_then(|f| f.parent().map(Path::to_path_buf));
        let args = recette::args_telechargement(
            &url,
            ligne.essai,
            &modele,
            chemin_cookies.as_deref(),
            ffmpeg_dossier.as_deref(),
            node,
            section.as_ref().map(|(s, _)| s.as_str()),
        );
        let longueur_section = section.as_ref().map(|(_, l)| *l);
        let mut fichier: Option<PathBuf> = None;
        let service = Arc::clone(&self.service);
        let Some((code, erreurs)) = self.lancer_suivi(&ctx, Etape::Telechargement, &ytdlp, &args, |l| {
            // Un passage est récupéré par ffmpeg, qui écrit `out_time_us=…` ; yt-dlp n'écrit son pourcentage qu'à la fin.
            if let Some(p) = recette::progression_ffmpeg(l, longueur_section) {
                service.progression(cle, p);
            } else if let Some(p) = recette::progression_ytdlp(l) {
                service.progression(cle, p);
            } else if !l.starts_with('[') && !l.trim().is_empty() && Path::new(l.trim()).is_absolute() {
                fichier = Some(PathBuf::from(l.trim()));
            }
        }) else {
            return;
        };
        drop(cookies);
        if !self.toujours(cle, execution, Etape::Telechargement) {
            return;
        }
        if code != 0 {
            return self.echec_ytdlp(&ctx, &erreurs, &dossier_travail, essai);
        }
        // La source est le fichier que yt-dlp a nommé, dans le dossier de travail, et rien d'autre.
        let prefixe_source = format!("{}.source.", travail::prefixe(ligne));
        let nom_source = fichier
            .filter(|f| f.is_file())
            .filter(|f| f.parent().is_some_and(|d| d.as_os_str().eq_ignore_ascii_case(dossier_travail.as_os_str())))
            .and_then(|f| f.file_name().map(|n| n.to_string_lossy().into_owned()))
            .filter(|n| n.starts_with(&prefixe_source));
        let Some(nom_source) = nom_source else {
            return self.echec(&ctx, "yt-dlp a terminé sans fichier lisible.", Suite::Retelecharger);
        };
        // Les restes (image seule d'un essai précédent, fragments) partent : ils ne seront jamais pris pour la source.
        travail::effacer_ligne_sauf(&dossier_travail, ligne, Some(&nom_source));
        journal::ecrire("moteur", &format!("vidéo {cle} téléchargée"));
        let _ = self.rapporter(cle, execution, |m| {
            m.telechargement_fini(cle)?;
            if let Some(l) = m.lignes.iter_mut().find(|l| l.cle == cle) {
                l.source = Some(nom_source);
            }
            Ok(())
        });
    }

    fn preparer(&self, cle: u64, execution: u64) {
        let Some(ctx) = self.contexte(cle, execution) else { return };
        let ligne = &ctx.ligne;
        let Some(dossier_travail) = self.preparer_dossier(&ctx.projet) else { return };
        let outils = self.outils();
        let (Some(ffmpeg), Some(ffprobe)) = (outils.ffmpeg.clone(), outils.ffprobe.clone()) else {
            return self.echec(&ctx, "ffmpeg ou ffprobe introuvable : installe ffmpeg (WinGet).", Suite::Definitive);
        };
        let source = ligne.source.as_ref().map(|n| dossier_travail.join(n)).filter(|s| s.is_file());
        let Some(source) = source else {
            return self.echec(&ctx, "Fichier téléchargé introuvable : « Réessayer » le retéléchargera.", Suite::Retelecharger);
        };
        let taille = std::fs::metadata(&source).map(|m| m.len()).unwrap_or(0);
        if !self.assez_de_place(&ctx.projet, taille) {
            return;
        }

        // Ce que contient la source (ffprobe, inscrit et arrêtable comme les autres).
        let mut json = String::new();
        let mut args: Vec<String> =
            ["-v", "error", "-show_entries", "stream=codec_type,codec_name,pix_fmt:format=duration", "-of", "json"]
                .map(String::from)
                .to_vec();
        args.push(source.to_string_lossy().into_owned());
        let Some((code, _)) = self.lancer_suivi(&ctx, Etape::Preparation, &ffprobe, &args, |l| {
            json.push_str(l);
            json.push('\n');
        }) else {
            return;
        };
        let flux: serde_json::Value = serde_json::from_str(&json).unwrap_or_default();
        // Retélécharger, c'est d'abord effacer la source abîmée : sinon yt-dlp la trouve, la dit « déjà téléchargée » et
        // rend le même fichier (relecture de la PR, 28/12).
        if code != 0 || flux["streams"].as_array().is_none() {
            travail::effacer_ligne(&dossier_travail, ligne);
            return self.echec(&ctx, "Le fichier téléchargé est illisible : « Réessayer » le retéléchargera.", Suite::Retelecharger);
        }
        let trouver = |t: &str| flux["streams"].as_array().and_then(|a| a.iter().find(|s| s["codec_type"] == t)).cloned();
        let Some(image) = trouver("video") else {
            travail::effacer_ligne(&dossier_travail, ligne);
            return self.echec(&ctx, "Le fichier téléchargé ne contient pas d'image : « Réessayer » le retéléchargera.", Suite::Retelecharger);
        };
        let son = trouver("audio").and_then(|s| s["codec_name"].as_str().map(str::to_string));
        let duree_source = flux["format"]["duration"].as_str().and_then(|d| d.parse::<f64>().ok());
        let plan = recette::plan_image(image["codec_name"].as_str().unwrap_or(""), image["pix_fmt"].as_str().unwrap_or(""));
        // Un passage : où couper, recalculé ici à chaque préparation (règle 1) ; il est toujours réencodé (règle 2).
        let coupe = match (ligne.passage, ligne.infos.as_ref().and_then(|i| i.duree).or(duree_source)) {
            (Some(p), Some(d)) => match recette::coupe(&p, d, duree_source) {
                Ok(c) => Some(c),
                Err(m) => return self.echec(&ctx, &m, Suite::Definitive),
            },
            (Some(_), None) => return self.echec(&ctx, "Durée de la vidéo inconnue : impossible d'en couper un passage.", Suite::Definitive),
            (None, _) => None,
        };
        if (!plan.copie || coupe.is_some()) && outils.sans_nvenc {
            return self.echec(&ctx, "Ce ffmpeg ne sait pas encoder avec la carte graphique (hevc_nvenc).", Suite::Definitive);
        }

        // Préparation.
        let sortie = dossier_travail.join(format!("{}.mp4", travail::prefixe(ligne)));
        let _ = travail::supprimer_avec_reessais(&sortie);
        let duree = match coupe {
            Some(c) => Some(c.duree),
            None => ligne.infos.as_ref().and_then(|i| i.duree).or(duree_source),
        };
        let service = Arc::clone(&self.service);
        let args = recette::args_ffmpeg(&source, &sortie, plan, son.as_deref(), coupe);
        let Some((code, erreurs)) =
            self.lancer_suivi(&ctx, Etape::Preparation, &ffmpeg, &args, |l| {
                if let Some(p) = recette::progression_ffmpeg(l, duree) {
                    service.progression(cle, p);
                }
            })
        else {
            let _ = travail::supprimer_avec_reessais(&sortie);
            return;
        };
        if !self.toujours(cle, execution, Etape::Preparation) {
            let _ = travail::supprimer_avec_reessais(&sortie);
            return;
        }
        if code != 0 {
            let _ = travail::supprimer_avec_reessais(&sortie);
            if recette::disque_plein(&erreurs) {
                return self.injoignable(&ctx.projet, "Disque plein : libère de la place, la file reprendra seule.", taille);
            }
            if recette::nvenc_indisponible(&erreurs) {
                let m = format!("Carte graphique occupée — nouvel essai à {}", heure_dans(ATTENTE_NVENC));
                return self.echec(&ctx, &m, Suite::PlusTard(maintenant() + ATTENTE_NVENC));
            }
            let derniere = erreurs.lines().rev().find(|l| !l.trim().is_empty()).unwrap_or("voir le journal");
            return self.echec(&ctx, &format!("La préparation a échoué : {}", derniere.trim()), Suite::Definitive);
        }
        if self.rapporter(cle, execution, |m| m.preparation_finie(cle)).is_err() {
            let _ = travail::supprimer_avec_reessais(&sortie);
            return;
        }

        // Vérification : ffprobe relit le .mp4 final ; un code 0 ne suffit pas. Durée à 2 s près, et le son présent si
        // la source en avait.
        let mut relu = String::new();
        let mut args: Vec<String> =
            ["-v", "error", "-show_entries", "stream=codec_type:format=duration", "-of", "json"].map(String::from).to_vec();
        args.push(sortie.to_string_lossy().into_owned());
        let lu = self.lancer_suivi(&ctx, Etape::Verification, &ffprobe, &args, |l| {
            relu.push_str(l);
            relu.push('\n');
        });
        if lu.is_none() || !self.toujours(cle, execution, Etape::Verification) {
            let _ = travail::supprimer_avec_reessais(&sortie);
            return;
        }
        let v: serde_json::Value = serde_json::from_str(&relu).unwrap_or_default();
        let duree_relue = v["format"]["duration"].as_str().and_then(|d| d.parse::<f64>().ok()).unwrap_or(0.0);
        let a_le_son = v["streams"].as_array().is_some_and(|a| a.iter().any(|s| s["codec_type"] == "audio"));
        let taille_finale = std::fs::metadata(&sortie).map(|m| m.len()).unwrap_or(0);
        let tolerance = if coupe.is_some() { 0.5 } else { 2.0 };
        if taille_finale < 1000 || !recette::duree_conforme(duree, duree_relue, tolerance) || (son.is_some() && !a_le_son) {
            let _ = travail::supprimer_avec_reessais(&sortie);
            return self.echec(&ctx, "Fichier final incomplet (durée, son ou taille incorrects).", Suite::Definitive);
        }

        // Rangement sans écrasement : le nom prévu est écrit dans la mémoire AVANT le renommage.
        let titre = ligne.infos.as_ref().map(|i| i.titre.clone()).unwrap_or_default();
        let dossier = PathBuf::from(&ctx.projet.dossier);
        let suffixe = ligne.passage.map(|p| p.suffixe());
        let base = noms::nom_de_base_passage(&titre, &ligne.video, &dossier, "mp4", suffixe.as_deref());
        let mut range = false;
        for nom in noms::candidats(&base, "mp4") {
            if self.rapporter(cle, execution, |m| m.nom_final_prevu(cle, &nom)).is_err() {
                let _ = travail::supprimer_avec_reessais(&sortie);
                return;
            }
            match disque::deplacer_sans_ecraser(&sortie, &dossier.join(&nom)) {
                Deplacement::Fait => {
                    range = true;
                    break;
                }
                Deplacement::NomPris => continue,
                Deplacement::Echec(e) => {
                    return self.echec(&ctx, &format!("Rangement impossible ({e})"), Suite::Definitive);
                }
            }
        }
        if !range {
            return self.echec(&ctx, "Rangement impossible : trop de fichiers portent déjà ce nom.", Suite::Definitive);
        }
        if self.rapporter(cle, execution, |m| m.rangee(cle, maintenant())).is_err() {
            // Annulée ou retirée pendant le renommage : le fichier est dans le projet (le logiciel n'efface jamais
            // une vidéo rangée), mais il n'est pas compté.
            journal::ecrire("moteur", &format!("vidéo {cle} rangée après son annulation : fichier gardé, hors de la liste"));
            return;
        }
        let b = travail::effacer_ligne(&dossier_travail, ligne);
        if !b.echecs.is_empty() {
            journal::ecrire("moteur", &format!("source non effacée : {}", b.echecs.join(", ")));
        }
        journal::ecrire("moteur", &format!("vidéo {cle} rangée"));
        (self.sur_evenement)(Evenement::Rangee { titre, projet_id: ctx.projet.id.clone(), projet: ctx.projet.nom.clone() });
    }
}

/// Au démarrage, après le verrou : reconnaît les rangements faits juste avant une coupure, puis balaye les dossiers
/// de travail (seulement les fichiers qu'aucune ligne ne référence — G13). Les accès au disque se font hors du verrou.
pub fn remettre_d_aplomb(service: &Service) {
    let verifs: Vec<(u64, PathBuf, PathBuf)> = service.lire(|m| {
        m.lignes
            .iter()
            .filter(|l| l.etape == Etape::Verification && l.nom_final.is_some())
            .filter_map(|l| {
                let d = PathBuf::from(&m.projet(&l.projet)?.dossier);
                let nom = l.nom_final.clone()?;
                Some((l.cle, d.join(nom), travail::dossier_travail(&d).join(format!("{}.mp4", travail::prefixe(l)))))
            })
            .collect()
    });
    let ranges: Vec<u64> = verifs.into_iter().filter(|(_, f, t)| f.is_file() && !t.exists()).map(|(c, _, _)| c).collect();
    service.modifier(|m| m.apres_redemarrage(maintenant(), |l| ranges.contains(&l.cle)));
    let projets: Vec<(String, PathBuf)> = service.lire(|m| m.projets.iter().map(|p| (p.id.clone(), PathBuf::from(&p.dossier))).collect());
    for (id, dossier) in projets {
        let refs = service.lire(|m| m.prefixes_references(&id));
        let b = travail::balayer(&travail::dossier_travail(&dossier), &refs);
        if !b.effaces.is_empty() || !b.echecs.is_empty() || !b.ignores.is_empty() {
            journal::ecrire(
                "moteur",
                &format!("balayage du projet {id} : {} effacés, {} ignorés, {} échecs", b.effaces.len(), b.ignores.len(), b.echecs.len()),
            );
        }
    }
}
