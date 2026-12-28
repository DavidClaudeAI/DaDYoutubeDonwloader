//! YouTube Downloader (YTD) — le logiciel Windows. Référence : `docs/CADRAGE-GESTIONNAIRE-FILE.md`.
//!
//! Modes, selon les arguments :
//! - `chrome-extension://…/` (lancé par Brave) : **relais** native messaging ;
//! - `--demarrage` : logiciel principal sans ouvrir la fenêtre (lancement avec Windows, ou par le relais) ;
//! - rien : logiciel principal, fenêtre ouverte ; si une instance tourne déjà, elle est réveillée.

#![cfg_attr(not(test), windows_subsystem = "windows")]

mod bureau;
mod config;
mod disque;
mod fenetre;
mod journal;
mod moteur;
mod outils;
mod processus;
mod relais;
mod secours;
mod service;
mod systeme;
mod toasts;
mod tube;
mod zone;

use std::sync::atomic::AtomicBool;
use std::sync::{Arc, mpsc};

/// Vrai dans le logiciel principal (pas dans le relais).
static LOGICIEL: AtomicBool = AtomicBool::new(false);

use serde_json::json;
use ytd_coeur::protocole::{self, Effet};

fn main() {
    // Une panique va au journal (jamais sur la sortie du relais, qui ne porte que le protocole), puis arrête tout :
    // un logiciel à moitié vivant (verrou tenu, tube sourd) serait pire qu'un arrêt franc (revue n° 1, constat 10).
    std::panic::set_hook(Box::new(|info| {
        let ou = info.location().map(|l| format!("{}:{}", l.file(), l.line())).unwrap_or_default();
        journal::ecrire("panique", &format!("arrêt sur panique à {ou}"));
        // Aucune copie en clair des cookies ne survit à un arrêt brutal — seulement dans le logiciel principal : une
        // panique du relais ne doit pas effacer la copie d'un essai en cours (revue n° 2).
        if LOGICIEL.load(std::sync::atomic::Ordering::SeqCst) {
            // Plus aucune copie des cookies ne peut naître pendant que le message est affiché ; balayage avant et après.
            secours::interdire_copies();
            secours::balayer_copies();
            // Jamais un arrêt muet : David le sait tout de suite (passe finale).
            alerter("YouTube Downloader s'est arrêté à cause d'une erreur imprévue. Relance-le : la file reprendra où elle en était (détail dans le journal).");
            secours::balayer_copies();
        }
        std::process::exit(101);
    }));
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.first().is_some_and(|a| a.starts_with("chrome-extension://")) {
        std::process::exit(relais::executer(&args));
    }
    let au_demarrage = args.iter().any(|a| a == "--demarrage");
    std::process::exit(logiciel(au_demarrage));
}

/// Réveille l'instance qui tourne déjà (seconde ouverture par David).
/// Seconde ouverture (menu Démarrer) : montre la fenêtre de l'instance qui tourne. Le tube est vérifié comme le fait le
/// relais (propriétaire et exécutable) avant de céder à son serveur le droit de passer devant (relecture du 28/12).
fn reveiller_instance(nom_tube: &str, sid: &str) {
    let Ok(exe) = std::env::current_exe() else { return };
    if let Ok(mut t) = relais::connecter(nom_tube, &exe, sid) {
        systeme::ceder_premier_plan(&t);
        let id = format!("instance-{}-{}", std::process::id(), service::maintenant());
        let demande = json!({"v": protocole::VERSION, "id": id, "type": "ouvrir"});
        let _ = tube::ecrire_trame(&mut t, demande.to_string().as_bytes());
        let _ = tube::lire_trame(&mut t);
    }
}

fn logiciel(au_demarrage: bool) -> i32 {
    LOGICIEL.store(true, std::sync::atomic::Ordering::SeqCst);
    let Ok(sid) = systeme::sid_utilisateur() else { return 1 };
    let nom_tube = config::nom_tube(&sid);
    let _verrou = match systeme::prendre_verrou(&config::nom_verrou(&sid)) {
        Ok(Some(v)) => v,
        Ok(None) => {
            if !au_demarrage {
                reveiller_instance(&nom_tube, &sid);
            }
            return 0;
        }
        Err(e) => {
            journal::ecrire("logiciel", &format!("verrou d'instance impossible ({e})"));
            return 1;
        }
    };
    // Verrou à nom fixe, seulement pour que l'installeur sache que YTD tourne (et le ferme avant de le remplacer).
    let _ouvert = systeme::prendre_verrou(&format!(r"Local\YTD-ouvert{}", config::suffixe_essai().map(|s| format!("-{s}")).unwrap_or_default()));
    journal::nettoyer();
    journal::ecrire("logiciel", &format!("départ (fenêtre : {})", if au_demarrage { "non" } else { "oui" }));

    let (envoi, reception) = mpsc::channel::<Effet>();
    secours::proteger_valeurs();
    let service = match service::Service::demarrer(config::chemin_memoire(), envoi, Box::new(secours::garder)) {
        Ok(s) => Arc::new(s),
        Err(e) => {
            journal::ecrire("logiciel", &format!("démarrage refusé : {e}"));
            alerter(&format!("YouTube Downloader ne peut pas démarrer : {e}."));
            return 2;
        }
    };
    secours::balayer_copies();
    moteur::remettre_d_aplomb(&service);
    // La liaison s'ouvre tout de suite : la recherche des outils (qui lance ffmpeg) vient après, pour que l'extension
    // ne voie pas « logiciel fermé » pendant le démarrage.
    let s = Arc::clone(&service);
    if let Err(e) = tube::servir(nom_tube, sid, Arc::new(move |d: &[u8]| s.traiter_message(d))) {
        journal::ecrire("logiciel", &format!("tube impossible ({e}) : arrêt"));
        alerter("YouTube Downloader ne peut pas démarrer : sa liaison avec l'extension est occupée par un autre programme.");
        return 1;
    }
    // Le lancement avec Windows suit le réglage (l'installeur ne le force pas) — seulement pour le logiciel installé,
    // jamais pour une version de développement.
    let installe = std::env::current_exe().is_ok_and(|e| e.to_string_lossy().to_lowercase().contains(r"\programs\ytd\"));
    if installe && config::suffixe_essai().is_none() {
        let voulu = service.lire(|m| m.reglages.demarrage_windows);
        if let Err(e) = bureau::demarrage_windows(voulu) {
            journal::ecrire("logiciel", &e);
        }
    }
    let outils = outils::Outils::trouver();
    let pour_evenements = Arc::clone(&service);
    let moteur = moteur::Moteur::nouveau(
        Arc::clone(&service),
        outils,
        Box::new(move |e| {
            // Le journal ne reçoit ni titre ni identifiant de vidéo (cadrage §6.4) : seulement la nature.
            let nature = match &e {
                moteur::Evenement::Rangee { .. } => "vidéo rangée",
                moteur::Evenement::Erreur { .. } => "vidéo en erreur",
            };
            journal::ecrire("moteur", &format!("événement : {nature}"));
            fenetre::recevoir_evenement(&pour_evenements, e);
        }),
    );
    {
        let m = Arc::clone(&moteur);
        std::thread::spawn(move || {
            m.outils().vider_cache();
            m.demarrer();
        });
    }

    // Les demandes de l'extension qui touchent la fenêtre passent sur le fil principal.
    {
        let m = Arc::clone(&moteur);
        let pour_ajouts = Arc::clone(&service);
        std::thread::spawn(move || {
            for e in reception {
                journal::ecrire("logiciel", &format!("effet : {}", nom_effet(&e)));
                match e {
                    Effet::FileChangee => m.reveiller(),
                    Effet::Ouvrir => {
                        let _ = slint::invoke_from_event_loop(fenetre::montrer_principale);
                    }
                    Effet::CreerProjetAutreDossier { nom, video } => {
                        fenetre::creer_projet_autre_dossier(Arc::clone(&pour_ajouts), Arc::clone(&m), nom, video);
                    }
                    Effet::VideoAjoutee { projet_id, projet, position } => {
                        fenetre::annoncer(&pour_ajouts, toasts::Annonce::Ajoutee { projet_id, projet, position });
                    }
                    Effet::CookiesSecours(_) => {}
                }
            }
        });
    }

    if let Err(e) = fenetre::lancer(Arc::clone(&service), Arc::clone(&moteur), au_demarrage) {
        journal::ecrire("logiciel", &format!("fenêtre impossible ({e})"));
        alerter("La fenêtre de YouTube Downloader ne peut pas s'ouvrir. La file continue en arrière-plan ; détail dans le journal.");
        // Sans fenêtre, la file continue : le relais et le moteur tournent toujours.
        loop {
            std::thread::sleep(std::time::Duration::from_secs(3600));
        }
    }
    0
}

/// Une panne au démarrage n'est jamais muette (revue n° 1, constat 10) — sauf dans une instance d'essai (tests).
fn alerter(texte: &str) {
    if config::suffixe_essai().is_none() {
        bureau::alerter("YouTube Downloader", texte);
    }
}

fn nom_effet(e: &Effet) -> &'static str {
    match e {
        Effet::Ouvrir => "ouvrir",
        Effet::CreerProjetAutreDossier { .. } => "creer_projet_autre_dossier",
        Effet::CookiesSecours(_) => "cookies_secours",
        Effet::FileChangee => "file_changee",
        Effet::VideoAjoutee { .. } => "video_ajoutee",
    }
}
