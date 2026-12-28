//! YouTube Downloader (YTD) — le logiciel Windows. Référence : `docs/CADRAGE-GESTIONNAIRE-FILE.md`.
//!
//! Modes, selon les arguments :
//! - `chrome-extension://…/` (lancé par Brave) : **relais** native messaging ;
//! - `--demarrage` : logiciel principal sans ouvrir la fenêtre (lancement avec Windows, ou par le relais) ;
//! - rien : logiciel principal, fenêtre ouverte ; si une instance tourne déjà, elle est réveillée.

#![cfg_attr(not(test), windows_subsystem = "windows")]

mod config;
mod journal;
mod relais;
mod secours;
mod service;
mod systeme;
mod tube;

use std::sync::{Arc, mpsc};

use serde_json::json;
use ytd_coeur::protocole::{self, Effet};

fn main() {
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
        let demande = json!({"v": protocole::VERSION, "id": format!("instance-{}", std::process::id()), "type": "ouvrir"});
        let _ = tube::ecrire_trame(&mut t, demande.to_string().as_bytes());
        let _ = tube::lire_trame(&mut t);
    }
}

fn logiciel(au_demarrage: bool) -> i32 {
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
    let service = match service::Service::demarrer(config::chemin_memoire(), envoi) {
        Ok(s) => Arc::new(s),
        Err(e) => {
            journal::ecrire("logiciel", &format!("démarrage refusé : {e}"));
            return 2;
        }
    };
    service.modifier(|m| m.apres_redemarrage(service::maintenant(), |_| false));

    let s = Arc::clone(&service);
    if let Err(e) = tube::servir(nom_tube, sid, Arc::new(move |d: &[u8]| s.traiter_message(d))) {
        journal::ecrire("logiciel", &format!("tube impossible ({e}) : arrêt"));
        return 1;
    }
    for e in reception {
        journal::ecrire("logiciel", &format!("effet : {}", nom_effet(&e)));
        if let Effet::CookiesSecours(liste) = &e
            && let Err(err) = secours::garder(liste)
        {
            journal::ecrire("logiciel", &format!("cookies du compte de secours non gardés ({err})"));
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
