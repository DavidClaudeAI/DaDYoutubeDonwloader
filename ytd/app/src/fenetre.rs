//! Les fenêtres (lot 5) : fenêtre principale, Nouveau projet, Sources, Réglages, icône près de l'horloge et
//! notifications. Tout ce qui touche à Slint vit sur le fil principal ; les autres fils passent par
//! `slint::invoke_from_event_loop`.

use std::cell::{Cell, RefCell};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

use slint::{ComponentHandle, Image, Model, ModelRc, SharedString, Timer, TimerMode, VecModel};
use ytd_coeur::file::Ajout;
use ytd_coeur::{Etape, Ligne, Memoire, VideoId};

use crate::moteur::{Evenement, Moteur};
use crate::service::{Service, maintenant};
use crate::toasts::{self, Annonce, Cible, PILE_MAX, Rendu, Teinte, rang};
use crate::zone::{Demande, Zone};
use crate::{bureau, config, journal, secours};

/// Les fenêtres décrites dans `ui/fenetres.slint`, compilées par `build.rs` (le code généré n'est pas le nôtre : ses
/// avertissements de style sont tus ici seulement).
#[allow(unused_qualifications, missing_debug_implementations, clippy::all)]
mod ui {
    slint::include_modules!();
}
use ui::{FenetreNouveauProjet, FenetrePrincipale, FenetreQuestion, FenetreReglages, FenetreSources, FenetreToast, LigneUi, ProjetUi};

struct Appli {
    service: Arc<Service>,
    moteur: Arc<Moteur>,
    principale: FenetrePrincipale,
    nouveau: FenetreNouveauProjet,
    sources: FenetreSources,
    reglages: FenetreReglages,
    question: FenetreQuestion,
    apres_oui: RefCell<Option<Reponse>>,
    zone: RefCell<Option<Zone>>,
    choisi: RefCell<Option<String>>,
    onglet: Cell<i32>,
    lignes: Rc<VecModel<LigneUi>>,
    projets: Rc<VecModel<ProjetUi>>,
    termines: Rc<VecModel<ProjetUi>>,
    vignettes_echec: RefCell<HashMap<String, Instant>>,
    file_vignettes: std::sync::mpsc::Sender<VideoId>,
    vignettes: RefCell<HashMap<String, Image>>,
    demandees: RefCell<HashSet<String>>,
    dossier_touche: Cell<bool>,
    message: RefCell<Option<(String, Instant)>>,
    dossier_sources: RefCell<String>,
    minuteur: Timer,
    toasts: RefCell<Vec<ToastActif>>,
    minuteur_toasts: Timer,
    prochain_toast: Cell<u64>,
    /// Fenêtre de reconnexion : nombre de vidéos en attente de connexion quand David a dit « Plus tard » (elle revient
    /// seulement si une autre vidéo se met à attendre, ou par « Reconnecter › » sur une ligne).
    connexion_ecartee: Cell<usize>,
    /// Quand Brave a été ouvert pour la connexion (au-delà de 3 min sans résultat : une piste est affichée).
    connexion_lancee_a: Cell<Option<Instant>>,
    connexion_etat: RefCell<String>,
}

/// Ce qui s'exécute quand David répond « oui » à une question.
type Reponse = Box<dyn FnOnce(&Rc<Appli>)>;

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


/// Une ligne de la file, telle que la fenêtre l'affiche.
fn ligne_ui(m: &Memoire, l: &Ligne, vignette: Image) -> LigneUi {
    let infos = l.infos.as_ref();
    let p = (l.progression * 100.0).round() as i32;
    let (etat, detail, genre) = match l.etape {
        Etape::EnAttente => match l.prochain_essai_a {
            // Plafond du compte de secours atteint : elle repartira seule à l'heure dite.
            Some(t) => ("En attente".to_string(), format!("Attend un essai libre · vers {}", crate::systeme::heure_locale(t)), "pause"),
            None => ("En attente".to_string(), m.position(l.cle).map(|n| format!("{} dans la file", rang(n))).unwrap_or_default(), "attente"),
        },
        Etape::Informations => ("Informations…".into(), String::new(), "telechargement"),
        Etape::Telechargement => (format!("{p} % · Téléchargement"), if l.essai > 1 { format!("essai {}", l.essai) } else { String::new() }, "telechargement"),
        Etape::Telechargee => ("En attente de conversion".into(), l.erreur.clone().unwrap_or_default(), "attente"),
        Etape::Preparation => (format!("{p} % · Conversion pour Resolve"), String::new(), "conversion"),
        Etape::Verification => ("Vérification".into(), String::new(), "conversion"),
        Etape::Rangee => (
            "Rangée".into(),
            format!(
                "Rangée {}{}",
                l.rangee_le.map(date).unwrap_or_default(),
                if l.essai == 2 { " · qualité réduite (repli)" } else { "" }
            ),
            "rangee",
        ),
        Etape::EnPause => ("En pause".into(), String::new(), "pause"),
        Etape::Erreur => ("Erreur".into(), l.erreur.clone().unwrap_or_default(), "erreur"),
        Etape::Annulee => ("Annulée".into(), String::new(), "attente"),
        Etape::ProjetInjoignable => ("En attente du disque".into(), l.erreur.clone().unwrap_or_default(), "pause"),
        Etape::AttendConnexion => ("Connexion demandée".into(), String::new(), "erreur"),
    };
    let e = l.etape;
    LigneUi {
        cle: l.cle as i32,
        vignette,
        titre: infos.map(|i| i.titre.clone()).filter(|t| !t.is_empty()).unwrap_or_else(|| l.video.url()).into(),
        chaine: infos.map(|i| i.chaine.clone()).unwrap_or_default().into(),
        // Un passage : sa durée, et la taille proratisée tant que le fichier n'est pas rangé (règle 10).
        duree: duree(infos.and_then(|i| match (l.passage, i.duree) {
            (Some(p), Some(d)) => p.bornes(d).ok().map(|b| b.duree()),
            _ => i.duree,
        }))
        .into(),
        taille: taille(infos.and_then(|i| match (l.passage, i.duree, i.taille) {
            (Some(p), Some(d), Some(t)) if d > 0.0 => p.bornes(d).ok().map(|b| (t as f64 * b.duree() / d) as u64),
            _ => i.taille,
        }))
        .into(),
        passage: l.passage.map(|p| p.texte()).unwrap_or_default().into(),
        etat: etat.into(),
        detail: detail.into(),
        progression: l.progression,
        genre: genre.into(),
        peut_pause: matches!(
            e,
            Etape::EnAttente | Etape::Informations | Etape::Telechargement | Etape::Telechargee | Etape::Preparation | Etape::ProjetInjoignable | Etape::AttendConnexion
        ),
        peut_reconnecter: e == Etape::AttendConnexion,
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
    slint::BackendSelector::new()
        .backend_name("winit".into())
        .renderer_name("software".into())
        .with_winit_window_attributes_hook(attributs_fenetre)
        .select()?;
    let a = Rc::new(Appli {
        service,
        moteur,
        principale: FenetrePrincipale::new()?,
        nouveau: FenetreNouveauProjet::new()?,
        sources: FenetreSources::new()?,
        reglages: FenetreReglages::new()?,
        question: FenetreQuestion::new()?,
        apres_oui: RefCell::new(None),
        zone: RefCell::new(None),
        choisi: RefCell::new(None),
        onglet: Cell::new(0),
        lignes: Rc::new(VecModel::default()),
        projets: Rc::new(VecModel::default()),
        termines: Rc::new(VecModel::default()),
        vignettes_echec: RefCell::new(HashMap::new()),
        file_vignettes: lancer_vignettes(),
        vignettes: RefCell::new(HashMap::new()),
        demandees: RefCell::new(HashSet::new()),
        dossier_touche: Cell::new(false),
        message: RefCell::new(None),
        dossier_sources: RefCell::new(String::new()),
        minuteur: Timer::default(),
        toasts: RefCell::new(Vec::new()),
        minuteur_toasts: Timer::default(),
        prochain_toast: Cell::new(0),
        connexion_ecartee: Cell::new(0),
        connexion_lancee_a: Cell::new(None),
        connexion_etat: RefCell::new(String::new()),
    });
    a.principale.set_lignes(ModelRc::from(a.lignes.clone()));
    a.principale.set_projets(ModelRc::from(a.projets.clone()));
    a.principale.set_termines(ModelRc::from(a.termines.clone()));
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
        // Déjà ouverte derrière Brave ou réduite : `show` seul ne la ramène pas devant (banc du 28/12).
        amener_devant(a.principale.window());
        rafraichir(a);
    });
}

/// « Autre dossier… » depuis le popup (banc du 28/12) : seule la fenêtre Windows de choix de dossier s'ouvre. Le projet
/// est créé avec le nom tapé dans le popup (déjà vérifié), rendu actif, la vidéo y est ajoutée, et un toast le
/// confirme : le popup s'est fermé dès que la fenêtre de choix est passée devant. Une seule fenêtre de choix à la fois.
pub fn creer_projet_autre_dossier(service: Arc<Service>, moteur: Arc<Moteur>, nom: String, video: Option<VideoId>) {
    if CHOIX_DOSSIER_OUVERT.swap(true, Ordering::SeqCst) {
        // Une seconde demande n'est jamais avalée en silence : la fenêtre de choix est peut-être derrière Brave.
        journal::ecrire("logiciel", "autre dossier : une fenêtre de choix est déjà ouverte");
        let raison = "une fenêtre de choix de dossier est déjà ouverte (peut-être derrière Brave) : termine-la d'abord".to_string();
        annoncer(&service, Annonce::ProjetNonCree { nom, raison });
        return;
    }
    // Sur son propre fil : la fenêtre principale et la file continuent pendant que David choisit.
    std::thread::spawn(move || {
        let choix = {
            let _liberer = LibererChoixDossier;
            let depart = service.lire(|m| m.reglages.dossier_montages.clone());
            choisir_dossier(&format!("Où ranger les vidéos de « {nom} »"), depart.as_deref())
        };
        let Some(dossier) = choix else { return };
        let dossier = dossier.to_string_lossy().into_owned();
        // Rien n'est annoncé tant que la mémoire n'est pas écrite (relecture du 28/12).
        let r = service.modifier_ou_annuler(|m| {
            let id = m.creer_projet(&nom, Some(&dossier), maintenant(), |d| std::fs::create_dir_all(d).map_err(|e| e.to_string()))?;
            let video = video.map(|v| match m.ajouter(v, &id, false, maintenant()) {
                Ok(Ajout::Ajoutee { position, .. }) => Ok(position),
                Ok(Ajout::DejaPresente { .. }) => Err("elle y est déjà".to_string()),
                Err(e) => Err(e.to_string()),
            });
            Ok::<_, ytd_coeur::Refus>((id, video))
        });
        match r {
            Ok((id, video)) => {
                moteur.reveiller();
                let nom = service.lire(|m| m.projet(&id).map(|p| p.nom.clone())).unwrap_or(nom);
                annoncer(&service, Annonce::ProjetCree { projet_id: id.clone(), nom, dossier, video });
                let _ = slint::invoke_from_event_loop(move || {
                    avec(|a| {
                        *a.choisi.borrow_mut() = Some(id);
                        rafraichir(a);
                    });
                });
            }
            Err(e) => annoncer(&service, Annonce::ProjetNonCree { nom, raison: e.to_string() }),
        }
    });
}

/// Une seule fenêtre de choix de dossier à la fois (« Autre dossier… » du popup).
static CHOIX_DOSSIER_OUVERT: AtomicBool = AtomicBool::new(false);

/// Libère la place quand la fenêtre de choix se ferme, même si elle plante.
struct LibererChoixDossier;
impl Drop for LibererChoixDossier {
    fn drop(&mut self) {
        CHOIX_DOSSIER_OUVERT.store(false, Ordering::SeqCst);
    }
}

/// Choisit une fenêtre secondaire de l'appli.
type Secondaire = fn(&Appli) -> &slint::Window;

/// Place une fenêtre secondaire (question, nouveau projet, sources, réglages) au centre de la fenêtre principale quand
/// celle-ci est ouverte, sinon au centre de l'écran principal (banc du 28/12 : elles s'ouvraient loin de YTD).
/// `prevue` : sa taille en pixels logiques, tant que Windows ne l'a pas encore créée.
fn centrer(a: &Appli, w: &slint::Window, prevue: (f32, f32)) {
    let echelle = crate::systeme::echelle();
    let t = w.size();
    let (l, h) = if t.width > 0 && t.height > 0 {
        (t.width as i32, t.height as i32)
    } else {
        ((prevue.0 * echelle) as i32, (prevue.1 * echelle) as i32)
    };
    let p = a.principale.window();
    let (cx, cy) = if p.is_visible() && !p.is_minimized() {
        let (pos, tp) = (p.position(), p.size());
        (pos.x + tp.width as i32 / 2, pos.y + tp.height as i32 / 2)
    } else if let Some((droite, bas)) = crate::systeme::zone_de_travail() {
        (droite / 2, bas / 2)
    } else {
        return;
    };
    w.set_position(slint::PhysicalPosition::new(cx - l / 2, (cy - h / 2).max(0)));
}

/// Centre la fenêtre avant de la montrer, puis une fois créée par Windows (sa vraie taille est alors connue).
fn montrer_centree(a: &Rc<Appli>, choix: Secondaire, prevue: (f32, f32)) {
    centrer(a, choix(a), prevue);
    let _ = choix(a).show();
    Timer::single_shot(Duration::from_millis(30), move || {
        avec(|a| centrer(a, choix(a), prevue));
    });
}

/// Amène une fenêtre devant Brave (restaurée si elle était réduite).
fn amener_devant(w: &slint::Window) {
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};
    w.set_minimized(false);
    if let Ok(h) = w.window_handle().window_handle()
        && let RawWindowHandle::Win32(h) = h.as_raw()
    {
        crate::systeme::amener_devant(h.hwnd.get());
    }
}

fn preparer_nouveau(a: &Rc<Appli>, nom: &str) {
    a.nouveau.set_nom(nom.into());
    a.dossier_touche.set(false);
    let propose = a.service.lire(|m| m.dossier_propose(nom)).unwrap_or_default();
    a.nouveau.set_dossier(propose.into());
    a.nouveau.set_erreur("".into());
    a.nouveau.set_rendre_actif(true);
    montrer_centree(a, |a| a.nouveau.window(), (480.0, 330.0));
    amener_devant(a.nouveau.window());
}

/// Une question oui / non dans une fenêtre aux couleurs du logiciel (banc du 28/12 : plus de boîte de Windows).
/// `action` ne s'exécute que sur « oui » ; une nouvelle question remplace celle qui attendait encore.
fn demander(a: &Rc<Appli>, question: &str, detail: &str, bouton: &str, action: impl FnOnce(&Rc<Appli>) + 'static) {
    *a.apres_oui.borrow_mut() = Some(Box::new(action));
    a.question.set_question(question.into());
    a.question.set_detail(detail.into());
    a.question.set_bouton(bouton.into());
    montrer_centree(a, |a| a.question.window(), (440.0, 150.0));
    amener_devant(a.question.window());
}

fn repondre(a: &Rc<Appli>, oui: bool) {
    let action = a.apres_oui.borrow_mut().take();
    let _ = a.question.hide();
    if oui && let Some(action) = action {
        action(a);
    }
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
    a.question.on_oui(|| {
        avec(|a| repondre(a, true));
    });
    a.question.on_non(|| {
        avec(|a| repondre(a, false));
    });
    // Fermer la fenêtre de question par sa croix vaut « Annuler ».
    a.question.window().on_close_requested(|| {
        avec(|a| repondre(a, false));
        slint::CloseRequestResponse::HideWindow
    });
    let p = &a.principale;
    // Regarder un projet ne le rend pas actif : le projet actif (celui du bouton « Ajouter » de YouTube) se change
    // avec « Rendre actif » ou depuis le popup (passe finale, à confirmer avec David).
    p.on_choisir_projet(|id| {
        avec(|a| {
            *a.choisi.borrow_mut() = Some(id.to_string());
            rafraichir(a);
        });
    });
    p.on_rendre_actif(|| {
        avec(|a| {
            let Some(id) = a.choisi.borrow().clone() else { return };
            if let Err(e) = a.service.modifier(|m| m.choisir_actif(&id)) {
                dire(a, &e.to_string());
            }
            rafraichir(a);
        });
    });
    p.on_basculer_pause(|| demande_icone(Demande::BasculerPause));
    p.on_retirer_projet(|| {
        avec(|a| {
            let Some(id) = a.choisi.borrow().clone() else { return };
            let nom = a.service.lire(|m| m.projet(&id).map(|p| p.nom.clone())).unwrap_or_default();
            demander(
                a,
                &format!("Retirer le projet « {nom} » de YouTube Downloader ?"),
                "Son dossier et ses vidéos restent sur le disque ; seule la liste du logiciel est oubliée.",
                "Retirer le projet",
                move |a| match a.service.modifier(|m| m.supprimer_projet(&id)) {
                    Ok(()) => {
                        // Seulement s'il est encore celui affiché : David a pu en choisir un autre pendant la question.
                        let encore_affiche = a.choisi.borrow().as_deref() == Some(id.as_str());
                        if encore_affiche {
                            *a.choisi.borrow_mut() = None;
                        }
                        rafraichir(a);
                    }
                    Err(e) => dire(a, &format!("{e} Retire-les d'abord, ou attends qu'elles soient rangées.")),
                },
            );
        });
    });
    p.on_nouveau_projet(|| {
        avec(|a| preparer_nouveau(a, ""));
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
            let confirmation = match if texte.is_empty() { Ok(()) } else { bureau::copier(&texte) } {
                Ok(()) if !texte.is_empty() => "Copié dans le presse-papiers ✓",
                Ok(()) => "Aucune vidéo rangée : rien à copier.",
                Err(e) => {
                    journal::ecrire("logiciel", &format!("presse-papiers : {e}"));
                    "Copie impossible : réessaie."
                }
            };
            a.sources.set_projet(nom.into());
            a.sources.set_texte(texte.into());
            a.sources.set_confirmation(confirmation.into());
            *a.dossier_sources.borrow_mut() = dossier;
            montrer_centree(a, |a| a.sources.window(), (560.0, 460.0));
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
            if a.service.lire(|m| m.lignes.iter().any(|l| l.projet == id && l.etape.active())) {
                dire(a, "Des vidéos de ce projet sont en cours : mets-les en pause avant de changer le dossier.");
                return;
            }
            let actuel = projet_choisi_dossier(a);
            // On indique où se trouve maintenant le dossier déplacé : les fichiers, eux, ne sont pas déplacés.
            if let Some(d) = choisir_dossier("Le dossier du projet a été déplacé ? Indique où il est maintenant", actuel.as_deref()) {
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
                "retirer" => {
                    let rangee = a.service.lire(|mem| mem.ligne(cle).is_some_and(|l| l.etape == Etape::Rangee));
                    let detail = if rangee {
                        "Elle sort de la liste et de sources.txt. Le fichier reste dans le dossier du projet."
                    } else {
                        "Son téléchargement est arrêté et ses fichiers en cours sont effacés."
                    };
                    demander(a, "Retirer cette vidéo du projet ?", detail, "Retirer", move |a| {
                        if let Err(e) = a.moteur.retirer(cle) {
                            dire(a, &e);
                        }
                        rafraichir(a);
                    });
                    Ok(())
                }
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
    p.on_montrer_connexion(|| {
        avec(|a| {
            a.connexion_ecartee.set(0);
            rafraichir(a);
        });
    });
    p.on_connexion_plus_tard(|| {
        avec(|a| {
            a.connexion_ecartee.set(a.service.lire(Memoire::lignes_attendant_connexion));
            rafraichir(a);
        });
    });
    p.on_reconnecter(|| {
        avec(|a| {
            // Un nouveau code à chaque clic : seul le dernier, pendant 15 min, permet l'envoi automatique.
            let ouvert = bureau::nouveau_jeton().and_then(|jeton| {
                a.service.modifier(|m| m.jeton_secours = Some((jeton.clone(), maintenant() + 900)));
                bureau::ouvrir_connexion_secours(&jeton)
            });
            match ouvert {
                Ok(()) => {
                    a.connexion_lancee_a.set(Some(Instant::now()));
                    a.connexion_etat.borrow_mut().clear();
                }
                Err(e) => *a.connexion_etat.borrow_mut() = e,
            }
            rafraichir(a);
        });
    });
    p.on_reglages(|| {
        avec(|a| {
            remplir_reglages(a);
            montrer_centree(a, |a| a.reglages.window(), (560.0, 560.0));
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
            let r = a.service.modifier_ou_annuler(|m| {
                let id = m.creer_projet(&nom, Some(&dossier), maintenant(), |d| std::fs::create_dir_all(d).map_err(|e| e.to_string()))?;
                if !rendre_actif {
                    m.actif = actif_avant.clone();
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
                Err(e) => a.nouveau.set_erreur(e.into()),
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
                a.service.modifier(|m| m.reglages.demarrage_windows = avant);
                a.reglages.set_demarrage_windows(avant);
            }
            a.moteur.reveiller();
        });
    });
    r.on_verifier_outil(|| {
        avec(|a| {
            a.reglages.set_etat_outil(if a.moteur.nombre_actives() > 0 {
                "vérification à la fin des vidéos en cours…".into()
            } else {
                "vérification…".into()
            });
            // Le moteur fait la vérification quand rien ne tourne, sans nouveau départ d'ici là (passe finale).
            a.moteur.demander_mise_a_jour(Box::new(move |r| {
                let _ = slint::invoke_from_event_loop(move || {
                    avec(|a| {
                        a.reglages.set_etat_outil(match &r {
                            Ok(t) | Err(t) => t.clone().into(),
                        });
                        remplir_reglages(a);
                    });
                });
            }));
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
    a.reglages.set_version_outil(format!("yt-dlp {}", a.moteur.version_ytdlp()).into());
    if a.reglages.get_etat_outil().is_empty() {
        a.reglages.set_etat_outil("vérifié chaque jour, mis à jour tout seul".into());
    }
    let connecte = secours::connecte() && secours_le.is_some();
    a.reglages.set_secours_connecte(connecte);
    a.reglages.set_secours(
        match secours_le {
            Some(t) if connecte => format!(
                "Connecté {}. Utilisé seulement si YouTube bloque. Ton compte principal n'est jamais lu. Quand ses cookies expirent, YouTube Downloader propose de le reconnecter.",
                date(t)
            ),
            _ => "Non connecté. Pour le connecter : popup de l'extension sur une page YouTube › Réglages › Connecter.".into(),
        }
        .into(),
    );
    a.reglages.set_montages(
        r.dossier_montages
            .map(|d| format!("{d} — un nouveau projet y range ses vidéos dans « <nom> »."))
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
    if n == 0 {
        return arreter_et_quitter(a);
    }
    let detail = format!(
        "{n} vidéo{} en cours — elle{} reprendr{} au prochain lancement.",
        if n > 1 { "s" } else { "" },
        if n > 1 { "s" } else { "" },
        if n > 1 { "ont" } else { "a" }
    );
    demander(a, "Quitter YouTube Downloader ?", &detail, "Quitter", arreter_et_quitter);
}

fn arreter_et_quitter(a: &Rc<Appli>) {
    a.moteur.arreter_tout();
    journal::ecrire("logiciel", "arrêt demandé par David");
    // Pas d'icône « fantôme » près de l'horloge.
    a.zone.borrow_mut().take();
    let _ = slint::quit_event_loop();
}

/// Le fil des vignettes : une seule requête à la fois, 10 s au plus, fichier temporaire puis renommage.
fn lancer_vignettes() -> std::sync::mpsc::Sender<VideoId> {
    let (envoi, reception) = std::sync::mpsc::channel::<VideoId>();
    std::thread::spawn(move || {
        let config = ureq::Agent::config_builder().timeout_global(Some(Duration::from_secs(10))).build();
        let agent: ureq::Agent = config.into();
        for id in reception {
            let dossier = config::dossier_donnees().join("vignettes");
            let fichier = dossier.join(format!("{id}.jpg"));
            let mut pret = fichier.is_file();
            if !pret {
                let _ = std::fs::create_dir_all(&dossier);
                let url = format!("https://i.ytimg.com/vi/{id}/mqdefault.jpg");
                let octets = agent.get(&url).call().ok().and_then(|mut r| r.body_mut().read_to_vec().ok());
                if let Some(o) = octets.filter(|o| !o.is_empty()) {
                    let tmp = fichier.with_extension("jpg.tmp");
                    pret = std::fs::write(&tmp, o).is_ok() && std::fs::rename(&tmp, &fichier).is_ok();
                }
            }
            let _ = slint::invoke_from_event_loop(move || {
                avec(|a| {
                    let image = if pret { Image::load_from_path(&fichier).ok() } else { None };
                    match image {
                        Some(i) => {
                            a.vignettes.borrow_mut().insert(id.texte().to_string(), i);
                        }
                        None => {
                            a.vignettes_echec.borrow_mut().insert(id.texte().to_string(), Instant::now());
                            a.demandees.borrow_mut().remove(id.texte());
                        }
                    }
                });
            });
        }
    });
    envoi
}

/// La vignette d'une vidéo (téléchargée une fois dans `%LOCALAPPDATA%\YTD\vignettes`, nouvel essai 5 min après un
/// échec).
fn vignette(a: &Rc<Appli>, id: &VideoId) -> Image {
    if let Some(i) = a.vignettes.borrow().get(id.texte()) {
        return i.clone();
    }
    let trop_tot = a.vignettes_echec.borrow().get(id.texte()).is_some_and(|t| t.elapsed() < Duration::from_secs(300));
    if !trop_tot && a.demandees.borrow_mut().insert(id.texte().to_string()) {
        let _ = a.file_vignettes.send(id.clone());
    }
    Image::default()
}

/// Met un modèle à jour sur place : seules les lignes qui changent sont touchées, la liste ne saute pas.
fn maj_modele<T: Clone + PartialEq + 'static>(modele: &VecModel<T>, nouveau: Vec<T>) {
    if nouveau.len() != modele.row_count() {
        modele.set_vec(nouveau);
        return;
    }
    for (i, l) in nouveau.into_iter().enumerate() {
        if modele.row_data(i).as_ref() != Some(&l) {
            modele.set_row_data(i, l);
        }
    }
}

/// L'état court (barre d'état, icône) et le nom du projet actif.
fn etat_court(m: &Memoire) -> (String, String) {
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
    let actif = m.actif.as_ref().and_then(|id| m.projet(id)).map(|p| p.nom.clone()).unwrap_or_else(|| "—".into());
    (etat, actif)
}

/// Remet la fenêtre et l'icône à jour depuis la mémoire. Fenêtre cachée : seule l'icône est tenue à jour.
fn rafraichir(a: &Rc<Appli>) {
    if !a.principale.window().is_visible() {
        let (etat, actif, pause) = a.service.lire(|m| {
            let (e, ac) = etat_court(m);
            (e, ac, m.tout_en_pause)
        });
        if let Some(z) = a.zone.borrow().as_ref() {
            z.mettre_a_jour(&etat, &actif, pause);
        }
        return;
    }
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
    // Modèles gardés et mis à jour sur place : recréés à chaque tour, ils perdraient des clics (passe finale).
    maj_modele(&a.projets, m.projets.iter().filter(|p| !p.termine).map(projet_ui).collect());
    maj_modele(&a.termines, m.projets.iter().filter(|p| p.termine).map(projet_ui).collect());
    p.set_a_un_projet(choisi.is_some());

    if let Some(id) = &choisi {
        let pr = m.projet(id).cloned();
        let mut lignes: Vec<&Ligne> = m.lignes.iter().filter(|l| &l.projet == id && l.etape != Etape::Annulee).collect();
        // Les dernières ajoutées en haut (David, 29/12) ; l'ordre de passage de la file, lui, ne change pas.
        lignes.sort_by_key(|l| std::cmp::Reverse((l.ajoutee_le, l.cle)));
        let en_cours = lignes.iter().filter(|l| l.etape.dans_la_file()).count();
        let ranges = lignes.iter().filter(|l| l.etape == Etape::Rangee).count();
        let erreurs = lignes.iter().filter(|l| l.etape == Etape::Erreur).count();
        let poids: u64 = lignes.iter().filter(|l| l.etape == Etape::Rangee).filter_map(|l| l.infos.as_ref()?.taille).sum();
        p.set_projet_nom(pr.as_ref().map(|p| p.nom.clone()).unwrap_or_default().into());
        p.set_projet_dossier(pr.as_ref().map(|p| p.dossier.clone()).unwrap_or_default().into());
        p.set_projet_termine(pr.as_ref().is_some_and(|p| p.termine));
        p.set_projet_actif(m.actif.as_deref() == Some(id.as_str()));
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
        maj_modele(&a.lignes, visibles);
    } else if a.lignes.row_count() > 0 {
        a.lignes.set_vec(Vec::new());
    }

    remplir_connexion(a, &m);

    // Barre d'état et icône.
    let (etat, actif) = etat_court(&m);
    p.set_en_pause(m.tout_en_pause);
    p.set_barre_gauche(etat.clone().into());
    p.set_barre_secours(
        match m.secours_connecte_le {
            Some(t) if secours::connecte() => format!("Compte de secours : connecté {}", date(t)),
            _ => "Compte de secours : non connecté".into(),
        }
        .into(),
    );
    p.set_barre_outil(format!("yt-dlp {}", a.moteur.version_ytdlp()).into());
    // Un message s'efface au bout de 6 s.
    let expire = a.message.borrow().as_ref().is_some_and(|(_, t)| t.elapsed() > Duration::from_secs(6));
    if expire {
        *a.message.borrow_mut() = None;
        p.set_message(SharedString::new());
    }
    if let Some(z) = a.zone.borrow().as_ref() {
        z.mettre_a_jour(&etat, &actif, m.tout_en_pause);
    }
}

/// La fenêtre de reconnexion du compte de secours (maquette, planche 6) : affichée tant que des vidéos attendent la
/// connexion, sauf après « Plus tard » ; refermée toute seule quand les cookies arrivent (les vidéos repartent).
fn remplir_connexion(a: &Rc<Appli>, m: &Memoire) {
    let p = &a.principale;
    let attente: Vec<&Ligne> = m.lignes.iter().filter(|l| l.etape == Etape::AttendConnexion).collect();
    let n = attente.len();
    if n == 0 {
        a.connexion_ecartee.set(0);
        a.connexion_lancee_a.set(None);
        a.connexion_etat.borrow_mut().clear();
        p.set_connexion_visible(false);
        return;
    }
    if n < a.connexion_ecartee.get() {
        a.connexion_ecartee.set(n);
    }
    let titre = |l: &Ligne| l.infos.as_ref().map(|i| i.titre.clone()).filter(|t| !t.is_empty()).unwrap_or_else(|| l.video.url());
    let mut videos: Vec<SharedString> = attente.iter().take(4).map(|l| titre(l).into()).collect();
    if n > 4 {
        videos.push(format!("et {} autre{}", n - 4, if n - 4 > 1 { "s" } else { "" }).into());
    }
    let resume = if n == 1 { "1 vidéo attend — elle repartira toute seule".to_string() } else { format!("{n} vidéos attendent — elles repartiront toutes seules") };
    let lancee = a.connexion_lancee_a.get();
    if lancee.is_some_and(|t| t.elapsed() > Duration::from_secs(180)) && a.connexion_etat.borrow().is_empty() {
        *a.connexion_etat.borrow_mut() =
            "Rien ne se passe ? Ferme toutes les fenêtres privées de Brave puis « Rouvrir », et vérifie que l'extension YTD est autorisée en navigation privée (brave://extensions › Détails).".into();
    }
    p.set_connexion_resume(resume.into());
    p.set_connexion_videos(ModelRc::new(VecModel::from(videos)));
    p.set_connexion_lancee(lancee.is_some());
    p.set_connexion_etat(a.connexion_etat.borrow().as_str().into());
    p.set_connexion_visible(n > a.connexion_ecartee.get());
}

// ─── Toasts (maquette, planche 4 ; remplacent les notifications Windows, banc du 28/12) ───

/// Un toast affiché.
struct ToastActif {
    numero: u64,
    /// Style « ne prend jamais la main » posé : la fenêtre Windows n'existe qu'au tour de boucle suivant l'affichage,
    /// d'où des essais répétés (relecture du 28/12).
    prepare: bool,
    essais: u8,
    fenetre: FenetreToast,
    annonces: Vec<Annonce>,
    cible: Cible,
    duree: Duration,
    restant: Duration,
}

thread_local! {
    /// Vrai le temps de créer une fenêtre de toast : toutes les fenêtres passent par le même crochet de création
    /// (posé dans `lancer`), qui reconnaît ainsi celle-ci et la crée sans prendre la main ni bouton de barre des tâches.
    static CREATION_TOAST: Cell<bool> = const { Cell::new(false) };
}

/// Ce que le crochet de création change, pour toutes les fenêtres puis pour celles des toasts.
///
/// Toutes sont opaques : Slint les crée transparentes par défaut sous Windows (DWM laisse voir ce qu'il y a derrière
/// chaque pixel d'alpha nul), et son rendu logiciel ne repeint que les zones qui changent. Après une réduction ou un
/// masquage, Windows vide l'image de la fenêtre : tant que le reste n'était pas repeint, on voyait au travers et seuls
/// les boutons et la ligne en cours restaient dessinés. Aucun fond de YTD n'est translucide (les coins arrondis des
/// toasts viennent de DWM), donc l'opacité ne retire rien.
fn attributs_fenetre(a: slint::winit_030::winit::window::WindowAttributes) -> slint::winit_030::winit::window::WindowAttributes {
    use slint::winit_030::winit::platform::windows::WindowAttributesExtWindows;
    use slint::winit_030::winit::window::WindowLevel;
    let a = a.with_transparent(false);
    if CREATION_TOAST.with(Cell::get) {
        a.with_active(false).with_skip_taskbar(true).with_decorations(false).with_resizable(false).with_window_level(WindowLevel::AlwaysOnTop)
    } else {
        a
    }
}

/// Annonce quelque chose par un toast, depuis n'importe quel fil. La case « Notifications » des réglages les coupe, sauf
/// les réponses à un geste de David (projet créé ou non depuis le popup).
pub fn annoncer(service: &Service, annonce: Annonce) {
    if !toasts::toujours_montree(&annonce) && !service.lire(|m| m.reglages.notifications) {
        return;
    }
    let _ = slint::invoke_from_event_loop(move || {
        avec(|a| afficher_toast(a, annonce));
    });
}

/// Reçoit les événements du moteur, depuis n'importe quel fil.
pub fn recevoir_evenement(service: &Service, e: Evenement) {
    let annonce = match e {
        Evenement::Rangee { titre, projet_id, projet } => Annonce::Rangee { projet_id, projet, titre },
        Evenement::Erreur { titre, projet_id, message } => Annonce::Erreur { projet_id, titre, message },
    };
    annoncer(service, annonce);
}

fn remplir_toast(f: &FenetreToast, r: &Rendu) {
    f.set_titre(r.titre.as_str().into());
    f.set_texte(r.texte.as_str().into());
    f.set_teinte(match r.teinte {
        Teinte::Ajout => slint::Color::from_rgb_u8(0x2b, 0xa3, 0xa0),
        Teinte::Rangee => slint::Color::from_rgb_u8(0x46, 0xa7, 0x58),
        Teinte::Erreur => slint::Color::from_rgb_u8(0xe5, 0x48, 0x4d),
    });
    f.set_restant(1.0);
}

fn afficher_toast(a: &Rc<Appli>, annonce: Annonce) {
    // Même genre qu'un toast affiché (« ajoutée », « rangée ») : il le rejoint et repart pour toute sa durée.
    if let Some(genre) = toasts::regroupement(&annonce) {
        let mut liste = a.toasts.borrow_mut();
        if let Some(t) = liste.iter_mut().rev().find(|t| t.annonces.last().and_then(toasts::regroupement) == Some(genre)) {
            t.annonces.push(annonce);
            let r = toasts::rendu(&t.annonces);
            remplir_toast(&t.fenetre, &r);
            (t.cible, t.duree, t.restant) = (r.cible, r.duree, r.duree);
            return;
        }
    }
    let r = toasts::rendu(std::slice::from_ref(&annonce));
    CREATION_TOAST.with(|c| c.set(true));
    let fenetre = FenetreToast::new();
    CREATION_TOAST.with(|c| c.set(false));
    let fenetre = match fenetre {
        Ok(f) => f,
        Err(e) => {
            journal::ecrire("logiciel", &format!("toast impossible ({e})"));
            return;
        }
    };
    remplir_toast(&fenetre, &r);
    let numero = a.prochain_toast.get();
    a.prochain_toast.set(numero + 1);
    fenetre.on_ouvrir(move || {
        avec(|a| {
            if let Some(cible) = retirer_toast(a, numero) {
                ouvrir_cible(a, &cible);
            }
        });
    });
    fenetre.on_fermer(move || {
        avec(|a| retirer_toast(a, numero));
    });
    let trop = {
        let mut liste = a.toasts.borrow_mut();
        liste.push(ToastActif {
            numero,
            prepare: false,
            essais: 0,
            fenetre,
            annonces: vec![annonce],
            cible: r.cible,
            duree: r.duree,
            restant: r.duree,
        });
        (liste.len() > PILE_MAX).then(|| liste.remove(0))
    };
    if let Some(ancien) = trop {
        effacer(ancien);
    }
    placer_toasts(a);
    if !a.minuteur_toasts.running() {
        a.minuteur_toasts.start(TimerMode::Repeated, Duration::from_millis(100), || {
            avec(faire_passer_le_temps);
        });
    }
}

/// Le temps passe pour chaque toast, sauf celui que la souris survole ; ceux arrivés au bout s'effacent.
fn faire_passer_le_temps(a: &Rc<Appli>) {
    let pas = Duration::from_millis(100);
    let finis: Vec<u64> = a
        .toasts
        .borrow_mut()
        .iter_mut()
        .filter_map(|t| {
            preparer(t);
            if !t.fenetre.get_survol() {
                t.restant = t.restant.saturating_sub(pas);
            }
            t.fenetre.set_restant(t.restant.as_secs_f32() / t.duree.as_secs_f32().max(0.1));
            t.restant.is_zero().then_some(t.numero)
        })
        .collect();
    for n in finis {
        retirer_toast(a, n);
    }
    if a.toasts.borrow().is_empty() {
        a.minuteur_toasts.stop();
    }
}

/// Retire un toast (clic, croix, temps écoulé) et resserre la pile ; rend où son clic mène.
fn retirer_toast(a: &Rc<Appli>, numero: u64) -> Option<Cible> {
    let t = {
        let mut liste = a.toasts.borrow_mut();
        let i = liste.iter().position(|t| t.numero == numero)?;
        liste.remove(i)
    };
    let cible = t.cible.clone();
    effacer(t);
    placer_toasts(a);
    Some(cible)
}

/// Cache la fenêtre tout de suite ; elle est détruite juste après, hors de l'événement en cours (on peut être dans son
/// propre clic).
fn effacer(t: ToastActif) {
    let _ = t.fenetre.hide();
    Timer::single_shot(Duration::ZERO, move || drop(t));
}

/// Pose le style « ne prend jamais la main, hors barre des tâches et Alt+Tab » dès que la fenêtre Windows existe ;
/// au bout de 1 s d'essais (10 tours), le journal le dit.
fn preparer(t: &mut ToastActif) {
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};
    if t.prepare || t.essais >= 10 {
        return;
    }
    let w = t.fenetre.window();
    if !w.is_visible() {
        return;
    }
    if let Ok(h) = w.window_handle().window_handle()
        && let RawWindowHandle::Win32(h) = h.as_raw()
    {
        crate::systeme::preparer_toast(h.hwnd.get());
        t.prepare = true;
        return;
    }
    t.essais += 1;
    if t.essais == 10 {
        journal::ecrire("logiciel", "toast : fenêtre Windows introuvable, style « sans prise de main » non posé");
    }
}

/// Place les toasts en bas à droite de l'écran principal, le plus récent en bas, et montre ceux qui ne le sont pas
/// encore (créés sans activation par le crochet ; le style est posé par `preparer`). Zone de l'écran introuvable : ils
/// s'affichent quand même, là où Windows les met.
fn placer_toasts(a: &Rc<Appli>) {
    let zone = crate::systeme::zone_de_travail();
    if zone.is_none() {
        journal::ecrire("logiciel", "toast : zone de l'écran introuvable, position laissée à Windows");
    }
    let echelle = crate::systeme::echelle();
    for (rang_bas, t) in a.toasts.borrow_mut().iter_mut().rev().enumerate() {
        let w = t.fenetre.window();
        let position = zone.map(|(droite, bas)| toasts::position(droite, bas, echelle, rang_bas));
        if let Some((x, y)) = position {
            w.set_position(slint::PhysicalPosition::new(x, y));
        }
        if !w.is_visible() {
            let _ = t.fenetre.show();
            if let Some((x, y)) = position {
                w.set_position(slint::PhysicalPosition::new(x, y));
            }
        }
        preparer(t);
    }
}

/// Un clic sur un toast : YTD devant Brave, sur le bon projet et le bon onglet.
fn ouvrir_cible(a: &Rc<Appli>, c: &Cible) {
    if let Some(id) = &c.projet_id {
        *a.choisi.borrow_mut() = Some(id.clone());
        a.onglet.set(c.onglet);
        a.principale.set_onglet(c.onglet);
    }
    let _ = a.principale.show();
    amener_devant(a.principale.window());
    rafraichir(a);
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
