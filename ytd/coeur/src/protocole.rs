//! Le contrat entre l'extension et le logiciel (cadrage §6.2), version 1.
//!
//! Chaque message porte `v` (version), `id` (identifiant de demande choisi par l'extension) et `type`. Le logiciel
//! valide tout : champ inconnu refusé (G14 : aucun chemin ne vient jamais de l'extension), version inconnue refusée
//! avec un code clair (G15), demande rejouée (même `id`) jamais traitée deux fois (G16). Le journal ne reçoit que le
//! type et l'`id`, jamais le contenu.

use std::path::Path;

use serde_json::{Map, Value, json};

use crate::cookies::{self, Cookie};
use crate::file::Ajout;
use crate::memoire::{Etape, Memoire};
use crate::refus::Refus;
use crate::video_id::VideoId;

pub const VERSION: u64 = 1;

/// Une demande validée.
#[derive(Debug, Clone, PartialEq)]
pub enum Demande {
    Etat { video: Option<VideoId> },
    /// `passage` : seulement un morceau de la vidéo (marques Début / Fin de la page YouTube) ; absent = entière.
    Ajouter { video: VideoId, projet: String, forcer: bool, passage: Option<crate::Passage> },
    CreerProjet { nom: String, video: Option<VideoId> },
    CreerProjetAutreDossier { nom: String, video: Option<VideoId> },
    ChoisirActif { projet: String },
    Ouvrir,
    Lancer,
    /// `jeton` : présent quand l'extension envoie d'elle-même (reconnexion lancée par le logiciel), absent quand David
    /// a cliqué « J'ai fini » dans le popup.
    CookiesSecours { liste: Vec<Cookie>, jeton: Option<String> },
}

impl Demande {
    pub fn nom(&self) -> &'static str {
        match self {
            Demande::Etat { .. } => "etat",
            Demande::Ajouter { .. } => "ajouter",
            Demande::CreerProjet { .. } => "creer_projet",
            Demande::CreerProjetAutreDossier { .. } => "creer_projet_autre_dossier",
            Demande::ChoisirActif { .. } => "choisir_actif",
            Demande::Ouvrir => "ouvrir",
            Demande::Lancer => "lancer",
            Demande::CookiesSecours { .. } => "cookies_secours",
        }
    }

    /// Une demande qui change la mémoire : sa réponse est gardée pour l'idempotence. `ouvrir` et
    /// `creer_projet_autre_dossier` n'ont que des effets sur la fenêtre : jamais gardées, sinon une seconde ouverture
    /// pourrait être avalée comme « déjà traitée » (revue n° 1, constat 5).
    fn modifie(&self) -> bool {
        !matches!(self, Demande::Etat { .. } | Demande::Lancer | Demande::Ouvrir | Demande::CreerProjetAutreDossier { .. })
    }
}

/// Un message refusé avant tout traitement.
#[derive(Debug, Clone, PartialEq)]
pub struct Rejet {
    pub id: Option<String>,
    pub code: &'static str,
    pub message: String,
}

fn id_valide(id: &str) -> bool {
    !id.is_empty() && id.len() <= 64 && id.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
}

/// Lit l'identifiant d'un message brut, pour qu'une réponse fabriquée ailleurs (le relais) puisse le reprendre.
pub fn id_de(octets: &[u8]) -> Option<String> {
    let v: Value = serde_json::from_slice(octets).ok()?;
    v.get("id").and_then(Value::as_str).filter(|i| id_valide(i)).map(str::to_string)
}

/// Lit et valide un message de l'extension.
pub fn lire(octets: &[u8]) -> Result<(String, Demande), Rejet> {
    let rejet = |id: Option<&str>, code, message: &str| Rejet { id: id.map(str::to_string), code, message: message.into() };
    let v: Value = serde_json::from_slice(octets).map_err(|_| rejet(None, "message_invalide", "JSON illisible"))?;
    let o = v.as_object().ok_or_else(|| rejet(None, "message_invalide", "objet attendu"))?;
    let id = o.get("id").and_then(Value::as_str).filter(|i| id_valide(i));
    let Some(id) = id else { return Err(rejet(None, "message_invalide", "identifiant de demande absent ou invalide")) };
    match o.get("v").and_then(Value::as_u64) {
        Some(VERSION) => {}
        Some(_) => return Err(rejet(Some(id), "version", "version du protocole inconnue : mets à jour l'extension ou le logiciel")),
        None => return Err(rejet(Some(id), "message_invalide", "version absente")),
    }
    let type_ = o.get("type").and_then(Value::as_str).ok_or_else(|| rejet(Some(id), "message_invalide", "type absent"))?;
    let champs = |permis: &[&str]| -> Result<(), Rejet> {
        match o.keys().find(|k| !["v", "id", "type"].contains(&k.as_str()) && !permis.contains(&k.as_str())) {
            Some(k) => {
                // Nom tronqué : une clé géante ne doit pas produire une réponse géante.
                let court: String = k.chars().take(40).collect();
                Err(rejet(Some(id), "message_invalide", &format!("champ inconnu « {court} »")))
            }
            None => Ok(()),
        }
    };
    let video = |obligatoire: bool| -> Result<Option<VideoId>, Rejet> {
        match o.get("videoId") {
            None | Some(Value::Null) if !obligatoire => Ok(None),
            Some(Value::String(s)) => {
                VideoId::nouveau(s).map(Some).ok_or_else(|| rejet(Some(id), "video_invalide", "identifiant de vidéo invalide"))
            }
            _ => Err(rejet(Some(id), "video_invalide", "identifiant de vidéo absent ou invalide")),
        }
    };
    let texte = |k: &str| -> Result<String, Rejet> {
        o.get(k)
            .and_then(Value::as_str)
            .filter(|s| s.len() <= 512)
            .map(str::to_string)
            .ok_or_else(|| rejet(Some(id), "message_invalide", &format!("champ « {k} » absent ou invalide")))
    };
    let demande = match type_ {
        "etat" => {
            champs(&["videoId"])?;
            Demande::Etat { video: video(false)? }
        }
        "ajouter" => {
            champs(&["videoId", "projetId", "forcer", "debut", "fin"])?;
            let forcer = match o.get("forcer") {
                None => false,
                Some(Value::Bool(b)) => *b,
                Some(_) => return Err(rejet(Some(id), "message_invalide", "champ « forcer » invalide")),
            };
            // Marques en secondes entières (l'extension arrondit) ; tout autre nombre est refusé.
            let marque = |k: &str| -> Result<Option<u32>, Rejet> {
                match o.get(k) {
                    None | Some(Value::Null) => Ok(None),
                    Some(v) => v
                        .as_u64()
                        .and_then(|n| u32::try_from(n).ok())
                        .map(Some)
                        .ok_or_else(|| rejet(Some(id), "passage_invalide", &format!("marque « {k} » invalide"))),
                }
            };
            let passage = crate::Passage::nouveau(marque("debut")?, marque("fin")?)
                .map_err(|e| rejet(Some(id), "passage_invalide", e))?;
            Demande::Ajouter { video: video(true)?.expect("obligatoire"), projet: texte("projetId")?, forcer, passage }
        }
        "creer_projet" => {
            champs(&["nom", "videoId"])?;
            Demande::CreerProjet { nom: texte("nom")?, video: video(false)? }
        }
        "creer_projet_autre_dossier" => {
            champs(&["nom", "videoId"])?;
            Demande::CreerProjetAutreDossier { nom: texte("nom")?, video: video(false)? }
        }
        "choisir_actif" => {
            champs(&["projetId"])?;
            Demande::ChoisirActif { projet: texte("projetId")? }
        }
        "ouvrir" => {
            champs(&[])?;
            Demande::Ouvrir
        }
        "lancer" => {
            champs(&[])?;
            Demande::Lancer
        }
        "cookies_secours" => {
            champs(&["liste", "jeton"])?;
            let liste = cookies::valider(o.get("liste").unwrap_or(&Value::Null))
                .map_err(|e| rejet(Some(id), e.code(), "cookies refusés"))?;
            let jeton = match o.get("jeton") {
                None => None,
                Some(Value::String(j)) if jeton_valide(j) => Some(j.clone()),
                Some(_) => return Err(rejet(Some(id), "message_invalide", "jeton invalide")),
            };
            Demande::CookiesSecours { liste, jeton }
        }
        _ => return Err(rejet(Some(id), "type_inconnu", "type de message inconnu")),
    };
    Ok((id.to_string(), demande))
}

/// Le code de reconnexion : 32 chiffres hexadécimaux minuscules (128 bits tirés par le logiciel).
pub fn jeton_valide(j: &str) -> bool {
    j.len() == 32 && j.bytes().all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

/// Une réponse : `{v, id, type, …champs}`.
pub fn reponse(id: Option<&str>, type_: &str, champs: Value) -> Value {
    let mut o = Map::new();
    o.insert("v".into(), json!(VERSION));
    if let Some(id) = id {
        o.insert("id".into(), json!(id));
    }
    o.insert("type".into(), json!(type_));
    if let Value::Object(c) = champs {
        o.extend(c);
    }
    Value::Object(o)
}

pub fn erreur(id: Option<&str>, code: &str, message: &str) -> Value {
    reponse(id, "erreur", json!({"code": code, "message": message}))
}

/// Ce que le logiciel doit faire après une demande, hors de la mémoire.
#[derive(Debug, Clone, PartialEq)]
pub enum Effet {
    /// Montrer la fenêtre principale.
    Ouvrir,
    /// « Autre dossier… » du popup : ouvrir seulement la fenêtre Windows de choix de dossier, puis créer le projet
    /// (nom déjà vérifié), le rendre actif et y ajouter la vidéo (banc du 28/12).
    CreerProjetAutreDossier { nom: String, video: Option<VideoId> },
    /// Chiffrer et garder les cookies du compte de secours.
    CookiesSecours(Vec<Cookie>),
    /// La file a changé : démarrer ce qui peut l'être.
    FileChangee,
    /// Une vidéo vient d'entrer dans la file (toast « ajoutée », banc du 28/12) : le projet (identifiant et nom) et son
    /// rang dans la file d'attente.
    VideoAjoutee { projet_id: String, projet: String, position: usize },
}

#[derive(Debug, Clone, PartialEq)]
pub struct Traitement {
    pub reponse: Value,
    pub effets: Vec<Effet>,
    /// La mémoire a changé et doit être écrite.
    pub a_ecrire: bool,
    /// Ce qui va au journal : type et `id`, jamais le contenu.
    pub journal: String,
}

fn nom_projet(m: &Memoire, id: &str) -> String {
    m.projet(id).map(|p| p.nom.clone()).unwrap_or_default()
}

fn refus(id: &str, r: &Refus) -> Value {
    erreur(Some(id), r.code(), &r.to_string())
}

/// La réponse à `etat` (aussi celle de `lancer` quand le logiciel tourne déjà).
pub fn etat(m: &Memoire, id: Option<&str>, video: Option<&VideoId>) -> Value {
    let projets: Vec<Value> = m
        .projets
        .iter()
        .map(|p| {
            let lignes = m.lignes.iter().filter(|l| l.projet == p.id);
            let en_cours = lignes.clone().filter(|l| l.etape.dans_la_file()).count();
            let erreurs = lignes.filter(|l| l.etape == Etape::Erreur).count();
            // Le dossier part du logiciel vers l'extension (pour l'afficher) ; aucun chemin ne fait le chemin inverse (G14).
            json!({"id": p.id, "nom": p.nom, "dossier": p.dossier, "termine": p.termine, "en_cours": en_cours, "erreurs": erreurs})
        })
        .collect();
    let situation = video.and_then(|v| {
        let candidates = m.lignes.iter().filter(|l| &l.video == v && l.etape != Etape::Annulee);
        let dans_actif = candidates.clone().rfind(|l| Some(&l.projet) == m.actif.as_ref());
        dans_actif.or_else(|| candidates.clone().next_back()).map(|l| {
            json!({"projetId": l.projet, "etat": l.etape.texte(), "date": l.rangee_le.unwrap_or(l.ajoutee_le)})
        })
    });
    reponse(
        id,
        "etat",
        json!({"protocole": VERSION, "projets": projets, "actif": m.actif,
               "montages": m.reglages.dossier_montages,
               "secours_connecte_le": m.secours_connecte_le, "video": situation}),
    )
}

/// Traite un message brut de l'extension. `creer_dossier` fabrique le dossier d'un projet créé depuis le popup.
pub fn traiter(
    m: &mut Memoire,
    octets: &[u8],
    maintenant: u64,
    creer_dossier: impl FnOnce(&Path) -> Result<(), String>,
) -> Traitement {
    let (id, demande) = match lire(octets) {
        Ok(x) => x,
        Err(r) => {
            return Traitement {
                journal: format!("message refusé ({}) id {}", r.code, r.id.as_deref().unwrap_or("?")),
                reponse: erreur(r.id.as_deref(), r.code, &r.message),
                effets: Vec::new(),
                a_ecrire: false,
            };
        }
    };
    let journal = format!("{} id {id}", demande.nom());
    // Clé de rejeu = type + id : deux demandes de types différents ne se confondent jamais.
    let cle_rejeu = format!("{}:{id}", demande.nom());
    if demande.modifie()
        && let Some(r) = m.reponse_gardee(&cle_rejeu)
    {
        return Traitement { reponse: r.clone(), effets: Vec::new(), a_ecrire: false, journal: format!("{journal} (rejouée)") };
    }
    let mut effets = Vec::new();
    let reponse = match &demande {
        Demande::Etat { video } => etat(m, Some(&id), video.as_ref()),
        Demande::Lancer => etat(m, Some(&id), None),
        Demande::Ajouter { video, projet, forcer, passage } => match m.ajouter_passage(video.clone(), *passage, projet, *forcer, maintenant) {
            Ok(Ajout::Ajoutee { position, .. }) => {
                effets.push(Effet::FileChangee);
                effets.push(Effet::VideoAjoutee { projet_id: projet.clone(), projet: nom_projet(m, projet), position });
                // `toast` : YTD l'annonce lui-même ; sinon (notifications coupées) la page YouTube garde sa confirmation.
                reponse(Some(&id), "ajoutee", json!({"position": position, "projetId": projet, "toast": m.reglages.notifications}))
            }
            Ok(Ajout::DejaPresente { etape, date }) => {
                reponse(Some(&id), "deja_presente", json!({"etat": etape.texte(), "date": date, "projetId": projet}))
            }
            Err(r) => refus(&id, &r),
        },
        Demande::CreerProjet { nom, video } => match m.creer_projet(nom, None, maintenant, creer_dossier) {
            Ok(projet) => {
                let dossier = m.projet(&projet).map(|p| p.dossier.clone()).unwrap_or_default();
                let position = match video {
                    Some(v) => match m.ajouter(v.clone(), &projet, false, maintenant) {
                        Ok(Ajout::Ajoutee { position, .. }) => Some(position),
                        _ => None,
                    },
                    None => None,
                };
                let ajoutee = position.is_some();
                if let Some(position) = position {
                    effets.push(Effet::FileChangee);
                    effets.push(Effet::VideoAjoutee { projet_id: projet.clone(), projet: nom_projet(m, &projet), position });
                }
                reponse(Some(&id), "projet_cree", json!({"projetId": projet, "dossier": dossier, "video_ajoutee": ajoutee}))
            }
            Err(r) => refus(&id, &r),
        },
        // Le nom est vérifié tout de suite : une erreur s'affiche dans le popup, avant toute fenêtre de choix.
        Demande::CreerProjetAutreDossier { nom, video } => match m.verifier_nom(nom) {
            Ok(nom) => {
                effets.push(Effet::CreerProjetAutreDossier { nom, video: video.clone() });
                reponse(Some(&id), "ok", json!({}))
            }
            Err(r) => refus(&id, &r),
        },
        Demande::ChoisirActif { projet } => match m.choisir_actif(projet) {
            Ok(()) => reponse(Some(&id), "ok", json!({})),
            Err(r) => refus(&id, &r),
        },
        Demande::Ouvrir => {
            effets.push(Effet::Ouvrir);
            reponse(Some(&id), "ok", json!({}))
        }
        Demande::CookiesSecours { liste, jeton } => {
            // Envoi automatique : seulement avec le code de la dernière « Reconnecter », encore valide ; il ne sert
            // qu'une fois.
            if let Some(j) = jeton {
                let bon = m.jeton_secours.as_ref().is_some_and(|(attendu, fin)| attendu == j && maintenant <= *fin);
                if !bon {
                    return Traitement {
                        reponse: erreur(Some(&id), "jeton_refuse", "reconnexion non demandée ou expirée : relance-la depuis YouTube Downloader"),
                        effets,
                        a_ecrire: false,
                        journal,
                    };
                }
                m.jeton_secours = None;
            }
            m.secours_connecte_le = Some(maintenant);
            effets.push(Effet::CookiesSecours(liste.clone()));
            // Dans la même écriture que la connexion : si les cookies ne peuvent pas être gardés, tout est annulé.
            if m.compte_de_secours_revenu() > 0 {
                effets.push(Effet::FileChangee);
            }
            reponse(Some(&id), "ok", json!({"recus_a": maintenant}))
        }
    };
    let a_ecrire = demande.modifie();
    if a_ecrire {
        m.garder_reponse(&cle_rejeu, &reponse);
    }
    Traitement { reponse, effets, a_ecrire, journal }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn memoire() -> Memoire {
        let mut m = Memoire::default();
        m.reglages.dossier_montages = Some(r"D:\Montages".into());
        m
    }

    fn envoyer(m: &mut Memoire, message: Value) -> Traitement {
        traiter(m, message.to_string().as_bytes(), 100, |_| Ok(()))
    }

    fn code(t: &Traitement) -> Option<&str> {
        t.reponse.get("code").and_then(Value::as_str)
    }

    #[test]
    fn g2_messages_invalides_refuses_sans_rien_lancer() {
        let mut m = memoire();
        m.creer_projet("P", None, 0, |_| Ok(())).expect("p");
        for (message, attendu) in [
            (json!({"v":1,"id":"a","type":"ajouter","videoId":"abc;efghijk","projetId":"p1"}), "video_invalide"),
            (json!({"v":1,"id":"a","type":"ajouter","videoId":"abc&efghijk","projetId":"p1"}), "video_invalide"),
            (json!({"v":1,"id":"a","type":"ajouter","videoId":"abc..fghijk","projetId":"p1"}), "video_invalide"),
            (json!({"v":1,"id":"a","type":"ajouter","videoId":"abc\"efghijk","projetId":"p1"}), "video_invalide"),
            (json!({"v":1,"id":"a","type":"ajouter","videoId":"abcdefghij","projetId":"p1"}), "video_invalide"),
            (json!({"v":1,"id":"a","type":"ajouter","videoId":"abcdefghijkl","projetId":"p1"}), "video_invalide"),
            (json!({"v":1,"id":"a","type":"ajouter","projetId":"p1"}), "video_invalide"),
            (json!({"v":1,"id":"a;b","type":"etat"}), "message_invalide"),
            (json!({"v":1,"type":"etat"}), "message_invalide"),
            (json!([1,2,3]), "message_invalide"),
            (json!({"v":1,"id":"a","type":"supprimer_tout"}), "type_inconnu"),
            (json!({"v":1,"id":"a","type":"ajouter","videoId":"dQw4w9WgXcQ","projetId":"p1","forcer":"oui"}), "message_invalide"),
        ] {
            let t = envoyer(&mut m, message.clone());
            assert_eq!(code(&t), Some(attendu), "{message}");
            assert!(t.effets.is_empty());
        }
        assert!(m.lignes.is_empty());
        assert_eq!(traiter(&mut m, b"{ pas du json", 0, |_| Ok(())).reponse["code"], "message_invalide");
    }

    #[test]
    fn g2_un_identifiant_qui_commence_par_un_tiret_est_accepte() {
        let mut m = memoire();
        m.creer_projet("P", None, 0, |_| Ok(())).expect("p");
        let t = envoyer(&mut m, json!({"v":1,"id":"a","type":"ajouter","videoId":"-abcdefghij","projetId":"p1"}));
        assert_eq!(t.reponse["type"], "ajoutee");
        assert_eq!(m.lignes[0].video.url(), "https://www.youtube.com/watch?v=-abcdefghij");
    }

    #[test]
    fn g14_aucun_champ_chemin_ni_champ_inconnu() {
        let mut m = memoire();
        for message in [
            json!({"v":1,"id":"a","type":"creer_projet","nom":"X","dossier":"C:\\Windows"}),
            json!({"v":1,"id":"b","type":"ajouter","videoId":"dQw4w9WgXcQ","projetId":"p1","chemin":"C:\\"}),
            json!({"v":1,"id":"c","type":"etat","sortie":"x"}),
        ] {
            assert_eq!(code(&envoyer(&mut m, message)), Some("message_invalide"));
        }
        assert!(m.projets.is_empty());
    }

    #[test]
    fn g15_version_inconnue_code_clair_avec_l_id() {
        let mut m = memoire();
        let t = envoyer(&mut m, json!({"v":2,"id":"z1","type":"etat"}));
        assert_eq!((code(&t), t.reponse["id"].as_str()), (Some("version"), Some("z1")));
    }

    #[test]
    fn g16_une_demande_rejouee_n_est_traitee_qu_une_fois() {
        let mut m = memoire();
        m.creer_projet("P", None, 0, |_| Ok(())).expect("p");
        let ajout = json!({"v":1,"id":"d-42","type":"ajouter","videoId":"dQw4w9WgXcQ","projetId":"p1","forcer":true});
        let r1 = envoyer(&mut m, ajout.clone());
        let r2 = envoyer(&mut m, ajout);
        assert_eq!(r1.reponse, r2.reponse);
        assert_eq!(m.lignes.len(), 1);
        assert!(r2.effets.is_empty() && !r2.a_ecrire);
    }

    #[test]
    fn g16_survit_a_un_redemarrage() {
        let t = crate::memoire::tests::Temp::nouveau("g16");
        let c = t.0.join("etat.json");
        let mut m = memoire();
        m.creer_projet("P", None, 0, |_| Ok(())).expect("p");
        let ajout = json!({"v":1,"id":"d-7","type":"ajouter","videoId":"dQw4w9WgXcQ","projetId":"p1","forcer":true});
        envoyer(&mut m, ajout.clone());
        m.ecrire(&c).expect("écrit");
        let mut m2 = Memoire::lire(&c).expect("relue");
        envoyer(&mut m2, ajout);
        assert_eq!(m2.lignes.len(), 1);
    }

    #[test]
    fn ajouter_deja_presente_et_projet_termine() {
        let mut m = memoire();
        m.creer_projet("P", None, 0, |_| Ok(())).expect("p");
        let t = envoyer(&mut m, json!({"v":1,"id":"a","type":"ajouter","videoId":"dQw4w9WgXcQ","projetId":"p1"}));
        assert_eq!((t.reponse["type"].as_str(), t.reponse["position"].as_u64()), (Some("ajoutee"), Some(1)));
        assert_eq!(t.effets, vec![Effet::FileChangee, Effet::VideoAjoutee { projet_id: "p1".into(), projet: "P".into(), position: 1 }]);
        let t = envoyer(&mut m, json!({"v":1,"id":"b","type":"ajouter","videoId":"dQw4w9WgXcQ","projetId":"p1"}));
        assert_eq!(t.reponse["type"], "deja_presente");
        assert!(t.effets.is_empty(), "une vidéo déjà présente n'est pas annoncée comme ajoutée");
        assert_eq!(t.reponse["etat"], "en_attente");
        let t = envoyer(&mut m, json!({"v":1,"id":"c","type":"ajouter","videoId":"dQw4w9WgXcQ","projetId":"p9"}));
        assert_eq!(code(&t), Some("projet_inconnu"));
    }

    #[test]
    fn creer_projet_depuis_le_popup_avec_la_video() {
        let mut m = memoire();
        let t = envoyer(&mut m, json!({"v":1,"id":"a","type":"creer_projet","nom":"Vidéo 19","videoId":"dQw4w9WgXcQ"}));
        assert_eq!(t.reponse["type"], "projet_cree");
        assert_eq!(t.reponse["dossier"], r"D:\Montages\Vidéo 19");
        assert_eq!(t.reponse["video_ajoutee"], true);
        assert_eq!(t.effets, vec![Effet::FileChangee, Effet::VideoAjoutee { projet_id: "p1".into(), projet: "Vidéo 19".into(), position: 1 }]);
        assert_eq!(m.actif.as_deref(), Some("p1"));
        let t = envoyer(&mut m, json!({"v":1,"id":"b","type":"creer_projet","nom":"vidéo 19"}));
        assert_eq!(code(&t), Some("nom_pris"));
        let t = envoyer(&mut m, json!({"v":1,"id":"c","type":"creer_projet","nom":"  "}));
        assert_eq!(code(&t), Some("nom_vide"));
    }

    #[test]
    fn creer_projet_dossier_impossible() {
        let mut m = memoire();
        let t = traiter(&mut m, br#"{"v":1,"id":"a","type":"creer_projet","nom":"X"}"#, 0, |_| Err("accès refusé".into()));
        assert_eq!(code(&t), Some("dossier_impossible"));
        assert!(m.projets.is_empty());
    }

    #[test]
    fn etat_donne_les_projets_et_la_situation_de_la_video() {
        let mut m = memoire();
        m.creer_projet("P", None, 0, |_| Ok(())).expect("p");
        envoyer(&mut m, json!({"v":1,"id":"a","type":"ajouter","videoId":"dQw4w9WgXcQ","projetId":"p1"}));
        let t = envoyer(&mut m, json!({"v":1,"id":"b","type":"etat","videoId":"dQw4w9WgXcQ"}));
        assert_eq!(t.reponse["projets"][0]["en_cours"], 1);
        assert_eq!(t.reponse["video"]["projetId"], "p1");
        assert_eq!(t.reponse["video"]["etat"], "en_attente");
        assert_eq!(t.reponse["actif"], "p1");
        assert_eq!(t.reponse["projets"][0]["dossier"], r"D:\Montages\P");
        assert_eq!(t.reponse["montages"], r"D:\Montages");
        assert!(!t.a_ecrire);
    }

    #[test]
    fn choisir_actif_et_ouvrir() {
        let mut m = memoire();
        m.creer_projet("A", None, 0, |_| Ok(())).expect("a");
        m.creer_projet("B", None, 0, |_| Ok(())).expect("b");
        envoyer(&mut m, json!({"v":1,"id":"a","type":"choisir_actif","projetId":"p1"}));
        assert_eq!(m.actif.as_deref(), Some("p1"));
        let t = envoyer(&mut m, json!({"v":1,"id":"b","type":"ouvrir"}));
        assert_eq!(t.effets, vec![Effet::Ouvrir]);
        let t = envoyer(&mut m, json!({"v":1,"id":"c","type":"creer_projet_autre_dossier","nom":" Vidéo 20 ","videoId":"dQw4w9WgXcQ"}));
        assert!(matches!(&t.effets[0], Effet::CreerProjetAutreDossier { nom, video: Some(_) } if nom == "Vidéo 20"));
    }

    /// Le nom est vérifié avant toute fenêtre : une erreur revient au popup, rien n'est demandé au logiciel.
    #[test]
    fn creer_projet_autre_dossier_refus() {
        let mut m = memoire();
        m.creer_projet("Vidéo 19", None, 0, |_| Ok(())).expect("projet");
        let t = envoyer(&mut m, json!({"v":1,"id":"a","type":"creer_projet_autre_dossier","nom":"  "}));
        assert_eq!((code(&t), t.effets.len()), (Some("nom_vide"), 0));
        let t = envoyer(&mut m, json!({"v":1,"id":"b","type":"creer_projet_autre_dossier","nom":"vidéo 19"}));
        assert_eq!((code(&t), t.effets.len()), (Some("nom_pris"), 0));
        let t = envoyer(&mut m, json!({"v":1,"id":"c","type":"creer_projet_autre_dossier","nom":"X","dossier":"C:\\"}));
        assert_eq!(t.effets.len(), 0, "un champ inconnu (un chemin venu de l'extension) est refusé");
        assert!(code(&t).is_some());
    }

    #[test]
    fn ajoutee_dit_si_ytd_l_annonce() {
        let mut m = memoire();
        m.creer_projet("P", None, 0, |_| Ok(())).expect("p");
        let t = envoyer(&mut m, json!({"v":1,"id":"a","type":"ajouter","videoId":"dQw4w9WgXcQ","projetId":"p1"}));
        assert_eq!(t.reponse["toast"], m.reglages.notifications);
    }

    #[test]
    fn cookies_recus_les_videos_qui_attendaient_la_connexion_repartent() {
        use crate::file::Suite;
        let mut m = memoire();
        m.creer_projet("P", None, 0, |_| Ok(())).expect("p");
        let t = envoyer(&mut m, json!({"v":1,"id":"a","type":"ajouter","videoId":"dQw4w9WgXcQ","projetId":"p1"}));
        assert_eq!(t.reponse["type"], "ajoutee");
        m.demarrer_suivantes(0);
        let cle = m.lignes[0].cle;
        m.echec(cle, "connexion", Suite::AttendreConnexion).expect("attente");
        let c = json!({"domain": ".youtube.com", "name": "SID", "value": "v", "path": "/",
                       "secure": true, "httpOnly": true, "expirationDate": 2000000000.0, "hostOnly": false});
        let t = envoyer(&mut m, json!({"v":1,"id":"k1","type":"cookies_secours","liste":[c]}));
        assert_eq!(t.reponse["type"], "ok");
        assert_eq!((m.lignes[0].etape, m.lignes[0].essai), (Etape::EnAttente, 3));
        assert!(t.effets.iter().any(|e| matches!(e, Effet::FileChangee)), "le moteur est réveillé");
    }

    #[test]
    fn ajout_d_un_passage_et_marques_refusees() {
        let mut m = memoire();
        let p = m.creer_projet("P", None, 0, |_| Ok(())).expect("projet");
        let t = envoyer(&mut m, json!({"v":1,"id":"p1","type":"ajouter","videoId":"dQw4w9WgXcQ","projetId":p,"debut":754,"fin":759}));
        assert_eq!(t.reponse["type"], "ajoutee");
        assert_eq!(m.lignes[0].passage, crate::Passage::nouveau(Some(754), Some(759)).expect("ok"));
        // Même vidéo, entière : nouvelle ligne ; même passage : déjà présente.
        let t = envoyer(&mut m, json!({"v":1,"id":"p2","type":"ajouter","videoId":"dQw4w9WgXcQ","projetId":p}));
        assert_eq!(t.reponse["type"], "ajoutee");
        let t = envoyer(&mut m, json!({"v":1,"id":"p3","type":"ajouter","videoId":"dQw4w9WgXcQ","projetId":p,"debut":754,"fin":759}));
        assert_eq!(t.reponse["type"], "deja_presente");
        for (k, mauvais) in [("p4", json!({"debut": 10, "fin": 5})), ("p5", json!({"debut": 1.5})), ("p6", json!({"fin": -3})),
                             ("p7", json!({"debut": "10"})), ("p8", json!({"fin": 0}))] {
            let mut d = json!({"v":1,"id":k,"type":"ajouter","videoId":"dQw4w9WgXcQ","projetId":p});
            for (c, v) in mauvais.as_object().expect("objet") {
                d[c] = v.clone();
            }
            assert_eq!(code(&envoyer(&mut m, d)), Some("passage_invalide"), "{k}");
        }
        assert_eq!(m.lignes.len(), 2);
    }

    #[test]
    fn envoi_automatique_seulement_avec_le_code_de_la_derniere_reconnexion() {
        let mut m = memoire();
        let c = json!({"domain": ".youtube.com", "name": "SID", "value": "v", "path": "/",
                       "secure": true, "httpOnly": true, "expirationDate": 2000000000.0, "hostOnly": false});
        let bon = "0123456789abcdef0123456789abcdef";
        // Aucune reconnexion demandée : refusé, rien n'est connecté.
        let t = envoyer(&mut m, json!({"v":1,"id":"j1","type":"cookies_secours","liste":[c],"jeton":bon}));
        assert_eq!(code(&t), Some("jeton_refuse"));
        assert!(t.effets.is_empty() && m.secours_connecte_le.is_none());
        // Mauvais code, puis code expiré : refusés.
        m.jeton_secours = Some((bon.into(), 1000));
        let t = envoyer(&mut m, json!({"v":1,"id":"j2","type":"cookies_secours","liste":[c],"jeton":"ffffffffffffffffffffffffffffffff"}));
        assert_eq!(code(&t), Some("jeton_refuse"));
        m.jeton_secours = Some((bon.into(), 99));
        let t = envoyer(&mut m, json!({"v":1,"id":"j3","type":"cookies_secours","liste":[c],"jeton":bon}));
        assert_eq!(code(&t), Some("jeton_refuse"));
        // Bon code, valide : accepté, et il ne resservira pas.
        m.jeton_secours = Some((bon.into(), 1000));
        let t = envoyer(&mut m, json!({"v":1,"id":"j4","type":"cookies_secours","liste":[c],"jeton":bon}));
        assert_eq!(t.reponse["type"], "ok");
        assert!(m.jeton_secours.is_none());
        let t = envoyer(&mut m, json!({"v":1,"id":"j5","type":"cookies_secours","liste":[c],"jeton":bon}));
        assert_eq!(code(&t), Some("jeton_refuse"));
        // Forme invalide : rejetée à la lecture.
        let t = envoyer(&mut m, json!({"v":1,"id":"j6","type":"cookies_secours","liste":[c],"jeton":"ABC"}));
        assert_eq!(code(&t), Some("message_invalide"));
        assert!(!serde_json::to_string(&m).expect("json").contains("jeton_secours"), "jamais écrit sur le disque");
    }

    #[test]
    fn cookies_du_compte_de_secours() {
        let mut m = memoire();
        let c = json!({"domain": ".youtube.com", "name": "SID", "value": "SENTINELLE-G9", "path": "/",
                       "secure": true, "httpOnly": true, "expirationDate": 2000000000.0, "hostOnly": false});
        let t = envoyer(&mut m, json!({"v":1,"id":"k1","type":"cookies_secours","liste":[c]}));
        assert_eq!(t.reponse["type"], "ok");
        assert_eq!(m.secours_connecte_le, Some(100));
        assert!(matches!(&t.effets[0], Effet::CookiesSecours(l) if l.len() == 1));
        // G9 : ni la réponse, ni le journal, ni la mémoire ne contiennent la valeur.
        assert!(!t.reponse.to_string().contains("SENTINELLE"));
        assert!(!t.journal.contains("SENTINELLE"));
        assert!(!serde_json::to_string(&m).expect("json").contains("SENTINELLE"));
        let mauvais = json!({"domain": ".google.com", "name": "SID", "value": "x", "path": "/",
                             "secure": true, "httpOnly": true, "hostOnly": false});
        let t = envoyer(&mut m, json!({"v":1,"id":"k2","type":"cookies_secours","liste":[mauvais]}));
        assert_eq!(code(&t), Some("domaine_refuse"));
    }

    #[test]
    fn ouvrir_n_est_jamais_avale_par_l_idempotence() {
        let mut m = memoire();
        let o = json!({"v":1,"id":"instance-42","type":"ouvrir"});
        assert_eq!(envoyer(&mut m, o.clone()).effets, vec![Effet::Ouvrir]);
        assert_eq!(envoyer(&mut m, o).effets, vec![Effet::Ouvrir], "même id : la fenêtre s'ouvre quand même");
    }

    #[test]
    fn meme_id_types_differents_ne_se_confondent_pas() {
        let mut m = memoire();
        m.creer_projet("A", None, 0, |_| Ok(())).expect("a");
        m.creer_projet("B", None, 0, |_| Ok(())).expect("b");
        envoyer(&mut m, json!({"v":1,"id":"x","type":"choisir_actif","projetId":"p1"}));
        let t = envoyer(&mut m, json!({"v":1,"id":"x","type":"ajouter","videoId":"dQw4w9WgXcQ","projetId":"p2"}));
        assert_eq!(t.reponse["type"], "ajoutee");
    }

    #[test]
    fn champ_inconnu_geant_reponse_bornee() {
        let mut m = memoire();
        let mut o = Map::new();
        o.insert("v".into(), json!(1));
        o.insert("id".into(), json!("g"));
        o.insert("type".into(), json!("etat"));
        o.insert("k".repeat(100_000), json!(1));
        let t = envoyer(&mut m, Value::Object(o));
        assert!(t.reponse.to_string().len() < 300);
    }

    #[test]
    fn le_journal_ne_contient_que_type_et_id() {
        let mut m = memoire();
        let t = envoyer(&mut m, json!({"v":1,"id":"j1","type":"creer_projet","nom":"Nom secret du projet"}));
        assert_eq!(t.journal, "creer_projet id j1");
    }

    #[test]
    fn id_de_pour_le_relais() {
        assert_eq!(id_de(br#"{"v":1,"id":"x-1","type":"lancer"}"#).as_deref(), Some("x-1"));
        assert_eq!(id_de(br#"{"id":"a;b"}"#), None);
        assert_eq!(id_de(b"pas du json"), None);
    }
}
