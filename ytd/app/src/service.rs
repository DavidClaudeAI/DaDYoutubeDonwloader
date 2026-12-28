//! Le service : la mémoire partagée entre le tube, le moteur et la fenêtre, écrite sur disque à chaque changement.

use std::path::PathBuf;
use std::sync::mpsc::Sender;
use std::sync::{Mutex, MutexGuard};

use ytd_coeur::memoire::ErreurLecture;
use ytd_coeur::protocole::{self, Effet};
use ytd_coeur::{Memoire, sources};

use crate::journal;

#[derive(Debug)]
pub struct Service {
    memoire: Mutex<Memoire>,
    chemin: PathBuf,
    effets: Mutex<Sender<Effet>>,
}

pub fn maintenant() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0)
}

impl Service {
    /// Lit la mémoire (ou refuse de démarrer à vide, cadrage §6.4) et remet la file d'aplomb.
    pub fn demarrer(chemin: PathBuf, effets: Sender<Effet>) -> Result<Service, ErreurLecture> {
        let m = Memoire::lire(&chemin)?;
        Ok(Service { memoire: Mutex::new(m), chemin, effets: Mutex::new(effets) })
    }

    fn verrou(&self) -> MutexGuard<'_, Memoire> {
        self.memoire.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Modifie la mémoire puis l'écrit sur disque et régénère les `sources.txt` touchés.
    pub fn modifier<R>(&self, f: impl FnOnce(&mut Memoire) -> R) -> R {
        let mut m = self.verrou();
        let avant: Vec<(String, String)> = m.projets.iter().map(|p| (p.id.clone(), m.sources(&p.id))).collect();
        let r = f(&mut m);
        self.ecrire(&m);
        for p in &m.projets {
            let nouvelles = m.sources(&p.id);
            if avant.iter().any(|(id, s)| id == &p.id && s == &nouvelles) {
                continue;
            }
            let chemin = std::path::Path::new(&p.dossier).join(sources::NOM_FICHIER);
            // Un échec d'écriture des sources ne fait jamais échouer une vidéo (cadrage §6.4).
            if let Err(e) = sources::ecrire_atomique(&chemin, &m.fichier_sources(&p.id)) {
                journal::ecrire("logiciel", &format!("sources.txt du projet {} non écrit ({e})", p.id));
            }
        }
        r
    }

    fn ecrire(&self, m: &Memoire) {
        if let Err(e) = m.ecrire(&self.chemin) {
            journal::ecrire("logiciel", &format!("mémoire non écrite ({e})"));
        }
    }

    pub fn signaler(&self, e: Effet) {
        let _ = self.effets.lock().unwrap_or_else(|p| p.into_inner()).send(e);
    }

    /// Traite un message venu du tube (extension via le relais, ou seconde instance).
    pub fn traiter_message(&self, octets: &[u8]) -> Vec<u8> {
        let t = {
            let mut m = self.verrou();
            protocole::traiter(&mut m, octets, maintenant(), |d| std::fs::create_dir_all(d).map_err(|e| e.to_string()))
        };
        journal::ecrire("logiciel", &t.journal);
        if t.a_ecrire {
            // Passe par `modifier` pour écrire la mémoire et les sources d'un seul geste.
            self.modifier(|_| ());
        }
        for e in t.effets {
            self.signaler(e);
        }
        t.reponse.to_string().into_bytes()
    }
}
