//! Le relais : lancé par Brave (native messaging), il fait passer les messages de l'extension au logiciel par le tube
//! (cadrage §6.1).
//!
//! - premier argument = l'origine attendue, sinon arrêt immédiat ;
//! - ne prend pas le verrou d'instance, ne réveille jamais la fenêtre ;
//! - n'écrit rien d'autre que le protocole sur sa sortie (traces → journal) ;
//! - lance le logiciel seulement sur `lancer`, détaché (hors du job de Brave, essai L0-④), et l'attend 10 s au plus ;
//! - vérifie que le serveur du tube est bien l'exécutable YTD avant de lui transmettre quoi que ce soit.

use std::fs::File;
use std::io::{self, Write};
use std::path::Path;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use serde_json::json;
use ytd_coeur::protocole;

use crate::tube::{self, TRAME_MAX};
use crate::{config, journal, systeme};

/// Ce que Brave peut envoyer au plus (le relais lit puis jette un message plus gros, et répond une erreur).
const ENTREE_MAX: usize = 64 * 1024 * 1024;

fn repondre(sortie: &mut impl Write, v: &serde_json::Value) -> io::Result<()> {
    let mut corps = v.to_string().into_bytes();
    if corps.len() > TRAME_MAX {
        corps = protocole::erreur(v.get("id").and_then(|i| i.as_str()), "reponse_trop_grande", "réponse trop grande")
            .to_string()
            .into_bytes();
    }
    // Le native messaging de Chrome utilise l'ordre natif des octets : petit-boutiste sur Windows.
    sortie.write_all(&(corps.len() as u32).to_le_bytes())?;
    sortie.write_all(&corps)?;
    sortie.flush()
}

/// Lit un message de Brave. `Ok(None)` : Brave a fermé l'entrée. `Err` : flux illisible, on s'arrête.
fn lire_message(entree: &mut impl io::Read) -> io::Result<Option<Result<Vec<u8>, ()>>> {
    let mut t = [0u8; 4];
    match entree.read_exact(&mut t) {
        Ok(()) => {}
        Err(e) if e.kind() == io::ErrorKind::UnexpectedEof => return Ok(None),
        Err(e) => return Err(e),
    }
    let n = u32::from_le_bytes(t) as usize;
    if n > ENTREE_MAX {
        return Err(io::Error::new(io::ErrorKind::InvalidData, "message de Brave hors limites"));
    }
    if n > TRAME_MAX {
        io::copy(&mut io::Read::take(&mut *entree, n as u64), &mut io::sink())?;
        return Ok(Some(Err(())));
    }
    let mut corps = vec![0u8; n];
    entree.read_exact(&mut corps)?;
    Ok(Some(Ok(corps)))
}

/// Connexion au logiciel, après vérification que c'est bien lui qui sert le tube : propriétaire = notre SID, et
/// exécutable serveur = le nôtre. Rien n'écoute → « fermé » ; tout autre refus → « injoignable » (rien n'est transmis
/// ni lancé).
pub fn connecter(nom_tube: &str, exe: &Path, sid: &str) -> Result<File, &'static str> {
    let t = match tube::se_connecter(nom_tube) {
        Ok(t) => t,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Err("logiciel_ferme"),
        Err(e) => {
            journal::ecrire("relais", &format!("tube injoignable ({e})"));
            return Err("logiciel_injoignable");
        }
    };
    match systeme::proprietaire_du_tube(&t) {
        Ok(p) if p == sid => {}
        Ok(_) => {
            journal::ecrire("relais", "tube appartenant à un autre compte : refus");
            return Err("logiciel_injoignable");
        }
        Err(e) => {
            journal::ecrire("relais", &format!("propriétaire du tube invérifiable ({e}) : refus"));
            return Err("logiciel_injoignable");
        }
    }
    match systeme::chemin_serveur_du_tube(&t) {
        Ok(serveur) if systeme::meme_executable(&serveur, exe) => Ok(t),
        Ok(serveur) => {
            journal::ecrire("relais", &format!("tube servi par un autre programme ({}) : refus", serveur.display()));
            Err("logiciel_injoignable")
        }
        Err(e) => {
            journal::ecrire("relais", &format!("serveur du tube invérifiable ({e}) : refus"));
            Err("logiciel_injoignable")
        }
    }
}

/// Lance le logiciel détaché de Brave : entrées/sorties nulles, hors du job (sinon il mourrait avec Brave).
fn lancer_logiciel(exe: &Path) -> io::Result<()> {
    use std::os::windows::process::CommandExt;
    const DETACHED_PROCESS: u32 = 0x0000_0008;
    const CREATE_NEW_PROCESS_GROUP: u32 = 0x0000_0200;
    const CREATE_BREAKAWAY_FROM_JOB: u32 = 0x0100_0000;
    let lancer = |flags| {
        Command::new(exe)
            .arg("--demarrage")
            // Pas le dossier courant de Brave.
            .current_dir(exe.parent().unwrap_or(Path::new(r"C:\")))
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .creation_flags(flags)
            .spawn()
    };
    match lancer(DETACHED_PROCESS | CREATE_NEW_PROCESS_GROUP | CREATE_BREAKAWAY_FROM_JOB) {
        Ok(_) => Ok(()),
        Err(e) => {
            journal::ecrire("relais", &format!("sortie du job refusée ({e}) : lancement sans"));
            lancer(DETACHED_PROCESS | CREATE_NEW_PROCESS_GROUP).map(|_| ())
        }
    }
}

/// Transmet une demande au logiciel et rend sa réponse. En cas d'échec, la connexion est oubliée.
fn transmettre(connexion: &mut Option<File>, demande: &[u8]) -> Option<Vec<u8>> {
    let t = connexion.as_mut()?;
    let r = tube::ecrire_trame(t, demande).and_then(|()| tube::lire_trame(t));
    match r {
        Ok(Some(reponse)) => Some(reponse),
        _ => {
            *connexion = None;
            None
        }
    }
}

pub fn executer(args: &[String]) -> i32 {
    let origine = args.first().map(String::as_str).unwrap_or("");
    if origine != config::origine_attendue() {
        journal::ecrire("relais", "origine inattendue : arrêt");
        return 1;
    }
    let (Ok(exe), Ok(sid)) = (std::env::current_exe(), systeme::sid_utilisateur()) else {
        journal::ecrire("relais", "exécutable ou SID introuvable : arrêt");
        return 1;
    };
    let nom_tube = config::nom_tube(&sid);
    systeme::entrees_sorties_non_heritables();
    journal::ecrire("relais", "départ");
    let mut entree = io::stdin().lock();
    let mut sortie = io::stdout().lock();
    let mut connexion: Option<File> = None;
    loop {
        let message = match lire_message(&mut entree) {
            Ok(Some(m)) => m,
            Ok(None) => {
                journal::ecrire("relais", "fin : Brave a fermé la liaison");
                return 0;
            }
            Err(e) => {
                journal::ecrire("relais", &format!("fin : flux illisible ({e})"));
                return 1;
            }
        };
        let Ok(demande) = message else {
            let _ = repondre(&mut sortie, &protocole::erreur(None, "message_invalide", "message trop gros"));
            continue;
        };
        // Le relais valide comme le logiciel : un message invalide est refusé ici, sans rien lancer (G2, G15 ;
        // revue n° 1, constat 8).
        // « Ouvrir » et « Autre dossier… » montrent une fenêtre : le relais (lancé par Brave, qui est au premier plan)
        // cède au logiciel le droit de passer devant, sinon Windows la laisse derrière Brave (banc du 28/12).
        let (id, est_lancer, premier_plan) = match protocole::lire(&demande) {
            Ok((id, d)) => (
                Some(id),
                matches!(d, protocole::Demande::Lancer),
                matches!(d, protocole::Demande::Ouvrir | protocole::Demande::CreerProjetAutreDossier { .. }),
            ),
            Err(r) => {
                if repondre(&mut sortie, &protocole::erreur(r.id.as_deref(), r.code, &r.message)).is_err() {
                    return 0;
                }
                continue;
            }
        };

        // Pourquoi on n'a pas de réponse : rien n'écoute (« fermé »), ou un autre programme sert le tube
        // (« injoignable » : on ne lui transmet rien et on ne lance rien).
        let mut raison = "logiciel_ferme";
        let tenter = |connexion: &mut Option<File>, raison: &mut &'static str| {
            if connexion.is_none() {
                match connecter(&nom_tube, &exe, &sid) {
                    Ok(t) => *connexion = Some(t),
                    Err(r) => {
                        if r == "logiciel_injoignable" {
                            *raison = r;
                        }
                    }
                }
            }
            if premier_plan && let Some(t) = connexion.as_ref() {
                systeme::ceder_premier_plan(t);
            }
            transmettre(connexion, &demande)
        };
        let mut reponse = tenter(&mut connexion, &mut raison);
        if reponse.is_none() {
            // Une seconde chance : le logiciel a pu redémarrer depuis la dernière demande.
            reponse = tenter(&mut connexion, &mut raison);
        }
        if reponse.is_none() && est_lancer && raison == "logiciel_ferme" {
            let _ = repondre(&mut sortie, &protocole::reponse(id.as_deref(), "demarrage_en_cours", json!({})));
            if let Err(e) = lancer_logiciel(&exe) {
                journal::ecrire("relais", &format!("lancement impossible ({e})"));
            }
            let debut = Instant::now();
            while reponse.is_none() && raison == "logiciel_ferme" && debut.elapsed() < Duration::from_secs(10) {
                std::thread::sleep(Duration::from_millis(200));
                reponse = tenter(&mut connexion, &mut raison);
            }
            if reponse.is_none() {
                journal::ecrire("relais", "logiciel injoignable 10 s après le lancement");
                let _ = repondre(&mut sortie, &protocole::reponse(id.as_deref(), "logiciel_injoignable", json!({})));
                continue;
            }
        }
        let ecrit = match reponse {
            Some(r) => match serde_json::from_slice::<serde_json::Value>(&r) {
                Ok(v) => repondre(&mut sortie, &v),
                Err(_) => repondre(&mut sortie, &protocole::erreur(id.as_deref(), "message_invalide", "réponse illisible")),
            },
            None => repondre(&mut sortie, &protocole::reponse(id.as_deref(), raison, json!({}))),
        };
        if ecrit.is_err() {
            journal::ecrire("relais", "fin : sortie vers Brave fermée");
            return 0;
        }
    }
}
