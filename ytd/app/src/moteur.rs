//! Le moteur (lot 3) : démarre ce que la file permet, fait travailler yt-dlp, ffprobe et ffmpeg, et rapporte au cœur.
//!
//! Chaque vidéo active a un fil et un [`Arreteur`] (son job Windows). Pause, annulation, retrait et « Tout mettre en
//! pause » arrêtent le job ; le cœur ignore alors les rapports d'une étape quittée. Les fichiers de travail vivent dans
//! `<dossier du projet>\.ytd-en-cours\` sous le préfixe `<id>-<clé>` ; seul ce dossier est jamais effacé.

use std::collections::{HashMap, VecDeque};
use std::io::{BufRead, BufReader, Read};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Condvar, Mutex};
use std::time::Duration;

use ytd_coeur::file::{Action, Suite};
use ytd_coeur::{noms, recette, travail, Etape, Ligne, Projet};

use crate::disque::{self, Deplacement};
use crate::outils::Outils;
use crate::processus::{self, Arreteur, Processus};
use crate::service::{Service, maintenant};
use crate::{journal, secours};

/// Carte graphique occupée (D3) : nouvel essai dans 10 min.
const ATTENTE_NVENC: u64 = 600;
/// Au plus 3 essais avec le compte de secours par heure, tous projets confondus.
const ESSAIS_SECOURS_PAR_HEURE: usize = 3;

/// Ce que le moteur signale à la fenêtre (notifications, lot 5).
#[allow(dead_code)] // champs lus par les notifications de la fenêtre (lot 5)
#[derive(Debug, Clone)]
pub enum Evenement {
    Rangee { titre: String, projet: String },
    Erreur { titre: String, message: String },
}

pub struct Moteur {
    service: Arc<Service>,
    outils: Mutex<Outils>,
    taches: Mutex<HashMap<u64, Arreteur>>,
    essais_secours: Mutex<VecDeque<u64>>,
    reveil: (Mutex<bool>, Condvar),
    sur_evenement: Box<dyn Fn(Evenement) + Send + Sync>,
}

impl std::fmt::Debug for Moteur {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Moteur").finish_non_exhaustive()
    }
}

/// Rend l'heure locale `hh:mm` d'un instant Unix proche (pour « nouvel essai à hh:mm »).
fn heure_dans(secondes: u64) -> String {
    let (_, h) = crate::systeme::date_heure_locales();
    let mut parties = h.split(':').map(|x| x.parse::<u64>().unwrap_or(0));
    let (hh, mm) = (parties.next().unwrap_or(0), parties.next().unwrap_or(0));
    let total = (hh * 60 + mm + secondes.div_ceil(60)) % (24 * 60);
    format!("{:02}:{:02}", total / 60, total % 60)
}

impl Moteur {
    pub fn nouveau(service: Arc<Service>, outils: Outils, sur_evenement: Box<dyn Fn(Evenement) + Send + Sync>) -> Arc<Moteur> {
        Arc::new(Moteur {
            service,
            outils: Mutex::new(outils),
            taches: Mutex::new(HashMap::new()),
            essais_secours: Mutex::new(VecDeque::new()),
            reveil: (Mutex::new(false), Condvar::new()),
            sur_evenement,
        })
    }

    pub fn outils(&self) -> Outils {
        self.outils.lock().unwrap_or_else(|e| e.into_inner()).clone()
    }

    /// Démarre la boucle : réveil à chaque changement de la file, et toutes les 5 s (disques revenus, D3).
    pub fn demarrer(self: &Arc<Self>) {
        let m = Arc::clone(self);
        let _ = std::thread::Builder::new().name("moteur".into()).spawn(move || {
            loop {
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
        // Disques revenus : reprise automatique des projets injoignables.
        let revenus: Vec<String> = self.service.lire(|m| {
            m.projets
                .iter()
                .filter(|p| m.lignes.iter().any(|l| l.projet == p.id && l.etape == Etape::ProjetInjoignable))
                .filter(|p| Path::new(&p.dossier).is_dir())
                .map(|p| p.id.clone())
                .collect()
        });
        for p in revenus {
            journal::ecrire("moteur", &format!("projet {p} de nouveau joignable"));
            self.service.modifier(|m| m.projet_revenu(&p));
        }
        let actions = self.service.modifier(|m| m.demarrer_suivantes(maintenant()));
        for a in actions {
            let m = Arc::clone(self);
            let _ = std::thread::Builder::new().name("tache".into()).spawn(move || match a {
                Action::Telecharger(cle) => m.telecharger(cle),
                Action::Preparer(cle) => m.preparer(cle),
            });
        }
        if self.taches.lock().unwrap_or_else(|e| e.into_inner()).is_empty() {
            let o = self.outils();
            if o.mise_a_jour_due() {
                let _ = o.mettre_a_jour_ytdlp();
            }
        }
    }

    // ─── Actions de David (fenêtre, branchées au lot 5) ───

    /// Arrête ce qui tourne pour une vidéo (son job entier).
    fn arreter(&self, cle: u64) {
        if let Some(a) = self.taches.lock().unwrap_or_else(|e| e.into_inner()).get(&cle) {
            a.arreter();
        }
    }

    /// Attend (10 s au plus) que le fil d'une vidéo soit fini, puis efface ses fichiers de travail.
    #[allow(dead_code)] // appelé par la fenêtre (lot 5)
    fn effacer_apres_arret(self: &Arc<Self>, ligne: Ligne, dossier: PathBuf) {
        let m = Arc::clone(self);
        std::thread::spawn(move || {
            for _ in 0..100 {
                if !m.taches.lock().unwrap_or_else(|e| e.into_inner()).contains_key(&ligne.cle) {
                    break;
                }
                std::thread::sleep(Duration::from_millis(100));
            }
            let b = travail::effacer_ligne(&travail::dossier_travail(&dossier), &ligne);
            if !b.echecs.is_empty() {
                journal::ecrire("moteur", &format!("fichiers de travail non effacés : {}", b.echecs.join(", ")));
            }
        });
    }

    #[allow(dead_code)] // appelé par la fenêtre (lot 5)
    pub fn pause(&self, cle: u64) -> Result<(), String> {
        self.service.modifier(|m| m.pause(cle)).map_err(|e| e.to_string())?;
        self.arreter(cle);
        self.reveiller();
        Ok(())
    }

    #[allow(dead_code)] // appelé par la fenêtre (lot 5)
    pub fn reprendre(&self, cle: u64) -> Result<(), String> {
        self.service.modifier(|m| m.reprendre(cle)).map_err(|e| e.to_string())?;
        self.reveiller();
        Ok(())
    }

    #[allow(dead_code)] // appelé par la fenêtre (lot 5)
    pub fn annuler(self: &Arc<Self>, cle: u64) -> Result<(), String> {
        let (ligne, dossier) = self.ligne_et_dossier(cle).ok_or("vidéo inconnue")?;
        self.service.modifier(|m| m.annuler(cle)).map_err(|e| e.to_string())?;
        self.arreter(cle);
        self.effacer_apres_arret(ligne, dossier);
        self.reveiller();
        Ok(())
    }

    /// « Retirer du projet » (D2) : le fichier rangé reste ; les fichiers de travail d'une vidéo non rangée partent.
    #[allow(dead_code)] // appelé par la fenêtre (lot 5)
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

    #[allow(dead_code)] // appelé par la fenêtre (lot 5)
    pub fn reessayer(&self, cle: u64) -> Result<(), String> {
        self.service.modifier(|m| m.reessayer(cle)).map_err(|e| e.to_string())?;
        self.reveiller();
        Ok(())
    }

    #[allow(dead_code)] // appelé par la fenêtre (lot 5)
    pub fn tout_mettre_en_pause(&self) {
        let a_arreter = self.service.modifier(|m| m.tout_mettre_en_pause());
        for cle in a_arreter {
            self.arreter(cle);
        }
    }

    #[allow(dead_code)] // appelé par la fenêtre (lot 5)
    pub fn tout_reprendre(&self) {
        self.service.modifier(|m| m.tout_reprendre());
        self.reveiller();
    }

    /// « Quitter » : arrête tout proprement ; les `.part` sont gardés et la file reprendra au prochain lancement.
    #[allow(dead_code)] // appelé par la fenêtre (lot 5)
    pub fn arreter_tout(&self) {
        for a in self.taches.lock().unwrap_or_else(|e| e.into_inner()).values() {
            a.arreter();
        }
    }

    #[allow(dead_code)] // appelé par la fenêtre (lot 5)
    pub fn nombre_actives(&self) -> usize {
        self.taches.lock().unwrap_or_else(|e| e.into_inner()).len()
    }

    // ─── Le travail ───

    fn ligne_et_dossier(&self, cle: u64) -> Option<(Ligne, PathBuf)> {
        self.service.lire(|m| {
            let l = m.ligne(cle)?.clone();
            let p = m.projet(&l.projet)?;
            Some((l, PathBuf::from(&p.dossier)))
        })
    }

    fn projet_de(&self, ligne: &Ligne) -> Option<Projet> {
        self.service.lire(|m| m.projet(&ligne.projet).cloned())
    }

    /// Le dossier de travail, prêt ; sinon le projet passe « injoignable » (disque débranché, dossier déplacé).
    fn preparer_dossier(&self, projet: &Projet) -> Option<PathBuf> {
        let dossier = Path::new(&projet.dossier);
        if !dossier.is_dir() {
            self.injoignable(projet, "Dossier du projet introuvable : disque débranché ou dossier déplacé ?");
            return None;
        }
        let t = travail::dossier_travail(dossier);
        if let Err(e) = std::fs::create_dir_all(&t) {
            self.injoignable(projet, &format!("Dossier de travail impossible à créer ({e})"));
            return None;
        }
        // Un dossier de travail qui serait un lien (jonction, lien symbolique) n'est jamais utilisé.
        if std::fs::symlink_metadata(&t).map(|m| travail::est_un_lien(&m)).unwrap_or(true) {
            self.injoignable(projet, "Le dossier .ytd-en-cours est un lien vers ailleurs : retire-le, la file reprendra.");
            return None;
        }
        disque::cacher(&t);
        Some(t)
    }

    fn injoignable(&self, projet: &Projet, message: &str) {
        journal::ecrire("moteur", &format!("projet {} injoignable : {message}", projet.id));
        let a_arreter = self.service.modifier(|m| m.projet_injoignable(&projet.id, message));
        for c in a_arreter {
            self.arreter(c);
        }
    }

    fn assez_de_place(&self, projet: &Projet, besoin: u64) -> bool {
        match disque::place_libre(Path::new(&projet.dossier)) {
            Ok(libre) if libre < besoin => {
                self.injoignable(projet, "Disque plein : libère de la place, la file reprendra seule.");
                false
            }
            _ => true,
        }
    }

    fn echec(&self, ligne: &Ligne, message: &str, suite: Suite) {
        // Ni titre ni identifiant de vidéo au journal (un message de yt-dlp peut contenir l'identifiant).
        journal::ecrire("moteur", &format!("vidéo {} : {}", ligne.cle, message.replace(ligne.video.texte(), "<vidéo>")));
        let definitive = matches!(suite, Suite::Definitive);
        if self.service.modifier(|m| m.echec(ligne.cle, message, suite)).is_ok() && definitive {
            let titre = ligne.infos.as_ref().map(|i| i.titre.clone()).unwrap_or_else(|| ligne.video.to_string());
            (self.sur_evenement)(Evenement::Erreur { titre, message: message.to_string() });
        }
    }

    /// Lance un programme pour la vidéo `cle`, en lisant sa sortie ligne par ligne. Rend (code, fin de la sortie
    /// d'erreur), ou `None` si le lancement a échoué. Le job est inscrit pour que pause et annulation l'arrêtent.
    fn lancer_suivi(&self, cle: u64, exe: &Path, args: &[String], mut ligne_lue: impl FnMut(&str)) -> Option<(u32, String)> {
        let mut p = match Processus::lancer(exe, args) {
            Ok(p) => p,
            Err(e) => {
                journal::ecrire("moteur", &format!("lancement de {} impossible ({e})", exe.display()));
                return None;
            }
        };
        self.taches.lock().unwrap_or_else(|e| e.into_inner()).insert(cle, p.arreteur());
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
            for l in BufReader::new(s).lines().map_while(Result::ok) {
                ligne_lue(&l);
            }
        }
        let code = p.attendre().unwrap_or(1);
        let erreurs = fil.join().unwrap_or_default();
        Some((code, erreurs))
    }

    fn fin_de_tache(&self, cle: u64) {
        self.taches.lock().unwrap_or_else(|e| e.into_inner()).remove(&cle);
        self.reveiller();
    }

    /// Une copie des cookies du compte de secours pour l'essai 3, dans la limite de 3 essais par heure.
    fn cookies_pour(&self, ligne: &Ligne) -> Result<Option<secours::CopieEssai>, String> {
        if ligne.essai != 3 {
            return Ok(None);
        }
        let mut essais = self.essais_secours.lock().unwrap_or_else(|e| e.into_inner());
        let maintenant = maintenant();
        while essais.front().is_some_and(|t| maintenant.saturating_sub(*t) > 3600) {
            essais.pop_front();
        }
        if essais.len() >= ESSAIS_SECOURS_PAR_HEURE {
            return Err("Trop d'essais avec le compte de secours cette heure-ci : réessaie un peu plus tard.".into());
        }
        let copie = secours::copie_pour_essai(&travail::prefixe(ligne))
            .ok_or("Le compte de secours n'est plus connecté : reconnecte-le dans les réglages.")?;
        essais.push_back(maintenant);
        Ok(Some(copie))
    }

    fn cookies_refuses(&self, erreurs: &str) {
        if recette::cookies_expires(erreurs) {
            journal::ecrire("moteur", "cookies du compte de secours refusés par YouTube : effacés, à reconnecter");
            let _ = secours::effacer();
            self.service.modifier(|m| m.secours_connecte_le = None);
        }
    }

    fn telecharger(self: Arc<Self>, cle: u64) {
        self.telecharger_interne(cle);
        self.fin_de_tache(cle);
    }

    fn telecharger_interne(&self, cle: u64) {
        let Some((ligne, _)) = self.ligne_et_dossier(cle) else { return };
        let Some(projet) = self.projet_de(&ligne) else { return };
        let Some(dossier_travail) = self.preparer_dossier(&projet) else { return };
        let outils = self.outils();
        let Some(ytdlp) = outils.ytdlp.clone() else {
            return self.echec(&ligne, "yt-dlp est absent : réinstalle YouTube Downloader.", Suite::Definitive);
        };
        let cookies = match self.cookies_pour(&ligne) {
            Ok(c) => c,
            Err(m) => return self.echec(&ligne, &m, Suite::Definitive),
        };
        let chemin_cookies = cookies.as_ref().map(|c| c.chemin().to_path_buf());
        let url = ligne.video.url();
        let secours_dispo = secours::connecte();

        // 1. Informations.
        let mut sortie = String::new();
        let Some((code, erreurs)) =
            self.lancer_suivi(cle, &ytdlp, &recette::args_infos(&url, chemin_cookies.as_deref(), outils.node.as_deref()), |l| {
                sortie.push_str(l);
                sortie.push('\n');
            })
        else {
            return self.echec(&ligne, "yt-dlp ne démarre pas.", Suite::Definitive);
        };
        if !self.toujours(cle, Etape::Informations) {
            return;
        }
        if code != 0 {
            self.cookies_refuses(&erreurs);
            let (m, s) = recette::classer_echec_ytdlp(&erreurs, ligne.essai, secours_dispo);
            return self.echec(&ligne, &m, s);
        }
        let infos = match recette::lire_infos(&sortie) {
            Ok(i) => i,
            Err(m) => return self.echec(&ligne, &m, Suite::Definitive),
        };
        if let Some(t) = infos.taille
            && !self.assez_de_place(&projet, t + t / 5)
        {
            return;
        }
        if self.service.modifier(|m| m.infos_recues(cle, infos)).is_err() {
            return;
        }

        // 2. Téléchargement.
        let modele = dossier_travail.join(format!("{}.source.%(ext)s", travail::prefixe(&ligne)));
        let ffmpeg_dossier = outils.ffmpeg.as_ref().and_then(|f| f.parent().map(Path::to_path_buf));
        let args = recette::args_telechargement(
            &url,
            ligne.essai,
            &modele,
            chemin_cookies.as_deref(),
            ffmpeg_dossier.as_deref(),
            outils.node.as_deref(),
        );
        let mut fichier: Option<PathBuf> = None;
        let service = Arc::clone(&self.service);
        let Some((code, erreurs)) = self.lancer_suivi(cle, &ytdlp, &args, |l| {
            if let Some(p) = recette::progression_ytdlp(l) {
                service.progression(cle, p);
            } else if !l.starts_with('[') && !l.trim().is_empty() && Path::new(l.trim()).is_absolute() {
                fichier = Some(PathBuf::from(l.trim()));
            }
        }) else {
            return self.echec(&ligne, "yt-dlp ne démarre pas.", Suite::Definitive);
        };
        drop(cookies);
        if !self.toujours(cle, Etape::Telechargement) {
            return;
        }
        if code != 0 {
            self.cookies_refuses(&erreurs);
            let (m, s) = recette::classer_echec_ytdlp(&erreurs, ligne.essai, secours_dispo);
            if s == Suite::EssaiSuivant(2) {
                // Les .part du premier essai ne correspondent plus au format de repli.
                travail::effacer_ligne(&dossier_travail, &ligne);
            }
            return self.echec(&ligne, &m, s);
        }
        let dans_le_travail = fichier.as_ref().is_some_and(|f| f.starts_with(&dossier_travail) && f.is_file());
        if !dans_le_travail {
            return self.echec(&ligne, "yt-dlp a terminé sans fichier lisible.", Suite::Definitive);
        }
        journal::ecrire("moteur", &format!("vidéo {cle} téléchargée"));
        let _ = self.service.modifier(|m| m.telechargement_fini(cle));
    }

    /// La vidéo est-elle toujours à l'étape attendue (pas mise en pause, annulée ou retirée entre-temps) ?
    fn toujours(&self, cle: u64, etape: Etape) -> bool {
        self.service.lire(|m| m.ligne(cle).is_some_and(|l| l.etape == etape))
    }

    fn preparer(self: Arc<Self>, cle: u64) {
        self.preparer_interne(cle);
        self.fin_de_tache(cle);
    }

    fn source(dossier_travail: &Path, ligne: &Ligne) -> Option<PathBuf> {
        let p = format!("{}.source.", travail::prefixe(ligne));
        std::fs::read_dir(dossier_travail).ok()?.flatten().map(|e| e.path()).find(|f| {
            let n = f.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
            n.starts_with(&p) && !n.ends_with(".part") && !n.ends_with(".ytdl") && !n.contains(".part-Frag")
        })
    }

    fn preparer_interne(&self, cle: u64) {
        let Some((ligne, _)) = self.ligne_et_dossier(cle) else { return };
        let Some(projet) = self.projet_de(&ligne) else { return };
        let Some(dossier_travail) = self.preparer_dossier(&projet) else { return };
        let outils = self.outils();
        let (Some(ffmpeg), Some(ffprobe)) = (outils.ffmpeg.clone(), outils.ffprobe.clone()) else {
            return self.echec(&ligne, "ffmpeg ou ffprobe introuvable : installe ffmpeg (WinGet).", Suite::Definitive);
        };
        let Some(source) = Self::source(&dossier_travail, &ligne) else {
            // La source a disparu : il faut retélécharger.
            let _ = self.service.modifier(|m| m.echec(cle, "Fichier téléchargé introuvable.", Suite::Definitive));
            return;
        };
        let taille = std::fs::metadata(&source).map(|m| m.len()).unwrap_or(0);
        if !self.assez_de_place(&projet, taille) {
            return;
        }

        // Ce que contient la source.
        let sonde = processus::executer(
            &ffprobe,
            &["-v", "error", "-show_entries", "stream=codec_type,codec_name,pix_fmt", "-of", "json"]
                .map(String::from)
                .into_iter()
                .chain([source.to_string_lossy().into_owned()])
                .collect::<Vec<_>>(),
        );
        let flux: serde_json::Value = match sonde {
            Ok((0, s, _)) => serde_json::from_str(&s).unwrap_or_default(),
            _ => return self.echec(&ligne, "Le fichier téléchargé est illisible.", Suite::Definitive),
        };
        let trouver = |t: &str| {
            flux["streams"].as_array().and_then(|a| a.iter().find(|s| s["codec_type"] == t)).cloned()
        };
        let Some(image) = trouver("video") else {
            return self.echec(&ligne, "Le fichier téléchargé ne contient pas d'image.", Suite::Definitive);
        };
        let son = trouver("audio").and_then(|s| s["codec_name"].as_str().map(str::to_string));
        let plan = recette::plan_image(image["codec_name"].as_str().unwrap_or(""), image["pix_fmt"].as_str().unwrap_or(""));
        if !plan.copie && outils.sans_nvenc {
            return self.echec(&ligne, "Ce ffmpeg ne sait pas encoder avec la carte graphique (hevc_nvenc).", Suite::Definitive);
        }

        // Préparation.
        let sortie = dossier_travail.join(format!("{}.mp4", travail::prefixe(&ligne)));
        let _ = travail::supprimer_avec_reessais(&sortie);
        let duree = ligne.infos.as_ref().and_then(|i| i.duree);
        let service = Arc::clone(&self.service);
        let Some((code, erreurs)) =
            self.lancer_suivi(cle, &ffmpeg, &recette::args_ffmpeg(&source, &sortie, plan, son.as_deref()), |l| {
                if let Some(p) = recette::progression_ffmpeg(l, duree) {
                    service.progression(cle, p);
                }
            })
        else {
            return self.echec(&ligne, "ffmpeg ne démarre pas.", Suite::Definitive);
        };
        if !self.toujours(cle, Etape::Preparation) {
            let _ = travail::supprimer_avec_reessais(&sortie);
            return;
        }
        if code != 0 {
            let _ = travail::supprimer_avec_reessais(&sortie);
            if recette::nvenc_indisponible(&erreurs) {
                let m = format!("Carte graphique occupée — nouvel essai à {}", heure_dans(ATTENTE_NVENC));
                return self.echec(&ligne, &m, Suite::PlusTard(maintenant() + ATTENTE_NVENC));
            }
            let derniere = erreurs.lines().rev().find(|l| !l.trim().is_empty()).unwrap_or("voir le journal");
            return self.echec(&ligne, &format!("La préparation a échoué : {}", derniere.trim()), Suite::Definitive);
        }
        if self.service.modifier(|m| m.preparation_finie(cle)).is_err() {
            return;
        }

        // Vérification : ffprobe relit le .mp4 final ; un code 0 ne suffit pas.
        let relue = processus::executer(
            &ffprobe,
            &["-v", "error", "-show_entries", "format=duration", "-of", "csv=p=0"]
                .map(String::from)
                .into_iter()
                .chain([sortie.to_string_lossy().into_owned()])
                .collect::<Vec<_>>(),
        )
        .ok()
        .and_then(|(c, s, _)| (c == 0).then(|| s.trim().parse::<f64>().ok()).flatten())
        .unwrap_or(0.0);
        let taille_finale = std::fs::metadata(&sortie).map(|m| m.len()).unwrap_or(0);
        if taille_finale < 1000 || !recette::duree_conforme(duree, relue) {
            let _ = travail::supprimer_avec_reessais(&sortie);
            return self.echec(&ligne, "Fichier final incomplet (durée ou taille incorrecte).", Suite::Definitive);
        }

        // Rangement sans écrasement : le nom prévu est écrit dans la mémoire AVANT le renommage.
        let titre = ligne.infos.as_ref().map(|i| i.titre.clone()).unwrap_or_default();
        let dossier = PathBuf::from(&projet.dossier);
        let base = noms::nom_de_base(&titre, &ligne.video, &dossier, "mp4");
        let mut range = false;
        for nom in noms::candidats(&base, "mp4") {
            if self.service.modifier(|m| m.nom_final_prevu(cle, &nom)).is_err() {
                return;
            }
            match disque::deplacer_sans_ecraser(&sortie, &dossier.join(&nom)) {
                Deplacement::Fait => {
                    range = true;
                    break;
                }
                Deplacement::NomPris => continue,
                Deplacement::Echec(e) => {
                    return self.echec(&ligne, &format!("Rangement impossible ({e})"), Suite::Definitive);
                }
            }
        }
        if !range {
            return self.echec(&ligne, "Rangement impossible : trop de fichiers portent déjà ce nom.", Suite::Definitive);
        }
        let _ = self.service.modifier(|m| m.rangee(cle, maintenant()));
        let b = travail::effacer_ligne(&dossier_travail, &ligne);
        if !b.echecs.is_empty() {
            journal::ecrire("moteur", &format!("source non effacée : {}", b.echecs.join(", ")));
        }
        journal::ecrire("moteur", &format!("vidéo {cle} rangée"));
        (self.sur_evenement)(Evenement::Rangee { titre, projet: projet.nom.clone() });
    }
}

/// Au démarrage, après le verrou : reconnaît les rangements faits juste avant une coupure, puis balaye les dossiers
/// de travail (seulement les fichiers qu'aucune ligne ne référence, et les copies de cookies — G13).
pub fn remettre_d_aplomb(service: &Service) {
    service.modifier(|m| {
        let dossiers: HashMap<String, PathBuf> = m.projets.iter().map(|p| (p.id.clone(), PathBuf::from(&p.dossier))).collect();
        m.apres_redemarrage(maintenant(), |l| {
            let Some(d) = dossiers.get(&l.projet) else { return false };
            let Some(nom) = &l.nom_final else { return false };
            d.join(nom).is_file() && !travail::dossier_travail(d).join(format!("{}.mp4", travail::prefixe(l))).exists()
        });
    });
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
