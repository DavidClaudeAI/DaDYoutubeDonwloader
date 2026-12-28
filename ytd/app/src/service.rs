//! Le service : la mémoire partagée entre le tube, le moteur et la fenêtre, écrite sur disque à chaque changement.

use std::path::PathBuf;
use std::sync::mpsc::Sender;
use std::sync::{Mutex, MutexGuard};

use ytd_coeur::memoire::ErreurLecture;
use ytd_coeur::cookies::Cookie;
use ytd_coeur::protocole::{self, Effet};
use ytd_coeur::{Memoire, sources};

use crate::journal;

/// Garde les cookies du compte de secours (chiffrement DPAPI en production, simulé dans les tests).
pub type GarderCookies = Box<dyn Fn(&[Cookie]) -> std::io::Result<()> + Send + Sync>;

/// Un `sources.txt` à réécrire.
struct Sources {
    projet: String,
    chemin: PathBuf,
    contenu: String,
    attendu: Option<String>,
}

pub struct Service {
    memoire: Mutex<Memoire>,
    chemin: PathBuf,
    effets: Mutex<Sender<Effet>>,
    garder_cookies: GarderCookies,
}

impl std::fmt::Debug for Service {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Service").field("chemin", &self.chemin).finish_non_exhaustive()
    }
}

pub fn maintenant() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0)
}

impl Service {
    /// Lit la mémoire (ou refuse de démarrer à vide, cadrage §6.4) et remet la file d'aplomb.
    pub fn demarrer(chemin: PathBuf, effets: Sender<Effet>, garder_cookies: GarderCookies) -> Result<Service, ErreurLecture> {
        let m = Memoire::lire(&chemin)?;
        Ok(Service { memoire: Mutex::new(m), chemin, effets: Mutex::new(effets), garder_cookies })
    }

    fn verrou(&self) -> MutexGuard<'_, Memoire> {
        self.memoire.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Lecture seule de la mémoire.
    pub fn lire<R>(&self, f: impl FnOnce(&Memoire) -> R) -> R {
        f(&self.verrou())
    }

    /// Avancement d'une étape : en mémoire seulement (pas d'écriture sur disque à chaque pourcent).
    pub fn progression(&self, cle: u64, p: f32) {
        self.verrou().progression(cle, p);
    }

    /// Modifie la mémoire puis l'écrit sur disque et régénère les `sources.txt` touchés. Un échec d'écriture est
    /// journalisé : le moteur continue, la mémoire vive fait foi jusqu'à la prochaine écriture réussie.
    /// Comme `modifier`, pour un geste dont le succès est annoncé à David (projet créé…) : si la mémoire ne peut pas être
    /// écrite, elle revient à l'état d'avant et l'erreur est rendue — jamais de succès annoncé sans être acquis
    /// (relecture du 28/12).
    pub fn modifier_ou_annuler<R, E: std::fmt::Display>(&self, f: impl FnOnce(&mut Memoire) -> Result<R, E>) -> Result<R, String> {
        let (r, a_ecrire) = {
            let mut m = self.verrou();
            let avant = m.clone();
            let r = f(&mut m).map_err(|e| e.to_string())?;
            if let Err(e) = m.ecrire(&self.chemin) {
                journal::ecrire("logiciel", &format!("mémoire non écrite ({e})"));
                *m = avant;
                return Err("YouTube Downloader n'a pas pu enregistrer : réessaie.".into());
            }
            (r, Self::sources_changees(&avant, &m))
        };
        Self::ecrire_sources(a_ecrire);
        Ok(r)
    }

    pub fn modifier<R>(&self, f: impl FnOnce(&mut Memoire) -> R) -> R {
        let (r, a_ecrire) = {
            let mut m = self.verrou();
            let avant = m.clone();
            let r = f(&mut m);
            if let Err(e) = m.ecrire(&self.chemin) {
                journal::ecrire("logiciel", &format!("mémoire non écrite ({e})"));
            }
            (r, Self::sources_changees(&avant, &m))
        };
        // Hors du verrou : un disque de projet endormi ne bloque pas l'extension (revue n° 2).
        Self::ecrire_sources(a_ecrire);
        r
    }

    /// Les `sources.txt` dont la liste a changé : (projet, chemin, contenu).
    /// Les `sources.txt` à réécrire : (projet, chemin, contenu, ce que YTD y avait mis avant). Un projet tout neuf sans
    /// vidéo rangée n'écrit rien (relecture de la PR : un fichier déjà dans le dossier n'est pas touché pour rien).
    fn sources_changees(avant: &Memoire, apres: &Memoire) -> Vec<Sources> {
        apres
            .projets
            .iter()
            .filter(|p| match avant.projet(&p.id) {
                None => !apres.sources(&p.id).is_empty(),
                Some(_) => avant.sources(&p.id) != apres.sources(&p.id),
            })
            .map(|p| Sources {
                projet: p.id.clone(),
                chemin: std::path::Path::new(&p.dossier).join(sources::NOM_FICHIER),
                contenu: apres.fichier_sources(&p.id),
                attendu: avant.projet(&p.id).map(|_| avant.fichier_sources(&p.id)),
            })
            .collect()
    }

    /// Un échec ne fait jamais échouer une vidéo (cadrage §6.4). Un fichier que YTD n'a pas écrit tel quel est gardé à
    /// côté, jamais écrasé.
    fn ecrire_sources(liste: Vec<Sources>) {
        for Sources { projet: id, chemin, contenu, attendu } in liste {
            match sources::garder_l_ancien(&chemin, attendu.as_deref()) {
                Ok(Some(garde)) => journal::ecrire("logiciel", &format!("sources.txt du projet {id} : ancien fichier gardé sous {}", garde.display())),
                Ok(None) => {}
                Err(e) => {
                    journal::ecrire("logiciel", &format!("sources.txt du projet {id} non écrit : ancien fichier impossible à garder ({e})"));
                    continue;
                }
            }
            if let Err(e) = sources::ecrire_atomique(&chemin, &contenu) {
                journal::ecrire("logiciel", &format!("sources.txt du projet {id} non écrit ({e})"));
            }
        }
    }

    pub fn signaler(&self, e: Effet) {
        let _ = self.effets.lock().unwrap_or_else(|p| p.into_inner()).send(e);
    }

    /// Traite un message venu du tube (extension via le relais, ou seconde instance).
    ///
    /// Un succès n'est annoncé qu'une fois acquis : la mémoire est écrite (et les cookies du compte de secours
    /// chiffrés) **avant** la réponse ; en cas d'échec, la mémoire revient à l'état d'avant et l'extension reçoit une
    /// erreur claire (revue n° 1, constat 1).
    pub fn traiter_message(&self, octets: &[u8]) -> Vec<u8> {
        let (reponse, effets, sources_a_ecrire) = {
            let mut m = self.verrou();
            let avant = m.clone();
            let mut t = protocole::traiter(&mut m, octets, maintenant(), |d| {
                std::fs::create_dir_all(d).map_err(|e| e.to_string())
            });
            journal::ecrire("logiciel", &t.journal);
            let id = t.reponse.get("id").and_then(|i| i.as_str()).map(str::to_string);
            let mut echec: Option<(&str, String)> = None;
            if let Some(Effet::CookiesSecours(liste)) = t.effets.iter().find(|e| matches!(e, Effet::CookiesSecours(_)))
                && let Err(e) = (self.garder_cookies)(liste)
            {
                echec = Some(("cookies_non_gardes", format!("cookies du compte de secours non gardés ({e})")));
            }
            if echec.is_none()
                && t.a_ecrire
                && let Err(e) = m.ecrire(&self.chemin)
            {
                echec = Some(("memoire_non_ecrite", format!("mémoire non écrite ({e})")));
            }
            if let Some((code, detail)) = echec {
                journal::ecrire("logiciel", &detail);
                *m = avant;
                t.reponse = protocole::erreur(id.as_deref(), code, "YouTube Downloader n'a pas pu enregistrer : réessaie.");
                t.effets.clear();
                (t.reponse, t.effets, Vec::new())
            } else {
                let a = if t.a_ecrire { Self::sources_changees(&avant, &m) } else { Vec::new() };
                (t.reponse, t.effets, a)
            }
        };
        Self::ecrire_sources(sources_a_ecrire);
        for e in effets {
            if !matches!(e, Effet::CookiesSecours(_)) {
                self.signaler(e);
            }
        }
        reponse.to_string().into_bytes()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{Value, json};

    fn temp(nom: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("ytd-service-{}-{nom}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).expect("temp");
        d
    }

    fn service(chemin: PathBuf, garder: GarderCookies) -> Service {
        let (envoi, _r) = std::sync::mpsc::channel();
        std::mem::forget(_r);
        let s = Service::demarrer(chemin, envoi, garder).expect("service");
        s.verrou().reglages.dossier_montages = Some(std::env::temp_dir().to_string_lossy().into_owned());
        s
    }

    fn envoyer(s: &Service, v: Value) -> Value {
        serde_json::from_slice(&s.traiter_message(v.to_string().as_bytes())).expect("json")
    }

    /// Revue n° 1, constat 1 : mémoire impossible à écrire → erreur, rien de changé, rien d'annoncé.
    #[test]
    fn succes_jamais_annonce_si_la_memoire_n_est_pas_ecrite() {
        let d = temp("memoire");
        // Un dossier à la place du fichier temporaire : l'écriture échoue à coup sûr.
        std::fs::create_dir_all(d.join("etat.json.tmp")).expect("piège");
        let s = service(d.join("etat.json"), Box::new(|_| Ok(())));
        s.verrou().creer_projet("P", Some(r"C:\Projets\P"), 0, |_| Ok(())).expect("projet");
        let r = envoyer(&s, json!({"v":1,"id":"a","type":"ajouter","videoId":"dQw4w9WgXcQ","projetId":"p1"}));
        assert_eq!(r["code"], "memoire_non_ecrite");
        assert!(s.lire(|m| m.lignes.is_empty()), "la mémoire est revenue à l'état d'avant");
        assert!(s.lire(|m| m.reponse_gardee("a").is_none()), "aucune réponse gardée pour un échec");
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn cookies_non_gardes_rien_n_est_annonce() {
        let d = temp("cookies");
        let s = service(d.join("etat.json"), Box::new(|_| Err(std::io::Error::other("DPAPI indisponible"))));
        let c = json!({"domain": ".youtube.com", "name": "SID", "value": "x", "path": "/",
                       "secure": true, "httpOnly": true, "hostOnly": false});
        let r = envoyer(&s, json!({"v":1,"id":"k","type":"cookies_secours","liste":[c]}));
        assert_eq!(r["code"], "cookies_non_gardes");
        assert!(s.lire(|m| m.secours_connecte_le.is_none()));
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn modifier_ou_annuler_revient_en_arriere() {
        let d = temp("annuler");
        std::fs::create_dir_all(d.join("etat.json.tmp")).expect("piège");
        let s = service(d.join("etat.json"), Box::new(|_| Ok(())));
        let r = s.modifier_ou_annuler(|m| m.creer_projet("P", Some(r"C:\Projets\P"), 0, |_| Ok(())));
        assert!(r.is_err(), "écriture impossible : erreur rendue");
        assert!(s.lire(|m| m.projets.is_empty()), "et la mémoire est revenue à l'état d'avant");
        let _ = std::fs::remove_dir_all(&d);
    }

    /// Relecture de la PR : créer un projet sur un dossier qui a déjà un sources.txt ne l'écrase pas.
    #[test]
    fn projet_neuf_ne_touche_pas_un_sources_existant() {
        let d = temp("sources-existant");
        let projet = d.join("Montage");
        std::fs::create_dir_all(&projet).expect("dossier");
        std::fs::write(projet.join("sources.txt"), "liste d'avant").expect("ancien");
        let s = service(d.join("etat.json"), Box::new(|_| Ok(())));
        let dossier = projet.to_string_lossy().into_owned();
        s.modifier_ou_annuler(|m| m.creer_projet("Montage", Some(&dossier), 0, |_| Ok(()))).expect("créé");
        assert_eq!(std::fs::read_to_string(projet.join("sources.txt")).expect("lu"), "liste d'avant");
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn succes_quand_tout_est_ecrit() {
        let d = temp("ok");
        let s = service(d.join("etat.json"), Box::new(|_| Ok(())));
        s.verrou().creer_projet("P", Some(r"C:\Projets\P"), 0, |_| Ok(())).expect("projet");
        let r = envoyer(&s, json!({"v":1,"id":"a","type":"ajouter","videoId":"dQw4w9WgXcQ","projetId":"p1"}));
        assert_eq!(r["type"], "ajoutee");
        assert!(std::fs::read_to_string(d.join("etat.json")).expect("écrit").contains("dQw4w9WgXcQ"));
        let _ = std::fs::remove_dir_all(&d);
    }
}
