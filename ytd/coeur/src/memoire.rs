//! La mémoire du logiciel (`%LOCALAPPDATA%\YTD\etat.json`) : projets, file, réglages, réponses déjà données.
//!
//! Écriture sûre (garantie G7) : fichier temporaire, vidage sur disque, l'ancien devient `.bak`, puis renommage.
//! Lecture : `etat.json`, sinon `.bak` ; si les deux existent mais sont illisibles, **refus de démarrer à vide** (rien
//! n'est écrasé). Un format plus récent que ce logiciel est refusé aussi.

use std::collections::VecDeque;
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::video_id::VideoId;

/// 2 (29/12) : état `attend_connexion` — un logiciel plus ancien le refuse en disant « version plus récente ».
/// 3 (29/12) : passage d'une vidéo (un logiciel plus ancien l'ignorerait et téléchargerait la vidéo entière).
pub const VERSION_FORMAT: u32 = 3;
/// Nombre de réponses gardées pour l'idempotence (G16).
pub const REPONSES_GARDEES: usize = 200;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Projet {
    pub id: String,
    pub nom: String,
    /// Dossier de rangement, chemin complet Windows.
    pub dossier: String,
    pub termine: bool,
    pub cree_le: u64,
}

/// Les états d'une vidéo (cadrage §6.3).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Etape {
    EnAttente,
    Informations,
    Telechargement,
    Telechargee,
    Preparation,
    Verification,
    Rangee,
    EnPause,
    Erreur,
    Annulee,
    ProjetInjoignable,
    /// YouTube demande une connexion et le compte de secours n'est pas connecté : repart seule (essai 3) dès qu'il
    /// l'est de nouveau.
    AttendConnexion,
}

impl Etape {
    /// Occupe une place de téléchargement.
    pub fn occupe_telechargement(self) -> bool {
        matches!(self, Etape::Informations | Etape::Telechargement)
    }
    /// Occupe la place (unique) de préparation.
    pub fn occupe_preparation(self) -> bool {
        matches!(self, Etape::Preparation | Etape::Verification)
    }
    /// Encore dans la file (ni rangée, ni annulée, ni en erreur).
    pub fn dans_la_file(self) -> bool {
        !matches!(self, Etape::Rangee | Etape::Annulee | Etape::Erreur)
    }
    /// Un programme (yt-dlp, ffmpeg, ffprobe) tourne pour elle.
    pub fn active(self) -> bool {
        self.occupe_telechargement() || self.occupe_preparation()
    }
    pub fn texte(self) -> &'static str {
        match self {
            Etape::EnAttente => "en_attente",
            Etape::Informations => "informations",
            Etape::Telechargement => "telechargement",
            Etape::Telechargee => "telechargee",
            Etape::Preparation => "preparation",
            Etape::Verification => "verification",
            Etape::Rangee => "rangee",
            Etape::EnPause => "en_pause",
            Etape::Erreur => "erreur",
            Etape::Annulee => "annulee",
            Etape::ProjetInjoignable => "projet_injoignable",
            Etape::AttendConnexion => "attend_connexion",
        }
    }
}

/// Ce que yt-dlp a dit de la vidéo à l'étape « informations ».
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Infos {
    pub titre: String,
    pub chaine: String,
    /// Durée en secondes.
    pub duree: Option<f64>,
    /// Taille annoncée en octets.
    pub taille: Option<u64>,
    /// Adresse de la vignette.
    pub vignette: Option<String>,
}

/// Une vidéo de la file. La file est **globale** : l'ordre du vecteur est l'ordre de passage.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Ligne {
    /// Clé interne, stable (une même vidéo peut être ajoutée deux fois avec « forcer »).
    pub cle: u64,
    pub video: VideoId,
    pub projet: String,
    pub etape: Etape,
    /// Pour `en_pause`, `erreur`, `projet_injoignable` : l'étape où reprendre.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reprendre: Option<Etape>,
    /// Essai en cours (1 à 3, cadrage §6.3), mémorisé pour qu'une pause ne reparte pas du mauvais.
    pub essai: u8,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub infos: Option<Infos>,
    /// Nom final prévu, **écrit avant** le renommage (pas de doublon `(2)` après une coupure).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub nom_final: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub erreur: Option<String>,
    pub ajoutee_le: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rangee_le: Option<u64>,
    /// Prochain essai automatique (D3 : carte graphique occupée), en secondes Unix.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub prochain_essai_a: Option<u64>,
    /// Avancement 0..1 de l'étape en cours (affichage seulement).
    #[serde(default)]
    pub progression: f32,
    /// Numéro d'exécution, augmenté à chaque départ d'étape : un rapport du moteur n'est appliqué que s'il vient de
    /// l'exécution en cours (revue n° 2 : un fil tué ne peut pas toucher une exécution relancée).
    #[serde(default)]
    pub execution: u64,
    /// Nom du fichier source rendu par yt-dlp dans le dossier de travail (la préparation n'utilise que lui).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source: Option<String>,
    /// Le passage demandé (cadrage `CADRAGE-PASSAGE.md`) ; absent = vidéo entière.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub passage: Option<crate::Passage>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Reglages {
    /// Dossier des montages : les nouveaux projets vont dans `<ce dossier>\<nom>`.
    pub dossier_montages: Option<String>,
    /// Téléchargements simultanés, 1 à 4.
    pub simultanes: u8,
    pub notifications: bool,
    pub demarrage_windows: bool,
}

impl Default for Reglages {
    fn default() -> Self {
        Reglages { dossier_montages: None, simultanes: 2, notifications: true, demarrage_windows: true }
    }
}

/// Une réponse déjà donnée, rejouée telle quelle si la même demande revient (G16).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ReponseGardee {
    pub id: String,
    pub reponse: Value,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Memoire {
    pub version: u32,
    #[serde(default)]
    pub projets: Vec<Projet>,
    #[serde(default)]
    pub lignes: Vec<Ligne>,
    #[serde(default)]
    pub actif: Option<String>,
    #[serde(default)]
    pub reglages: Reglages,
    /// Date de connexion du compte de secours (les cookies eux-mêmes sont ailleurs, chiffrés).
    #[serde(default)]
    pub secours_connecte_le: Option<u64>,
    #[serde(default)]
    pub tout_en_pause: bool,
    #[serde(default = "un")]
    pub prochain_projet: u64,
    #[serde(default = "un")]
    pub prochaine_cle: u64,
    #[serde(default)]
    pub reponses: VecDeque<ReponseGardee>,
    /// Heures (Unix) des essais avec le compte de secours : le plafond par heure survit à un redémarrage.
    #[serde(default)]
    pub essais_secours: Vec<u64>,
    /// Le code à usage unique de la dernière « Reconnecter » demandée dans le logiciel, et sa fin de validité (Unix).
    /// L'extension le renvoie avec les cookies qu'elle envoie d'elle-même : sans lui, pas d'envoi automatique (une
    /// fenêtre privée ouverte par David ne peut rien déclencher). Jamais écrit sur le disque.
    #[serde(skip)]
    pub jeton_secours: Option<(String, u64)>,
}

fn un() -> u64 {
    1
}

impl Default for Memoire {
    fn default() -> Self {
        Memoire {
            version: VERSION_FORMAT,
            projets: Vec::new(),
            lignes: Vec::new(),
            actif: None,
            reglages: Reglages::default(),
            secours_connecte_le: None,
            tout_en_pause: false,
            prochain_projet: 1,
            prochaine_cle: 1,
            reponses: VecDeque::new(),
            essais_secours: Vec::new(),
            jeton_secours: None,
        }
    }
}

/// Pourquoi la mémoire n'a pas pu être lue. Le logiciel le dit et ne démarre pas à vide.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ErreurLecture {
    /// `etat.json` et `etat.json.bak` existent mais aucun n'est lisible.
    Illisible(String),
    /// Format plus récent que ce logiciel (retour à une ancienne version ?).
    TropRecent(u32),
}

impl std::fmt::Display for ErreurLecture {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            ErreurLecture::Illisible(d) => write!(f, "la mémoire de YTD est illisible ({d}) ; rien n'a été écrasé"),
            ErreurLecture::TropRecent(v) => {
                write!(f, "la mémoire de YTD vient d'une version plus récente (format {v}) ; mets le logiciel à jour")
            }
        }
    }
}

fn bak(chemin: &Path) -> PathBuf {
    let mut s = chemin.as_os_str().to_owned();
    s.push(".bak");
    PathBuf::from(s)
}

fn tmp(chemin: &Path) -> PathBuf {
    let mut s = chemin.as_os_str().to_owned();
    s.push(".tmp");
    PathBuf::from(s)
}

impl Memoire {
    pub fn projet(&self, id: &str) -> Option<&Projet> {
        self.projets.iter().find(|p| p.id == id)
    }

    pub fn ligne(&self, cle: u64) -> Option<&Ligne> {
        self.lignes.iter().find(|l| l.cle == cle)
    }

    pub(crate) fn ligne_mut(&mut self, cle: u64) -> Option<&mut Ligne> {
        self.lignes.iter_mut().find(|l| l.cle == cle)
    }

    /// Lit la mémoire. Absente (premier lancement) → mémoire vide.
    pub fn lire(chemin: &Path) -> Result<Memoire, ErreurLecture> {
        let principal = Self::lire_un(chemin);
        let secours = || Self::lire_un(&bak(chemin));
        match principal {
            Some(Ok(m)) => Self::verifier_version(m),
            Some(Err(e)) => match secours() {
                Some(Ok(m)) => Self::verifier_version(m),
                Some(Err(e2)) => Err(ErreurLecture::Illisible(format!("{e} ; copie : {e2}"))),
                None => Err(ErreurLecture::Illisible(e)),
            },
            None => match secours() {
                Some(Ok(m)) => Self::verifier_version(m),
                Some(Err(e2)) => Err(ErreurLecture::Illisible(format!("copie : {e2}"))),
                None => Ok(Memoire::default()),
            },
        }
    }

    fn lire_un(chemin: &Path) -> Option<Result<Memoire, String>> {
        match fs::read(chemin) {
            Ok(octets) => Some(serde_json::from_slice::<Value>(&octets).map_err(|e| e.to_string()).and_then(|v| {
                let version = v.get("version").and_then(Value::as_u64).unwrap_or(0) as u32;
                if version > VERSION_FORMAT {
                    // Lu quand même pour remonter la version exacte, sans tenter la structure.
                    Ok(Memoire { version, ..Memoire::default() })
                } else {
                    serde_json::from_value(v).map_err(|e| e.to_string())
                }
            })),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => None,
            Err(e) => Some(Err(e.to_string())),
        }
    }

    fn verifier_version(m: Memoire) -> Result<Memoire, ErreurLecture> {
        if m.version > VERSION_FORMAT {
            return Err(ErreurLecture::TropRecent(m.version));
        }
        let mut m = m;
        m.version = VERSION_FORMAT;
        Ok(m)
    }

    /// Écrit la mémoire de façon sûre : temporaire, vidage, ancien → `.bak`, renommage.
    pub fn ecrire(&self, chemin: &Path) -> std::io::Result<()> {
        if let Some(d) = chemin.parent() {
            fs::create_dir_all(d)?;
        }
        let texte = serde_json::to_vec_pretty(self).map_err(std::io::Error::other)?;
        let t = tmp(chemin);
        {
            let mut f = fs::File::create(&t)?;
            f.write_all(&texte)?;
            f.sync_all()?;
        }
        // L'ancien devient la copie… sauf s'il est abîmé : on ne remplace jamais une bonne copie par un fichier
        // illisible (revue n° 1 : après une lecture sur la copie, la première écriture l'aurait détruite).
        let ancien_lisible = fs::read(chemin).ok().is_some_and(|o| serde_json::from_slice::<Value>(&o).is_ok());
        if ancien_lisible {
            fs::rename(chemin, bak(chemin))?;
        }
        fs::rename(&t, chemin)
    }

    /// Garde une réponse pour l'idempotence, en oubliant les plus anciennes.
    pub fn garder_reponse(&mut self, id: &str, reponse: &Value) {
        self.reponses.retain(|r| r.id != id);
        self.reponses.push_back(ReponseGardee { id: id.to_string(), reponse: reponse.clone() });
        while self.reponses.len() > REPONSES_GARDEES {
            self.reponses.pop_front();
        }
    }

    pub fn reponse_gardee(&self, id: &str) -> Option<&Value> {
        self.reponses.iter().find(|r| r.id == id).map(|r| &r.reponse)
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// Un dossier temporaire propre à chaque test, effacé à la fin.
    #[derive(Debug)]
    pub struct Temp(pub PathBuf);
    impl Temp {
        pub fn nouveau(nom: &str) -> Temp {
            let d = std::env::temp_dir().join(format!("ytd-test-{}-{}-{nom}", std::process::id(), compteur()));
            let _ = fs::remove_dir_all(&d);
            fs::create_dir_all(&d).expect("dossier temporaire");
            Temp(d)
        }
    }
    impl Drop for Temp {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }
    fn compteur() -> u64 {
        use std::sync::atomic::{AtomicU64, Ordering};
        static C: AtomicU64 = AtomicU64::new(0);
        C.fetch_add(1, Ordering::Relaxed)
    }

    fn exemple() -> Memoire {
        let mut m = Memoire::default();
        m.projets.push(Projet {
            id: "p1".into(),
            nom: "Vidéo 18".into(),
            dossier: r"D:\Montages\Vidéo 18\Sources".into(),
            termine: false,
            cree_le: 10,
        });
        m.lignes.push(Ligne {
            cle: 1,
            video: VideoId::nouveau("dQw4w9WgXcQ").expect("valide"),
            projet: "p1".into(),
            etape: Etape::Telechargement,
            reprendre: None,
            essai: 2,
            infos: Some(Infos { titre: "Titre".into(), chaine: "Chaîne".into(), ..Infos::default() }),
            nom_final: None,
            erreur: None,
            ajoutee_le: 11,
            rangee_le: None,
            prochain_essai_a: None,
            progression: 0.5,
            execution: 3,
            source: Some("dQw4w9WgXcQ-1.source.mkv".into()),
            passage: crate::Passage::nouveau(Some(754), Some(759)).expect("valide"),
        });
        m
    }

    #[test]
    fn aller_retour_sur_disque() {
        let t = Temp::nouveau("aller-retour");
        let c = t.0.join("etat.json");
        let m = exemple();
        m.ecrire(&c).expect("écriture");
        assert_eq!(Memoire::lire(&c).expect("lecture"), m);
    }

    #[test]
    fn absente_donne_une_memoire_vide() {
        let t = Temp::nouveau("absente");
        assert_eq!(Memoire::lire(&t.0.join("etat.json")).expect("vide"), Memoire::default());
    }

    #[test]
    fn principale_abimee_on_lit_la_copie() {
        let t = Temp::nouveau("copie");
        let c = t.0.join("etat.json");
        let m = exemple();
        m.ecrire(&c).expect("1re écriture");
        let mut m2 = m.clone();
        m2.actif = Some("p1".into());
        m2.ecrire(&c).expect("2e écriture"); // m est maintenant dans .bak
        fs::write(&c, b"{ coupe au milieu").expect("abîmer");
        assert_eq!(Memoire::lire(&c).expect("copie"), m);
    }

    #[test]
    fn coupure_entre_les_deux_renommages_on_lit_la_copie() {
        let t = Temp::nouveau("coupure");
        let c = t.0.join("etat.json");
        let m = exemple();
        m.ecrire(&c).expect("écriture");
        fs::rename(&c, bak(&c)).expect("simule l'arrêt après le premier renommage");
        assert_eq!(Memoire::lire(&c).expect("copie"), m);
    }

    #[test]
    fn apres_lecture_sur_la_copie_la_copie_n_est_pas_detruite() {
        let t = Temp::nouveau("copie-gardee");
        let c = t.0.join("etat.json");
        let m = exemple();
        m.ecrire(&c).expect("1");
        m.ecrire(&c).expect("2 : la copie existe");
        fs::write(&c, b"{ abime").expect("abîmer le principal");
        let mut lue = Memoire::lire(&c).expect("lue sur la copie");
        lue.actif = Some("p1".into());
        lue.ecrire(&c).expect("nouvelle écriture");
        // La copie est toujours une mémoire lisible, pas le fichier abîmé.
        assert!(serde_json::from_slice::<Value>(&fs::read(bak(&c)).expect("copie")).is_ok());
    }

    #[test]
    fn les_deux_illisibles_refus_sans_rien_ecraser() {
        let t = Temp::nouveau("illisibles");
        let c = t.0.join("etat.json");
        fs::write(&c, b"pas du json").expect("écrire");
        fs::write(bak(&c), b"pas du json non plus").expect("écrire");
        assert!(matches!(Memoire::lire(&c), Err(ErreurLecture::Illisible(_))));
        assert_eq!(fs::read(&c).expect("toujours là"), b"pas du json");
    }

    #[test]
    fn memoire_v2_relue_sans_passage_et_reecrite_en_v3() {
        let t = Temp::nouveau("v2");
        let c = t.0.join("etat.json");
        let mut v = serde_json::to_value(exemple()).expect("json");
        v["version"] = 2.into();
        v["lignes"][0].as_object_mut().expect("ligne").remove("passage");
        fs::write(&c, serde_json::to_vec(&v).expect("octets")).expect("écrire");
        let m = Memoire::lire(&c).expect("lue");
        assert_eq!(m.version, VERSION_FORMAT);
        assert_eq!(m.lignes[0].passage, None, "une ligne v2 est une vidéo entière");
        // Et un passage fait l'aller-retour.
        let e = exemple();
        e.ecrire(&c).expect("écrire");
        assert_eq!(Memoire::lire(&c).expect("relue").lignes[0].passage, e.lignes[0].passage);
    }

    #[test]
    fn format_plus_recent_refuse() {
        let t = Temp::nouveau("recent");
        let c = t.0.join("etat.json");
        fs::write(&c, br#"{"version": 99, "projets": "structure inconnue"}"#).expect("écrire");
        assert_eq!(Memoire::lire(&c), Err(ErreurLecture::TropRecent(99)));
    }

    #[test]
    fn reponses_gardees_bornees() {
        let mut m = Memoire::default();
        for i in 0..(REPONSES_GARDEES + 10) {
            m.garder_reponse(&format!("d{i}"), &Value::from(i));
        }
        assert_eq!(m.reponses.len(), REPONSES_GARDEES);
        assert!(m.reponse_gardee("d0").is_none());
        assert_eq!(m.reponse_gardee(&format!("d{}", REPONSES_GARDEES + 9)), Some(&Value::from(REPONSES_GARDEES + 9)));
    }
}
