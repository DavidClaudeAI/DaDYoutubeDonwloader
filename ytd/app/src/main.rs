//! YouTube Downloader (YTD) — le logiciel Windows. Référence : `docs/CADRAGE-GESTIONNAIRE-FILE.md`.
//!
//! Modes, selon les arguments :
//! - `chrome-extension://…/` (lancé par Brave) : **relais** native messaging ;
//! - `--demarrage` : logiciel principal sans ouvrir la fenêtre (lancement avec Windows, ou par le relais) ;
//! - rien : logiciel principal, fenêtre ouverte ; si une instance tourne déjà, elle est réveillée.

#![cfg_attr(not(test), windows_subsystem = "windows")]

mod config;
mod disque;
mod journal;
mod moteur;
mod outils;
mod processus;
mod relais;
mod secours;
mod service;
mod systeme;
mod tube;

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
fn reveiller_instance(nom_tube: &str) {
    if let Ok(mut t) = tube::se_connecter(nom_tube) {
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
                reveiller_instance(&nom_tube);
            }
            return 0;
        }
        Err(e) => {
            journal::ecrire("logiciel", &format!("verrou d'instance impossible ({e})"));
            return 1;
        }
    };
    journal::nettoyer();
    journal::ecrire("logiciel", &format!("départ (fenêtre : {})", if au_demarrage { "non" } else { "oui" }));

    let (envoi, reception) = mpsc::channel::<Effet>();
    secours::proteger_valeurs();
    let service = match service::Service::demarrer(config::chemin_memoire(), envoi, Box::new(secours::garder)) {
        Ok(s) => Arc::new(s),
        Err(e) => {
            journal::ecrire("logiciel", &format!("démarrage refusé : {e}"));
            return 2;
        }
    };
    secours::balayer_copies();
    moteur::remettre_d_aplomb(&service);
    let outils = outils::Outils::trouver();
    let moteur = moteur::Moteur::nouveau(
        Arc::clone(&service),
        outils,
        // Le journal ne reçoit ni titre ni identifiant de vidéo (cadrage §6.4) : seulement la nature de l'événement.
        Box::new(|e| {
            let nature = match e {
                moteur::Evenement::Rangee { .. } => "vidéo rangée",
                moteur::Evenement::Erreur { .. } => "vidéo en erreur",
            };
            journal::ecrire("moteur", &format!("événement : {nature}"));
        }),
    );
    {
        let m = Arc::clone(&moteur);
        std::thread::spawn(move || {
            m.outils().vider_cache();
            m.demarrer();
        });
    }

    let s = Arc::clone(&service);
    if let Err(e) = tube::servir(nom_tube, sid, Arc::new(move |d: &[u8]| s.traiter_message(d))) {
        journal::ecrire("logiciel", &format!("tube impossible ({e}) : arrêt"));
        return 1;
    }
    for e in reception {
        journal::ecrire("logiciel", &format!("effet : {}", nom_effet(&e)));
        if matches!(e, Effet::FileChangee) {
            moteur.reveiller();
        }
    }
    0
}

fn nom_effet(e: &Effet) -> &'static str {
    match e {
        Effet::Ouvrir => "ouvrir",
        Effet::OuvrirNouveauProjet { .. } => "ouvrir_nouveau_projet",
        Effet::CookiesSecours(_) => "cookies_secours",
        Effet::FileChangee => "file_changee",
    }
}
