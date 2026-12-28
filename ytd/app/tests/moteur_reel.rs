//! Lot 3 — le moteur sur une **vraie** vidéo YouTube (réseau, yt-dlp, ffprobe, ffmpeg NVENC). Lent et dépendant du
//! réseau : ignoré par défaut, lancé à la main avec
//! `cargo test -p ytd --test moteur_reel -- --ignored --nocapture`.
//! yt-dlp est pris dans `%LOCALAPPDATA%\YTD\outils` ou, à défaut, `%LOCALAPPDATA%\YTD-essais\outils`.

use std::io::{Read, Write};
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

use serde_json::{Value, json};

const EXE: &str = env!("CARGO_BIN_EXE_ytd");
const ORIGINE: &str = "chrome-extension://padgpenildahhcohgoicobmgcmgniocp/";

fn local() -> PathBuf {
    PathBuf::from(std::env::var("LOCALAPPDATA").expect("LOCALAPPDATA"))
}

struct Relais {
    enfant: Child,
}

impl Relais {
    fn echanger(&mut self, v: Value) -> Value {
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
}

impl Drop for Relais {
    fn drop(&mut self) {
        let _ = self.enfant.kill();
    }
}

#[test]
#[ignore = "réseau : à lancer à la main"]
fn une_vraie_video_est_telechargee_preparee_verifiee_et_rangee() {
    let suffixe = format!("reel-{}", std::process::id() % 100_000);
    let donnees = local().join(format!("YTD-essai-{suffixe}"));
    let _ = std::fs::remove_dir_all(&donnees);
    let outils = donnees.join("outils");
    std::fs::create_dir_all(&outils).expect("outils");
    let source_ytdlp = [local().join("YTD").join("outils").join("yt-dlp.exe"), local().join("YTD-essais").join("outils").join("yt-dlp.exe")]
        .into_iter()
        .find(|p| p.is_file())
        .expect("un yt-dlp à copier");
    std::fs::copy(source_ytdlp, outils.join("yt-dlp.exe")).expect("copie de yt-dlp");
    std::fs::write(outils.join("derniere-maj.txt"), u64::MAX.to_string()).expect("pas de mise à jour pendant l'essai");
    // Compte de secours (texte Netscape chiffré DPAPI pour ce compte Windows) : celui du logiciel installé, sinon celui
    // de l'essai L0 s'il existe encore. YouTube peut exiger une connexion (« not a bot ») : l'essai 3 doit alors passer.
    let secours = [local().join("YTD").join("secours.bin"), local().join("YTD-essais").join("secours.bin")]
        .into_iter()
        .find(|p| p.is_file());
    if let Some(secours) = secours {
        std::fs::copy(&secours, donnees.join("secours.bin")).expect("compte de secours");
    }
    // Un dossier des montages avec un accent et des espaces, comme ceux de David.
    let montages = donnees.join("Montages d'essai é");
    std::fs::write(
        donnees.join("etat.json"),
        json!({"version": 1, "secours_connecte_le": 1, "reglages": {"dossier_montages": montages.to_string_lossy()}}).to_string(),
    )
    .expect("mémoire");

    struct Garde(Child);
    impl Drop for Garde {
        fn drop(&mut self) {
            let _ = self.0.kill();
            let _ = self.0.wait();
        }
    }
    // Sorties nulles : un logiciel resté vivant ne doit pas retenir la sortie du test.
    let _logiciel = Garde(
        Command::new(EXE)
            .env("YTD_ESSAI", &suffixe)
            .arg("--demarrage")
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .expect("logiciel"),
    );
    std::thread::sleep(Duration::from_secs(2));
    let mut r = Relais {
        enfant: Command::new(EXE)
            .env("YTD_ESSAI", &suffixe)
            .arg(ORIGINE)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .expect("relais"),
    };
    let p = r.echanger(json!({"v":1,"id":"c","type":"creer_projet","nom":"Vidéo d'essai"}));
    assert_eq!(p["type"], "projet_cree", "{p}");
    let dossier = PathBuf::from(p["dossier"].as_str().expect("dossier"));
    // « Me at the zoo » : 19 s, la plus vieille vidéo de YouTube.
    let a = r.echanger(json!({"v":1,"id":"a","type":"ajouter","videoId":"jNQXAC9IVRw","projetId":"p1"}));
    assert_eq!(a["type"], "ajoutee", "{a}");

    let debut = Instant::now();
    let etat = loop {
        let e = r.echanger(json!({"v":1,"id":format!("e{}", debut.elapsed().as_millis()),"type":"etat","videoId":"jNQXAC9IVRw"}));
        let s = e["video"]["etat"].as_str().unwrap_or("").to_string();
        if s == "rangee" || s == "erreur" || debut.elapsed() > Duration::from_secs(240) {
            break s;
        }
        std::thread::sleep(Duration::from_secs(2));
    };
    let journal = std::fs::read_dir(donnees.join("journal"))
        .map(|d| d.flatten().filter_map(|e| std::fs::read_to_string(e.path()).ok()).collect::<String>())
        .unwrap_or_default();
    println!("{journal}");
    assert_eq!(etat, "rangee", "journal :\n{journal}");

    let fichiers: Vec<String> =
        std::fs::read_dir(&dossier).expect("dossier").flatten().map(|e| e.file_name().to_string_lossy().into_owned()).collect();
    println!("dossier du projet : {fichiers:?}");
    let mp4 = fichiers.iter().find(|f| f.ends_with(".mp4")).expect("un .mp4 rangé");
    assert!(mp4.starts_with("Me at the zoo"), "{mp4}");
    let sources = std::fs::read_to_string(dossier.join("sources.txt")).expect("sources.txt");
    assert!(sources.contains("Me at the zoo") && sources.contains("https://www.youtube.com/watch?v=jNQXAC9IVRw"), "{sources}");
    let travail = dossier.join(".ytd-en-cours");
    let restes: Vec<_> = std::fs::read_dir(&travail).map(|d| d.flatten().collect()).unwrap_or_default();
    assert!(restes.is_empty(), "dossier de travail vide après rangement : {restes:?}");
    assert!(!journal.contains("jNQXAC9IVRw"), "pas d'identifiant de vidéo au journal");

    drop(r);
    drop(_logiciel);
    std::thread::sleep(Duration::from_millis(500));
    let _ = std::fs::remove_dir_all(&donnees);
}
