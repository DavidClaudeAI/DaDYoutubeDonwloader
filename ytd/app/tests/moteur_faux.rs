//! Le moteur exercé de bout en bout avec un **faux** yt-dlp / ffmpeg / ffprobe (`ytd-faux-outil`), sans réseau
//! (revue n° 2, constat 6) : G4 (seul un fichier vérifié est rangé ; arrêt brutal pendant la préparation), G5 au point
//! d'appel (jamais d'écrasement), G10 (aucun programme ne survit au logiciel), reprise sans doublon.

use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

use serde_json::{Value, json};

const EXE: &str = env!("CARGO_BIN_EXE_ytd");
const FAUX: &str = env!("CARGO_BIN_EXE_ytd-faux-outil");
const ORIGINE: &str = "chrome-extension://padgpenildahhcohgoicobmgcmgniocp/";

struct Banc {
    suffixe: String,
    donnees: PathBuf,
    outils_ffmpeg: PathBuf,
    logiciel: Option<Child>,
}

impl Banc {
    fn nouveau(nom: &str) -> Banc {
        let suffixe = format!("{nom}-{}", std::process::id() % 100_000);
        let local = PathBuf::from(std::env::var("LOCALAPPDATA").expect("LOCALAPPDATA"));
        let donnees = local.join(format!("YTD-essai-{suffixe}"));
        let _ = std::fs::remove_dir_all(&donnees);
        let outils = donnees.join("outils");
        let outils_ffmpeg = donnees.join("faux-ffmpeg");
        std::fs::create_dir_all(&outils).expect("outils");
        std::fs::create_dir_all(&outils_ffmpeg).expect("faux ffmpeg");
        std::fs::copy(FAUX, outils.join("yt-dlp.exe")).expect("faux yt-dlp");
        std::fs::copy(FAUX, outils_ffmpeg.join("ffmpeg.exe")).expect("faux ffmpeg");
        std::fs::copy(FAUX, outils_ffmpeg.join("ffprobe.exe")).expect("faux ffprobe");
        std::fs::write(outils.join("derniere-maj.txt"), u64::MAX.to_string()).expect("pas de mise à jour");
        let montages = donnees.join("Montages é");
        std::fs::write(
            donnees.join("etat.json"),
            json!({"version": 1, "reglages": {"dossier_montages": montages.to_string_lossy()}}).to_string(),
        )
        .expect("mémoire");
        Banc { suffixe, donnees, outils_ffmpeg, logiciel: None }
    }

    fn demarrer(&mut self, scenario: &str) {
        let path = format!("{};{}", self.outils_ffmpeg.display(), std::env::var("PATH").unwrap_or_default());
        self.logiciel = Some(
            Command::new(EXE)
                .env("YTD_ESSAI", &self.suffixe)
                .env("YTD_FAUX", scenario)
                .env("PATH", path)
                .arg("--demarrage")
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .spawn()
                .expect("logiciel"),
        );
        std::thread::sleep(Duration::from_millis(1500));
    }

    fn tuer(&mut self) {
        if let Some(mut l) = self.logiciel.take() {
            let _ = Command::new("taskkill").args(["/F", "/PID", &l.id().to_string()]).output();
            let _ = l.wait();
        }
    }

    fn relais(&self) -> Relais {
        Relais {
            enfant: Command::new(EXE)
                .env("YTD_ESSAI", &self.suffixe)
                .arg(ORIGINE)
                .stdin(Stdio::piped())
                .stdout(Stdio::piped())
                .stderr(Stdio::null())
                .spawn()
                .expect("relais"),
            n: 0,
        }
    }

    fn journal(&self) -> String {
        std::fs::read_dir(self.donnees.join("journal"))
            .map(|d| d.flatten().filter_map(|e| std::fs::read_to_string(e.path()).ok()).collect::<String>())
            .unwrap_or_default()
    }
}

impl Drop for Banc {
    fn drop(&mut self) {
        self.tuer();
        std::thread::sleep(Duration::from_millis(300));
        let _ = std::fs::remove_dir_all(&self.donnees);
    }
}

struct Relais {
    enfant: Child,
    n: u32,
}

impl Relais {
    fn echanger(&mut self, mut v: Value) -> Value {
        self.n += 1;
        v["id"] = json!(format!("t{}", self.n));
        let corps = v.to_string().into_bytes();
        let e = self.enfant.stdin.as_mut().expect("stdin");
        e.write_all(&(corps.len() as u32).to_le_bytes()).expect("taille");
        e.write_all(&corps).expect("corps");
        e.flush().expect("vidage");
        let s = self.enfant.stdout.as_mut().expect("stdout");
        let mut t = [0u8; 4];
        s.read_exact(&mut t).expect("réponse");
        let mut c = vec![0u8; u32::from_le_bytes(t) as usize];
        s.read_exact(&mut c).expect("corps");
        serde_json::from_slice(&c).expect("json")
    }

    fn creer_et_ajouter(&mut self) -> PathBuf {
        let p = self.echanger(json!({"v":1,"type":"creer_projet","nom":"Projet d'essai"}));
        assert_eq!(p["type"], "projet_cree", "{p}");
        let a = self.echanger(json!({"v":1,"type":"ajouter","videoId":"dQw4w9WgXcQ","projetId":"p1"}));
        assert_eq!(a["type"], "ajoutee", "{a}");
        PathBuf::from(p["dossier"].as_str().expect("dossier"))
    }

    /// Attend un état de la vidéo (ou l'échéance), et le rend.
    fn attendre(&mut self, voulus: &[&str], secondes: u64) -> String {
        let debut = Instant::now();
        loop {
            let e = self.echanger(json!({"v":1,"type":"etat","videoId":"dQw4w9WgXcQ"}));
            let s = e["video"]["etat"].as_str().unwrap_or("").to_string();
            if voulus.contains(&s.as_str()) || debut.elapsed() > Duration::from_secs(secondes) {
                return s;
            }
            std::thread::sleep(Duration::from_millis(250));
        }
    }
}

impl Drop for Relais {
    fn drop(&mut self) {
        let _ = self.enfant.kill();
        let _ = self.enfant.wait();
    }
}

fn mp4(dossier: &Path) -> Vec<String> {
    let mut v: Vec<String> = std::fs::read_dir(dossier)
        .map(|d| d.flatten().map(|e| e.file_name().to_string_lossy().into_owned()).filter(|n| n.ends_with(".mp4")).collect())
        .unwrap_or_default();
    v.sort();
    v
}

/// Nombre de faux programmes encore vivants pour ce banc (chemin de l'exécutable dans son dossier).
fn faux_vivants(banc: &Banc) -> usize {
    let script = format!(
        "(Get-CimInstance Win32_Process | Where-Object {{ $_.ExecutablePath -like '{}*' }} | Measure-Object).Count",
        banc.donnees.display()
    );
    let o = Command::new("powershell").args(["-NoProfile", "-Command", &script]).output().expect("powershell");
    String::from_utf8_lossy(&o.stdout).trim().parse().unwrap_or(0)
}

#[test]
fn nominal_une_video_rangee_avec_ses_sources() {
    let mut b = Banc::nouveau("fnom");
    b.demarrer("nominal");
    let mut r = b.relais();
    let dossier = r.creer_et_ajouter();
    assert_eq!(r.attendre(&["rangee", "erreur"], 30), "rangee", "{}", b.journal());
    assert_eq!(mp4(&dossier), ["Titre d'essai.mp4"]);
    // `sources.txt` est écrit juste après la mise à jour de la mémoire, hors de son verrou : on lui laisse 2 s.
    let debut = Instant::now();
    let mut sources = String::new();
    while debut.elapsed() < Duration::from_secs(2) {
        sources = std::fs::read_to_string(dossier.join("sources.txt")).unwrap_or_default();
        if sources.contains("Titre d'essai") {
            break;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    assert!(sources.contains("Titre d'essai") && sources.contains("Chaîne d'essai"), "{sources:?}");
    assert!(mp4(&dossier.join(".ytd-en-cours")).is_empty());
}

/// G4 : une sortie tronquée (code 0 mais durée fausse) n'est jamais rangée.
#[test]
fn g4_sortie_tronquee_refusee() {
    let mut b = Banc::nouveau("ftronq");
    b.demarrer("tronque");
    let mut r = b.relais();
    let dossier = r.creer_et_ajouter();
    assert_eq!(r.attendre(&["rangee", "erreur"], 30), "erreur");
    assert!(mp4(&dossier).is_empty(), "rien dans le projet");
}

/// G4 : un fichier final sans son, alors que la source en avait, n'est jamais rangé.
#[test]
fn g4_sortie_sans_son_refusee() {
    let mut b = Banc::nouveau("fson");
    b.demarrer("sans-son");
    let mut r = b.relais();
    let dossier = r.creer_et_ajouter();
    assert_eq!(r.attendre(&["rangee", "erreur"], 30), "erreur");
    assert!(mp4(&dossier).is_empty());
}

/// G5 au point d'appel : un fichier de David au même nom n'est jamais écrasé.
#[test]
fn g5_fichier_au_meme_nom_jamais_ecrase() {
    let mut b = Banc::nouveau("fg5");
    b.demarrer("nominal");
    let mut r = b.relais();
    let p = r.echanger(json!({"v":1,"type":"creer_projet","nom":"Projet d'essai"}));
    let dossier = PathBuf::from(p["dossier"].as_str().expect("dossier"));
    std::fs::write(dossier.join("titre d'essai.MP4"), b"fichier de David").expect("posé à la main");
    let a = r.echanger(json!({"v":1,"type":"ajouter","videoId":"dQw4w9WgXcQ","projetId":"p1"}));
    assert_eq!(a["type"], "ajoutee");
    assert_eq!(r.attendre(&["rangee", "erreur"], 30), "rangee");
    assert_eq!(std::fs::read(dossier.join("titre d'essai.MP4")).expect("intact"), b"fichier de David");
    assert!(dossier.join("Titre d'essai (2).mp4").is_file());
}

/// G4 + G10 : arrêt brutal du logiciel pendant la préparation → plus aucun programme, rien dans le projet ; au
/// redémarrage, la vidéo reprend et n'est rangée qu'une fois.
#[test]
fn g4_g10_arret_brutal_pendant_la_preparation_puis_reprise() {
    let mut b = Banc::nouveau("fbrut");
    b.demarrer("lent");
    let dossier = {
        let mut r = b.relais();
        let d = r.creer_et_ajouter();
        assert_eq!(r.attendre(&["preparation"], 30), "preparation", "{}", b.journal());
        std::thread::sleep(Duration::from_millis(500));
        d
    };
    assert!(faux_vivants(&b) >= 1, "le faux ffmpeg tourne");
    b.tuer();
    std::thread::sleep(Duration::from_millis(800));
    assert_eq!(faux_vivants(&b), 0, "G10 : aucun programme ne survit au logiciel");
    assert!(mp4(&dossier).is_empty(), "G4 : rien dans le projet");

    b.demarrer("nominal");
    let mut r = b.relais();
    assert_eq!(r.attendre(&["rangee", "erreur"], 30), "rangee", "{}", b.journal());
    assert_eq!(mp4(&dossier), ["Titre d'essai.mp4"], "rangée une seule fois, sans (2)");
}
