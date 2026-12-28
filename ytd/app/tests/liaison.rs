//! Lot 2 — la liaison de bout en bout, avec le vrai exécutable : relais lancé comme le ferait Brave, logiciel
//! principal, tube protégé. Garanties G1, G12, G15 ; « une vidéo ajoutée depuis l'extension apparaît dans la file ».
//! Chaque test a son instance d'essai (`YTD_ESSAI`), son dossier et son tube.

use std::io::{Read, Write};
use std::path::PathBuf;
use std::process::{Child, ChildStdin, ChildStdout, Command, Stdio};
use std::sync::mpsc;
use std::time::{Duration, Instant};

use serde_json::{Value, json};

const EXE: &str = env!("CARGO_BIN_EXE_ytd");
const ORIGINE: &str = "chrome-extension://padgpenildahhcohgoicobmgcmgniocp/";

struct Essai {
    suffixe: String,
    dossier: PathBuf,
}

impl Essai {
    fn nouveau(nom: &str) -> Essai {
        let suffixe = format!("{nom}-{}", std::process::id() % 100_000);
        let dossier = PathBuf::from(std::env::var("LOCALAPPDATA").expect("LOCALAPPDATA")).join(format!("YTD-essai-{suffixe}"));
        let _ = std::fs::remove_dir_all(&dossier);
        Essai { suffixe, dossier }
    }

    fn commande(&self) -> Command {
        let mut c = Command::new(EXE);
        c.env("YTD_ESSAI", &self.suffixe);
        c
    }

    /// Le pid du logiciel principal, lu dans le journal (ligne « départ »).
    fn pid_logiciel(&self) -> Option<u32> {
        let d = self.dossier.join("journal");
        for e in std::fs::read_dir(d).ok()?.flatten() {
            let t = std::fs::read_to_string(e.path()).ok()?;
            if let Some(l) = t.lines().find(|l| l.contains("[logiciel ") && l.contains("départ")) {
                let apres = l.split("[logiciel ").nth(1)?;
                return apres.split(']').next()?.trim().parse().ok();
            }
        }
        None
    }

    fn journal(&self) -> String {
        let d = self.dossier.join("journal");
        std::fs::read_dir(d)
            .map(|r| r.flatten().filter_map(|e| std::fs::read_to_string(e.path()).ok()).collect::<Vec<_>>().join("\n"))
            .unwrap_or_default()
    }

    fn preparer_memoire(&self, montages: &std::path::Path) {
        std::fs::create_dir_all(&self.dossier).expect("dossier");
        let m = json!({"version": 1, "reglages": {"dossier_montages": montages.to_string_lossy()}});
        std::fs::write(self.dossier.join("etat.json"), m.to_string()).expect("mémoire");
    }
}

impl Drop for Essai {
    fn drop(&mut self) {
        if let Some(pid) = self.pid_logiciel() {
            let _ = Command::new("taskkill").args(["/F", "/PID", &pid.to_string()]).output();
        }
        std::thread::sleep(Duration::from_millis(300));
        let _ = std::fs::remove_dir_all(&self.dossier);
    }
}

/// Un relais lancé comme par Brave, avec une lecture des réponses bornée dans le temps.
struct Relais {
    enfant: Child,
    entree: ChildStdin,
    reponses: mpsc::Receiver<Value>,
}

impl Relais {
    fn lancer(essai: &Essai, origine: &str) -> Relais {
        let mut enfant = essai
            .commande()
            .arg(origine)
            .arg("--parent-window=0")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .expect("relais");
        let entree = enfant.stdin.take().expect("stdin");
        let sortie = enfant.stdout.take().expect("stdout");
        let (envoi, reponses) = mpsc::channel();
        std::thread::spawn(move || lire_reponses(sortie, envoi));
        Relais { enfant, entree, reponses }
    }

    fn envoyer(&mut self, v: &Value) {
        let corps = v.to_string().into_bytes();
        self.entree.write_all(&(corps.len() as u32).to_le_bytes()).expect("taille");
        self.entree.write_all(&corps).expect("corps");
        self.entree.flush().expect("vidage");
    }

    fn recevoir(&self, delai: Duration) -> Option<Value> {
        self.reponses.recv_timeout(delai).ok()
    }

    fn echanger(&mut self, v: Value) -> Value {
        self.envoyer(&v);
        self.recevoir(Duration::from_secs(15)).expect("réponse du relais")
    }
}

impl Drop for Relais {
    fn drop(&mut self) {
        let _ = self.enfant.kill();
    }
}

fn lire_reponses(mut sortie: ChildStdout, envoi: mpsc::Sender<Value>) {
    loop {
        let mut t = [0u8; 4];
        if sortie.read_exact(&mut t).is_err() {
            return;
        }
        let mut corps = vec![0u8; u32::from_le_bytes(t) as usize];
        if sortie.read_exact(&mut corps).is_err() {
            return;
        }
        let Ok(v) = serde_json::from_slice(&corps) else { return };
        if envoi.send(v).is_err() {
            return;
        }
    }
}

fn attendre(condition: impl Fn() -> bool, delai: Duration) -> bool {
    let debut = Instant::now();
    while debut.elapsed() < delai {
        if condition() {
            return true;
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    false
}

#[test]
fn g1_une_autre_extension_est_refusee() {
    let essai = Essai::nouveau("g1o");
    let mut r = Relais::lancer(&essai, "chrome-extension://aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa/");
    let _ = r.entree.write_all(&[2, 0, 0, 0, b'{', b'}']);
    let fin = {
        let debut = Instant::now();
        loop {
            if let Ok(Some(s)) = r.enfant.try_wait() {
                break !s.success();
            }
            if debut.elapsed() > Duration::from_secs(5) {
                break false;
            }
            std::thread::sleep(Duration::from_millis(50));
        }
    };
    assert!(fin, "le relais doit s'arrêter en échec");
    assert!(r.recevoir(Duration::from_millis(200)).is_none(), "aucune réponse à une autre extension");
}

#[test]
fn logiciel_ferme_puis_lancer_puis_ajouter_de_bout_en_bout() {
    let essai = Essai::nouveau("bout");
    let montages = essai.dossier.join("Montages");
    essai.preparer_memoire(&montages);
    let mut r = Relais::lancer(&essai, ORIGINE);

    let rep = r.echanger(json!({"v":1,"id":"e1","type":"etat"}));
    assert_eq!((rep["type"].as_str(), rep["id"].as_str()), (Some("logiciel_ferme"), Some("e1")));

    r.envoyer(&json!({"v":1,"id":"l1","type":"lancer"}));
    let d = r.recevoir(Duration::from_secs(5)).expect("démarrage");
    assert_eq!(d["type"], "demarrage_en_cours");
    let e = r.recevoir(Duration::from_secs(15)).expect("état après lancement");
    assert_eq!((e["type"].as_str(), e["id"].as_str()), (Some("etat"), Some("l1")));

    let p = r.echanger(json!({"v":1,"id":"c1","type":"creer_projet","nom":"Vidéo 19"}));
    assert_eq!(p["type"], "projet_cree", "{p}");
    assert!(montages.join("Vidéo 19").join("Sources").is_dir(), "dossier créé");
    let a = r.echanger(json!({"v":1,"id":"a1","type":"ajouter","videoId":"dQw4w9WgXcQ","projetId":"p1"}));
    assert_eq!((a["type"].as_str(), a["position"].as_u64()), (Some("ajoutee"), Some(1)), "{a}");
    let e = r.echanger(json!({"v":1,"id":"e2","type":"etat","videoId":"dQw4w9WgXcQ"}));
    assert_eq!(e["video"]["projetId"], "p1");
    assert_eq!(e["projets"][0]["en_cours"], 1);

    // G16 à travers la vraie liaison : même id rejoué → même réponse, une seule ligne.
    let a2 = r.echanger(json!({"v":1,"id":"a1","type":"ajouter","videoId":"dQw4w9WgXcQ","projetId":"p1"}));
    assert_eq!(a2, a);
    // G15 : version inconnue.
    let v = r.echanger(json!({"v":2,"id":"v2","type":"etat"}));
    assert_eq!((v["code"].as_str(), v["id"].as_str()), (Some("version"), Some("v2")));

    // La mémoire est sur disque, et le journal ne contient ni le nom du projet ni l'identifiant de la vidéo.
    let memoire = std::fs::read_to_string(essai.dossier.join("etat.json")).expect("mémoire");
    assert!(memoire.contains("dQw4w9WgXcQ"));
    let j = essai.journal();
    assert!(j.contains("ajouter id a1"));
    assert!(!j.contains("Vidéo 19") && !j.contains("dQw4w9WgXcQ"), "contenu dans le journal :\n{j}");
}

#[test]
fn g12_seconde_instance_reveille_la_premiere_et_s_arrete() {
    let essai = Essai::nouveau("g12");
    let mut premiere = essai.commande().arg("--demarrage").spawn().expect("première");
    assert!(attendre(|| essai.pid_logiciel().is_some(), Duration::from_secs(10)), "première démarrée");
    std::thread::sleep(Duration::from_millis(300));
    let seconde = essai.commande().output().expect("seconde");
    assert!(seconde.status.success());
    assert!(
        attendre(|| essai.journal().contains("effet : ouvrir"), Duration::from_secs(5)),
        "la première a reçu « ouvrir » :\n{}",
        essai.journal()
    );
    // Un lancement avec Windows pendant que ça tourne : s'arrête sans réveiller.
    let n = essai.journal().matches("effet : ouvrir").count();
    assert!(essai.commande().arg("--demarrage").output().expect("troisième").status.success());
    std::thread::sleep(Duration::from_millis(500));
    assert_eq!(essai.journal().matches("effet : ouvrir").count(), n);
    assert!(premiere.try_wait().expect("état").is_none(), "la première tourne toujours");
    let _ = premiere.kill();
    let _ = premiere.wait();
}

#[test]
fn g12_le_relais_ne_prend_pas_le_verrou() {
    let essai = Essai::nouveau("g12r");
    let mut r = Relais::lancer(&essai, ORIGINE);
    let rep = r.echanger(json!({"v":1,"id":"e1","type":"etat"}));
    assert_eq!(rep["type"], "logiciel_ferme");
    // Le relais tourne ; le logiciel principal peut quand même démarrer.
    let mut l = essai.commande().arg("--demarrage").spawn().expect("logiciel");
    assert!(attendre(|| essai.pid_logiciel().is_some(), Duration::from_secs(10)));
    let rep = r.echanger(json!({"v":1,"id":"e2","type":"etat"}));
    assert_eq!(rep["type"], "etat", "le relais se reconnecte au logiciel démarré entre-temps");
    let _ = l.kill();
    let _ = l.wait();
}

#[test]
fn message_trop_gros_refuse_sans_casser_la_liaison() {
    let essai = Essai::nouveau("gros");
    let mut r = Relais::lancer(&essai, ORIGINE);
    let gros = json!({"v":1,"id":"g","type":"etat","bourrage":"x".repeat(1_100_000)});
    let rep = r.echanger(gros);
    assert_eq!(rep["code"], "message_invalide");
    let rep = r.echanger(json!({"v":1,"id":"e1","type":"etat"}));
    assert_eq!(rep["type"], "logiciel_ferme", "la liaison continue");
}

/// G1 : un autre programme qui sert le tube attendu ne reçoit rien du relais.
#[test]
fn g1_faux_serveur_du_tube_ne_recoit_rien() {
    use std::os::windows::io::FromRawHandle;
    use windows::Win32::Storage::FileSystem::{FILE_FLAGS_AND_ATTRIBUTES, PIPE_ACCESS_DUPLEX};
    use windows::Win32::System::Pipes::{ConnectNamedPipe, CreateNamedPipeW, PIPE_TYPE_BYTE, PIPE_WAIT};
    use windows::core::HSTRING;

    let essai = Essai::nouveau("g1f");
    let sid = String::from_utf8_lossy(&Command::new("whoami").arg("/user").arg("/fo").arg("csv").arg("/nh").output().expect("whoami").stdout)
        .trim()
        .rsplit(',')
        .next()
        .expect("sid")
        .trim_matches('"')
        .to_string();
    let nom = format!(r"\\.\pipe\ytd-{sid}-essai-{}", essai.suffixe);
    let h = unsafe {
        CreateNamedPipeW(&HSTRING::from(nom), FILE_FLAGS_AND_ATTRIBUTES(PIPE_ACCESS_DUPLEX.0), PIPE_TYPE_BYTE | PIPE_WAIT, 1, 4096, 4096, 0, None)
    };
    assert!(!h.is_invalid(), "faux tube");
    let (envoi, recu) = mpsc::channel::<usize>();
    let adresse = h.0 as usize;
    std::thread::spawn(move || {
        let h = windows::Win32::Foundation::HANDLE(adresse as *mut _);
        let _ = unsafe { ConnectNamedPipe(h, None) };
        let mut f = unsafe { std::fs::File::from_raw_handle(h.0) };
        let mut tampon = [0u8; 64];
        let n = f.read(&mut tampon).unwrap_or(0);
        let _ = envoi.send(n);
    });
    let mut r = Relais::lancer(&essai, ORIGINE);
    let rep = r.echanger(json!({"v":1,"id":"e1","type":"etat"}));
    assert_eq!(rep["type"], "logiciel_injoignable", "{rep}");
    assert_eq!(recu.recv_timeout(Duration::from_secs(5)).unwrap_or(0), 0, "le faux serveur n'a rien reçu");
}
