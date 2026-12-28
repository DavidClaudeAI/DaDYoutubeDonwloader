//! Les fenêtres (lot 5) : fenêtre principale, Nouveau projet, Sources, Réglages, icône près de l'horloge et
//! notifications. Tout ce qui touche à Slint vit sur le fil principal ; les autres fils passent par
//! `slint::invoke_from_event_loop`.

use std::cell::{Cell, RefCell};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use slint::{ComponentHandle, Image, Model, ModelRc, SharedString, Timer, TimerMode, VecModel};
use ytd_coeur::{Etape, Ligne, Memoire, VideoId};

use crate::moteur::{Evenement, Moteur};
use crate::service::{Service, maintenant};
use crate::zone::{Demande, Zone};
use crate::{bureau, config, journal, secours};

/// Les fenêtres décrites dans `ui/fenetres.slint`, compilées par `build.rs` (le code généré n'est pas le nôtre : ses
/// avertissements de style sont tus ici seulement).
#[allow(unused_qualifications, missing_debug_implementations, clippy::all)]
mod ui {
    slint::include_modules!();
}
use ui::{FenetreNouveauProjet, FenetrePrincipale, FenetreReglages, FenetreSources, LigneUi, ProjetUi};

struct Appli {
    service: Arc<Service>,
    moteur: Arc<Moteur>,
    principale: FenetrePrincipale,
    nouveau: FenetreNouveauProjet,
    sources: FenetreSources,
    reglages: FenetreReglages,
    zone: RefCell<Option<Zone>>,
    choisi: RefCell<Option<String>>,
    onglet: Cell<i32>,
    lignes: Rc<VecModel<LigneUi>>,
    vignettes: RefCell<HashMap<String, Image>>,
    demandees: RefCell<HashSet<String>>,
    video_nouveau: RefCell<Option<VideoId>>,
    dossier_touche: Cell<bool>,
    message: RefCell<Option<(String, Instant)>>,
    dossier_sources: RefCell<String>,
    minuteur: Timer,
}

thread_local! {
    static APPLI: RefCell<Option<Rc<Appli>>> = const { RefCell::new(None) };
}

fn avec<R>(f: impl FnOnce(&Rc<Appli>) -> R) -> Option<R> {
    APPLI.with(|a| a.borrow().as_ref().map(f))
}

// ─── Mise en forme ───

fn duree(s: Option<f64>) -> String {
    let Some(s) = s.filter(|s| *s > 0.0) else { return "—".into() };
    let s = s.round() as u64;
    let (h, m, sec) = (s / 3600, (s / 60) % 60, s % 60);
    if h > 0 { format!("{h}:{m:02}:{sec:02}") } else { format!("{m}:{sec:02}") }
}

fn taille(o: Option<u64>) -> String {
    match o {
        Some(o) if o >= 1_000_000_000 => format!("{:.1} Go", o as f64 / 1e9).replace('.', ","),
        Some(o) if o >= 1_000_000 => format!("{} Mo", o / 1_000_000),
        Some(o) if o > 0 => format!("{} Ko", o.div_ceil(1000)),
        _ => "—".into(),
    }
}

/// « le jj/mm à hh:mm » en heure locale.
fn date(t: u64) -> String {
    format!("le {}", crate::systeme::date_locale(t))
}

fn rang(n: usize) -> String {
    if n == 1 { "1ʳᵉ".into() } else { format!("{n}ᵉ") }
}

/// Une ligne de la file, telle que la fenêtre l'affiche.
fn ligne_ui(m: &Memoire, l: &Ligne, vignette: Image) -> LigneUi {
    let infos = l.infos.as_ref();
    let p = (l.progression * 100.0).round() as i32;
    let (etat, detail, genre) = match l.etape {
        Etape::EnAttente => ("En attente".to_string(), m.position(l.cle).map(|n| format!("{} dans la file", rang(n))).unwrap_or_default(), "attente"),
        Etape::Informations => ("Informations…".into(), String::new(), "telechargement"),
        Etape::Telechargement => (format!("{p} % · Téléchargement"), if l.essai > 1 { format!("essai {}", l.essai) } else { String::new() }, "telechargement"),
        Etape::Telechargee => ("En attente de conversion".into(), l.erreur.clone().unwrap_or_default(), "attente"),
        Etape::Preparation => (format!("{p} % · Conversion pour Resolve"), String::new(), "conversion"),
        Etape::Verification => ("Vérification".into(), String::new(), "conversion"),
        Etape::Rangee => (
            "Rangé".into(),
            format!(
                "Rangé · {}{}",
                l.rangee_le.map(date).unwrap_or_default(),
                if l.essai == 2 { " · qualité réduite (repli)" } else { "" }
            ),
            "rangee",
        ),
        Etape::EnPause => ("En pause".into(), String::new(), "pause"),
        Etape::Erreur => ("Erreur".into(), l.erreur.clone().unwrap_or_default(), "erreur"),
        Etape::Annulee => ("Annulée".into(), String::new(), "attente"),
        Etape::ProjetInjoignable => ("En attente du disque".into(), l.erreur.clone().unwrap_or_default(), "pause"),
    };
    let e = l.etape;
    LigneUi {
        cle: l.cle as i32,
        vignette,
        titre: infos.map(|i| i.titre.clone()).filter(|t| !t.is_empty()).unwrap_or_else(|| l.video.url()).into(),
        chaine: infos.map(|i| i.chaine.clone()).unwrap_or_default().into(),
        duree: duree(infos.and_then(|i| i.duree)).into(),
        taille: taille(infos.and_then(|i| i.taille)).into(),
        etat: etat.into(),
        detail: detail.into(),
        progression: l.progression,
        genre: genre.into(),
        peut_pause: matches!(e, Etape::EnAttente | Etape::Informations | Etape::Telechargement | Etape::Telechargee | Etape::Preparation | Etape::ProjetInjoignable),
        peut_reprendre: e == Etape::EnPause,
        peut_annuler: !matches!(e, Etape::Rangee | Etape::Annulee),
        peut_reessayer: e == Etape::Erreur,
        peut_retirer: true,
        peut_tete: matches!(e, Etape::EnAttente | Etape::Telechargee | Etape::EnPause),
    }
}

// ─── Lancement ───

/// Crée les fenêtres et l'icône, puis fait tourner la boucle jusqu'à « Quitter ».
pub fn lancer(service: Arc<Service>, moteur: Arc<Moteur>, au_demarrage: bool) -> Result<(), slint::PlatformError> {
    slint::BackendSelector::new().backend_name("winit".into()).renderer_name("software".into()).select()?;
    let a = Rc::new(Appli {
        service,
        moteur,
        principale: FenetrePrincipale::new()?,
        nouveau: FenetreNouveauProjet::new()?,
        sources: FenetreSources::new()?,
        reglages: FenetreReglages::new()?,
        zone: RefCell::new(None),
        choisi: RefCell::new(None),
        onglet: Cell::new(0),
        lignes: Rc::new(VecModel::default()),
        vignettes: RefCell::new(HashMap::new()),
        demandees: RefCell::new(HashSet::new()),
        video_nouveau: RefCell::new(None),
        dossier_touche: Cell::new(false),
        message: RefCell::new(None),
        dossier_sources: RefCell::new(String::new()),
        minuteur: Timer::default(),
    });
    a.principale.set_lignes(ModelRc::from(a.lignes.clone()));
    APPLI.with(|x| *x.borrow_mut() = Some(Rc::clone(&a)));
    brancher(&a);
    match Zone::creer(|d| {
        let _ = slint::invoke_from_event_loop(move || demande_icone(d));
    }) {
        Ok(z) => *a.zone.borrow_mut() = Some(z),
        Err(e) => journal::ecrire("logiciel", &e),
    }
    a.minuteur.start(TimerMode::Repeated, Duration::from_millis(500), || {
        avec(rafraichir);
    });
    rafraichir(&a);
    if !au_demarrage {
        montrer_principale();
    }
    slint::run_event_loop_until_quit()
}

/// Montre la fenêtre principale (icône, extension « Ouvrir », seconde ouverture).
pub fn montrer_principale() {
    avec(|a| {
        let _ = a.principale.show();
        rafraichir(a);
    });
}

/// « Choisir un autre dossier… » depuis l'extension : la fenêtre Nouveau projet, pré-remplie, au premier plan.
pub fn ouvrir_nouveau_projet(nom: String, video: Option<VideoId>) {
    avec(|a| preparer_nouveau(a, &nom, video));
}

fn preparer_nouveau(a: &Rc<Appli>, nom: &str, video: Option<VideoId>) {
    a.nouveau.set_nom(nom.into());
    a.dossier_touche.set(false);
    let propose = a.service.lire(|m| m.dossier_propose(nom)).unwrap_or_default();
    a.nouveau.set_dossier(propose.into());
    a.nouveau.set_erreur("".into());
    a.nouveau.set_rendre_actif(true);
    a.nouveau.set_video(if video.is_some() { "La vidéo ouverte dans Brave sera ajoutée au projet.".into() } else { "".into() });
    *a.video_nouveau.borrow_mut() = video;
    let _ = a.nouveau.show();
}

fn dire(a: &Rc<Appli>, texte: &str) {
    *a.message.borrow_mut() = Some((texte.to_string(), Instant::now()));
    a.principale.set_message(texte.into());
}

fn choisir_dossier(titre: &str, depart: Option<&str>) -> Option<PathBuf> {
    let mut d = rfd::FileDialog::new().set_title(titre);
    if let Some(p) = depart.filter(|p| Path::new(p).is_dir()) {
        d = d.set_directory(p);
    }
    d.pick_folder()
}

fn brancher(a: &Rc<Appli>) {
    let p = &a.principale;
    p.on_choisir_projet(|id| {
        avec(|a| {
            *a.choisi.borrow_mut() = Some(id.to_string());
            // Choisir un projet ouvert le rend actif (le même partout).
            let _ = a.service.modifier(|m| m.choisir_actif(&id));
            rafraichir(a);
        });
    });
    p.on_nouveau_projet(|| {
        avec(|a| preparer_nouveau(a, "", None));
    });
    p.on_deplier_termines(|| {
        avec(|a| {
            a.principale.set_termines_deplies(!a.principale.get_termines_deplies());
        });
    });
    p.on_choisir_onglet(|i| {
        avec(|a| {
            a.onglet.set(i);
            a.principale.set_onglet(i);
            rafraichir(a);
        });
    });
    p.on_copier_sources(|| {
        avec(|a| {
            let Some(id) = a.choisi.borrow().clone() else { return };
            let (nom, texte, dossier) = a.service.lire(|m| {
                let p = m.projet(&id);
                (p.map(|p| p.nom.clone()).unwrap_or_default(), m.sources(&id), p.map(|p| p.dossier.clone()).unwrap_or_default())
            });
            let confirmation = match bureau::copier(&texte) {
                Ok(()) if !texte.is_empty() => "Copié dans le presse-papiers ✓",
                Ok(()) => "",
                Err(e) => {
                    journal::ecrire("logiciel", &format!("presse-papiers : {e}"));
                    "Copie impossible : réessaie."
                }
            };
            a.sources.set_projet(nom.into());
            a.sources.set_texte(texte.into());
            a.sources.set_confirmation(confirmation.into());
            *a.dossier_sources.borrow_mut() = dossier;
            let _ = a.sources.show();
        });
    });
    p.on_ouvrir_dossier(|| {
        avec(|a| {
            if let Some(d) = projet_choisi_dossier(a) {
                bureau::ouvrir_dans_explorateur(Path::new(&d));
            }
        });
    });
    p.on_changer_dossier(|| {
        avec(|a| {
            let Some(id) = a.choisi.borrow().clone() else { return };
            let actuel = projet_choisi_dossier(a);
            if let Some(d) = choisir_dossier("Nouvel emplacement du dossier du projet", actuel.as_deref()) {
                let r = a.service.modifier(|m| m.relocaliser_projet(&id, &d.to_string_lossy()));
                match r {
                    Ok(()) => {
                        a.moteur.reveiller();
                        dire(a, "Dossier du projet changé.");
                    }
                    Err(e) => dire(a, &e.to_string()),
                }
            }
        });
    });
    p.on_terminer_ou_rouvrir(|| {
        avec(|a| {
            let Some(id) = a.choisi.borrow().clone() else { return };
            let termine = a.service.lire(|m| m.projet(&id).is_some_and(|p| p.termine));
            let r = a.service.modifier(|m| if termine { m.rouvrir_projet(&id) } else { m.terminer_projet(&id) });
            if let Err(e) = r {
                dire(a, &e.to_string());
            }
            rafraichir(a);
        });
    });
    p.on_action(|cle, nom| {
        avec(|a| {
            let cle = cle as u64;
            let m = &a.moteur;
            let r = match nom.as_str() {
                "pause" => m.pause(cle),
                "reprendre" => m.reprendre(cle),
                "annuler" => m.annuler(cle),
                "retirer" => m.retirer(cle),
                "reessayer" => m.reessayer(cle),
                "tete" => a.service.modifier(|mem| mem.mettre_en_tete(cle)).map_err(|e| e.to_string()),
                _ => Ok(()),
            };
            if let Err(e) = r {
                dire(a, &e);
            }
            rafraichir(a);
        });
    });
    p.on_reglages(|| {
        avec(|a| {
            remplir_reglages(a);
            let _ = a.reglages.show();
        });
    });

    // Nouveau projet
    let n = &a.nouveau;
    n.on_nom_change(|nom| {
        avec(|a| {
            if !a.dossier_touche.get() {
                let propose = a.service.lire(|m| m.dossier_propose(&nom)).unwrap_or_default();
                a.nouveau.set_dossier(propose.into());
            }
        });
    });
    n.on_choisir_dossier(|| {
        avec(|a| {
            let depart = a.service.lire(|m| m.reglages.dossier_montages.clone());
            if let Some(d) = choisir_dossier("Où ranger les vidéos du projet", depart.as_deref()) {
                a.dossier_touche.set(true);
                a.nouveau.set_dossier(d.to_string_lossy().into_owned().into());
            }
        });
    });
    n.on_annuler(|| {
        avec(|a| {
            let _ = a.nouveau.hide();
        });
    });
    n.on_creer(|| {
        avec(|a| {
            let nom = a.nouveau.get_nom().to_string();
            let dossier = a.nouveau.get_dossier().to_string();
            let actif_avant = a.service.lire(|m| m.actif.clone());
            let rendre_actif = a.nouveau.get_rendre_actif();
            let video = a.video_nouveau.borrow().clone();
            let r = a.service.modifier(|m| {
                let id = m.creer_projet(&nom, Some(&dossier), maintenant(), |d| std::fs::create_dir_all(d).map_err(|e| e.to_string()))?;
                if !rendre_actif {
                    m.actif = actif_avant.clone();
                }
                if let Some(v) = video {
                    let _ = m.ajouter(v, &id, false, maintenant());
                }
                Ok::<String, ytd_coeur::Refus>(id)
            });
            match r {
                Ok(id) => {
                    *a.choisi.borrow_mut() = Some(id);
                    let _ = a.nouveau.hide();
                    a.moteur.reveiller();
                    rafraichir(a);
                }
                Err(e) => a.nouveau.set_erreur(e.to_string().into()),
            }
        });
    });

    // Sources
    a.sources.on_copier(|| {
        avec(|a| {
            let t = a.sources.get_texte().to_string();
            a.sources.set_confirmation(if bureau::copier(&t).is_ok() { "Copié ✓".into() } else { "Copie impossible.".into() });
        });
    });
    a.sources.on_ouvrir_fichier(|| {
        avec(|a| {
            let d = a.dossier_sources.borrow().clone();
            bureau::ouvrir_fichier(&Path::new(&d).join(ytd_coeur::sources::NOM_FICHIER));
        });
    });

    // Réglages
    let r = &a.reglages;
    r.on_change(|| {
        avec(|a| {
            let (dem, notif, simul) = (a.reglages.get_demarrage_windows(), a.reglages.get_notifications(), a.reglages.get_simultanes());
            let avant = a.service.lire(|m| m.reglages.demarrage_windows);
            a.service.modifier(|m| {
                m.reglages.demarrage_windows = dem;
                m.reglages.notifications = notif;
                m.reglages.simultanes = simul.clamp(1, 4) as u8;
            });
            if avant != dem
                && let Err(e) = bureau::demarrage_windows(dem)
            {
                journal::ecrire("logiciel", &e);
            }
            a.moteur.reveiller();
        });
    });
    r.on_verifier_outil(|| {
        avec(|a| {
            if a.moteur.nombre_actives() > 0 {
                a.reglages.set_etat_outil("attends la fin des téléchargements pour vérifier".into());
                return;
            }
            a.reglages.set_etat_outil("vérification…".into());
            let o = a.moteur.outils();
            std::thread::spawn(move || {
                let r = o.mettre_a_jour_ytdlp();
                let _ = slint::invoke_from_event_loop(move || {
                    avec(|a| {
                        a.reglages.set_etat_outil(match &r {
                            Ok(_) => "à jour".into(),
                            Err(e) => e.clone().into(),
                        });
                        remplir_reglages(a);
                    });
                });
            });
        });
    });
    r.on_effacer_secours(|| {
        avec(|a| {
            // Le moteur cesse d'abord de s'en servir (mémoire), puis le fichier part ; un échec est dit, jamais tu.
            a.service.modifier(|m| m.secours_connecte_le = None);
            match secours::effacer() {
                Ok(()) => remplir_reglages(a),
                Err(e) => {
                    journal::ecrire("logiciel", &format!("compte de secours non effacé ({e})"));
                    remplir_reglages(a);
                    a.reglages.set_secours(format!("Effacement impossible ({e}) : ferme YouTube Downloader et supprime %LOCALAPPDATA%\\YTD\\secours.bin. Il n'est plus utilisé en attendant.").into());
                }
            }
        });
    });
    r.on_changer_montages(|| {
        avec(|a| {
            let depart = a.service.lire(|m| m.reglages.dossier_montages.clone());
            if let Some(d) = choisir_dossier("Dossier des montages", depart.as_deref()) {
                a.service.modifier(|m| m.reglages.dossier_montages = Some(d.to_string_lossy().into_owned()));
                remplir_reglages(a);
            }
        });
    });
}

fn projet_choisi_dossier(a: &Rc<Appli>) -> Option<String> {
    let id = a.choisi.borrow().clone()?;
    a.service.lire(|m| m.projet(&id).map(|p| p.dossier.clone()))
}

fn remplir_reglages(a: &Rc<Appli>) {
    let (r, secours_le) = a.service.lire(|m| (m.reglages.clone(), m.secours_connecte_le));
    let o = a.moteur.outils();
    a.reglages.set_demarrage_windows(r.demarrage_windows);
    a.reglages.set_notifications(r.notifications);
    a.reglages.set_simultanes(i32::from(r.simultanes));
    a.reglages.set_version_outil(format!("yt-dlp {}", version_ytdlp_cache(&o)).into());
    if a.reglages.get_etat_outil().is_empty() {
        a.reglages.set_etat_outil("vérifié chaque jour, mis à jour tout seul".into());
    }
    let connecte = secours::connecte() && secours_le.is_some();
    a.reglages.set_secours_connecte(connecte);
    a.reglages.set_secours(
        match secours_le {
            Some(t) if connecte => format!(
                "Connecté {}. Utilisé seulement si YouTube bloque. Ton compte principal n'est jamais lu. Pour le reconnecter : popup de l'extension › Réglages.",
                date(t)
            ),
            _ => "Non connecté. Pour le connecter : popup de l'extension sur une page YouTube › Réglages › Connecter.".into(),
        }
        .into(),
    );
    a.reglages.set_montages(
        r.dossier_montages
            .map(|d| format!("{d} — un nouveau projet y range ses vidéos dans « <nom>\\Sources »."))
            .unwrap_or_else(|| "Non réglé : choisis le dossier où tu ranges tes montages.".into())
            .into(),
    );
    a.reglages.set_outils_chemins(
        format!(
            "ffmpeg : {}\nnode : {}",
            o.ffmpeg.as_ref().map_or("introuvable".into(), |p| p.display().to_string()),
            o.node.as_ref().map_or("introuvable".into(), |p| p.display().to_string())
        )
        .into(),
    );
}

/// La version de yt-dlp, lue une fois par minute au plus (c'est un programme à lancer).
fn version_ytdlp_cache(o: &crate::outils::Outils) -> String {
    thread_local! { static V: RefCell<Option<(String, Instant)>> = const { RefCell::new(None) }; }
    V.with(|v| {
        if let Some((s, t)) = v.borrow().as_ref()
            && t.elapsed() < Duration::from_secs(60)
        {
            return s.clone();
        }
        let s = o.version_ytdlp().unwrap_or_else(|| "absent".into());
        *v.borrow_mut() = Some((s.clone(), Instant::now()));
        s
    })
}

fn demande_icone(d: Demande) {
    avec(|a| match d {
        Demande::Ouvrir => montrer_principale(),
        Demande::BasculerPause => {
            if a.service.lire(|m| m.tout_en_pause) {
                a.moteur.tout_reprendre();
            } else {
                a.moteur.tout_mettre_en_pause();
            }
            rafraichir(a);
        }
        Demande::Quitter => quitter(a),
    });
}

fn quitter(a: &Rc<Appli>) {
    let n = a.moteur.nombre_actives();
    if n > 0 {
        let question = format!(
            "{n} vidéo{} en cours — elle{} reprendr{} au prochain lancement.\n\nQuitter YouTube Downloader ?",
            if n > 1 { "s" } else { "" },
            if n > 1 { "s" } else { "" },
            if n > 1 { "ont" } else { "a" }
        );
        if !bureau::demander("YouTube Downloader", &question) {
            return;
        }
    }
    a.moteur.arreter_tout();
    journal::ecrire("logiciel", "arrêt demandé par David");
    let _ = slint::quit_event_loop();
}

/// Demande la vignette d'une vidéo (téléchargée une fois dans `%LOCALAPPDATA%\YTD\vignettes`).
fn vignette(a: &Rc<Appli>, id: &VideoId) -> Image {
    if let Some(i) = a.vignettes.borrow().get(id.texte()) {
        return i.clone();
    }
    if a.demandees.borrow_mut().insert(id.texte().to_string()) {
        let id = id.clone();
        std::thread::spawn(move || {
            let dossier = config::dossier_donnees().join("vignettes");
            let fichier = dossier.join(format!("{id}.jpg"));
            if !fichier.is_file() {
                let _ = std::fs::create_dir_all(&dossier);
                let url = format!("https://i.ytimg.com/vi/{id}/mqdefault.jpg");
                let octets = ureq::get(&url).call().ok().and_then(|mut r| r.body_mut().read_to_vec().ok());
                match octets {
                    Some(o) if !o.is_empty() => {
                        let _ = std::fs::write(&fichier, o);
                    }
                    _ => return,
                }
            }
            let _ = slint::invoke_from_event_loop(move || {
                avec(|a| {
                    if let Ok(i) = Image::load_from_path(&fichier) {
                        a.vignettes.borrow_mut().insert(id.texte().to_string(), i);
                    }
                });
            });
        });
    }
    Image::default()
}

/// Remet la fenêtre et l'icône à jour depuis la mémoire.
fn rafraichir(a: &Rc<Appli>) {
    let m = a.service.lire(Memoire::clone);
    // Le projet affiché : celui choisi, sinon l'actif, sinon le premier.
    let mut choisi = a.choisi.borrow().clone().filter(|id| m.projet(id).is_some());
    if choisi.is_none() {
        choisi = m.actif.clone().or_else(|| m.projets.iter().find(|p| !p.termine).map(|p| p.id.clone()));
        *a.choisi.borrow_mut() = choisi.clone();
    }
    let p = &a.principale;
    let resume_projet = |id: &str| {
        let n = m.lignes.iter().filter(|l| l.projet == id && l.etape != Etape::Annulee).count();
        let en_cours = m.lignes.iter().filter(|l| l.projet == id && l.etape.dans_la_file()).count();
        if en_cours > 0 { format!("{n} vidéo{} · {en_cours} en cours", if n > 1 { "s" } else { "" }) } else { format!("{n} vidéo{}", if n > 1 { "s" } else { "" }) }
    };
    let projet_ui = |pr: &ytd_coeur::Projet| ProjetUi {
        id: pr.id.clone().into(),
        nom: pr.nom.clone().into(),
        detail: resume_projet(&pr.id).into(),
        actif: m.actif.as_deref() == Some(pr.id.as_str()),
        choisi: choisi.as_deref() == Some(pr.id.as_str()),
    };
    p.set_projets(ModelRc::new(VecModel::from(m.projets.iter().filter(|p| !p.termine).map(projet_ui).collect::<Vec<_>>())));
    p.set_termines(ModelRc::new(VecModel::from(m.projets.iter().filter(|p| p.termine).map(projet_ui).collect::<Vec<_>>())));
    p.set_a_un_projet(choisi.is_some());

    if let Some(id) = &choisi {
        let pr = m.projet(id).cloned();
        let lignes: Vec<&Ligne> = m.lignes.iter().filter(|l| &l.projet == id && l.etape != Etape::Annulee).collect();
        let en_cours = lignes.iter().filter(|l| l.etape.dans_la_file()).count();
        let ranges = lignes.iter().filter(|l| l.etape == Etape::Rangee).count();
        let erreurs = lignes.iter().filter(|l| l.etape == Etape::Erreur).count();
        let poids: u64 = lignes.iter().filter(|l| l.etape == Etape::Rangee).filter_map(|l| l.infos.as_ref()?.taille).sum();
        p.set_projet_nom(pr.as_ref().map(|p| p.nom.clone()).unwrap_or_default().into());
        p.set_projet_dossier(pr.as_ref().map(|p| p.dossier.clone()).unwrap_or_default().into());
        p.set_projet_termine(pr.as_ref().is_some_and(|p| p.termine));
        p.set_projet_resume(
            format!(
                "· {} vidéo{} · {en_cours} en cours{}{}",
                lignes.len(),
                if lignes.len() > 1 { "s" } else { "" },
                if erreurs > 0 { format!(" · {erreurs} erreur{}", if erreurs > 1 { "s" } else { "" }) } else { String::new() },
                if poids > 0 { format!(" · {}", taille(Some(poids))) } else { String::new() }
            )
            .into(),
        );
        p.set_onglet_tout(format!("Tout {}", lignes.len()).into());
        p.set_onglet_en_cours(format!("En cours {en_cours}").into());
        p.set_onglet_ranges(format!("Rangés {ranges}").into());
        p.set_onglet_erreurs(format!("Erreurs {erreurs}").into());
        let onglet = a.onglet.get();
        let visibles: Vec<LigneUi> = lignes
            .iter()
            .filter(|l| match onglet {
                1 => l.etape.dans_la_file(),
                2 => l.etape == Etape::Rangee,
                3 => l.etape == Etape::Erreur,
                _ => true,
            })
            .map(|l| ligne_ui(&m, l, vignette(a, &l.video)))
            .collect();
        // Mise à jour sur place quand le nombre de lignes ne change pas (la liste ne saute pas en haut).
        if visibles.len() == a.lignes.row_count() {
            for (i, l) in visibles.into_iter().enumerate() {
                a.lignes.set_row_data(i, l);
            }
        } else {
            a.lignes.set_vec(visibles);
        }
    } else if a.lignes.row_count() > 0 {
        a.lignes.set_vec(Vec::new());
    }

    // Barre d'état et icône.
    let telechargements = m.lignes.iter().filter(|l| l.etape.occupe_telechargement()).count();
    let conversion = m.lignes.iter().any(|l| l.etape.occupe_preparation());
    let etat = if m.tout_en_pause {
        "Tout est en pause".to_string()
    } else if telechargements == 0 && !conversion {
        "Rien en cours".to_string()
    } else {
        format!(
            "{telechargements} téléchargement{}{}",
            if telechargements > 1 { "s" } else { "" },
            if conversion { " · 1 conversion (carte graphique)" } else { "" }
        )
    };
    p.set_barre_gauche(etat.clone().into());
    p.set_barre_secours(
        match m.secours_connecte_le {
            Some(t) if secours::connecte() => format!("Compte de secours : connecté {}", date(t)),
            _ => "Compte de secours : non connecté".into(),
        }
        .into(),
    );
    p.set_barre_outil(format!("yt-dlp {}", version_ytdlp_cache(&a.moteur.outils())).into());
    // Un message s'efface au bout de 6 s.
    let expire = a.message.borrow().as_ref().is_some_and(|(_, t)| t.elapsed() > Duration::from_secs(6));
    if expire {
        *a.message.borrow_mut() = None;
        p.set_message(SharedString::new());
    }
    let actif = m.actif.as_ref().and_then(|id| m.projet(id)).map(|p| p.nom.clone()).unwrap_or_else(|| "—".into());
    if let Some(z) = a.zone.borrow().as_ref() {
        z.mettre_a_jour(&etat, &actif, m.tout_en_pause);
    }
}

// ─── Notifications (regroupées : plusieurs vidéos rangées ensemble → une seule) ───

/// Reçoit les événements du moteur, depuis n'importe quel fil.
pub fn recevoir_evenement(service: &Service, e: Evenement) {
    static ATTENTE: Mutex<Vec<(String, String)>> = Mutex::new(Vec::new());
    match e {
        Evenement::Rangee { titre, projet } => {
            if !service.lire(|m| m.reglages.notifications) {
                return;
            }
            let premier = {
                let mut v = ATTENTE.lock().unwrap_or_else(|p| p.into_inner());
                v.push((titre, projet));
                v.len() == 1
            };
            if premier {
                // Les autres vidéos rangées dans les 5 s rejoignent la même notification.
                std::thread::spawn(|| {
                    std::thread::sleep(Duration::from_secs(5));
                    let lot: Vec<(String, String)> = std::mem::take(&mut *ATTENTE.lock().unwrap_or_else(|p| p.into_inner()));
                    match lot.as_slice() {
                        [] => {}
                        [(titre, projet)] => bureau::notifier(&format!("✓ Rangée dans {projet}"), titre),
                        plusieurs => bureau::notifier(
                            &format!("✓ {} vidéos rangées", plusieurs.len()),
                            &plusieurs.iter().map(|(t, _)| t.as_str()).collect::<Vec<_>>().join(" · "),
                        ),
                    }
                });
            }
        }
        Evenement::Erreur { titre, message } => {
            if service.lire(|m| m.reglages.notifications) {
                bureau::notifier(&format!("⚠ {titre}"), &message);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mise_en_forme() {
        assert_eq!(duree(Some(768.0)), "12:48");
        assert_eq!(duree(Some(3753.0)), "1:02:33");
        assert_eq!(duree(None), "—");
        assert_eq!(taille(Some(1_800_000_000)), "1,8 Go");
        assert_eq!(taille(Some(412_000_000)), "412 Mo");
        assert_eq!(rang(1), "1ʳᵉ");
        assert_eq!(rang(4), "4ᵉ");
    }
}
