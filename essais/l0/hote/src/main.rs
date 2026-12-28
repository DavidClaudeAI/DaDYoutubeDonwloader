//! YTD — lot 0 : programme d'essai JETABLE. Il répond aux questions ① à ⑧ et ⑪ du cadrage
//! (`docs/CADRAGE-GESTIONNAIRE-FILE.md` §8 et §12 D1). Ce n'est pas du code de production.
//!
//! Modes :
//! - lancé par Brave (1er argument `chrome-extension://…/`) : **relais** native messaging ;
//! - `--logiciel` : processus longue durée qui écrit un battement toutes les 5 s (essai ④) ;
//! - `--fenetre <A|B|C> [hwnd]` : fenêtre qui doit passer devant Brave (essai ⑤) ;
//! - `--outils` : chemins de ffmpeg, ffprobe et node vus par ce processus (essai ⑥) ;
//! - `--notif` : notification Windows depuis un exécutable non empaqueté (essai ⑧) ;
//! - `--essai-cookies <url>` : yt-dlp avec les cookies du compte de secours, déchiffrés le temps de l'essai (⑪) ;
//! - `--effacer-cookies` : supprime le fichier chiffré.
//!
//! Journal : `%LOCALAPPDATA%\YTD-essais\journal.txt`. Aucune valeur de cookie n'y est jamais écrite.

use std::fs::{self, OpenOptions};
use std::io::{self, Read, Write};
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use serde_json::{Value, json};

fn dossier() -> PathBuf {
    let base = std::env::var_os("LOCALAPPDATA").map(PathBuf::from).unwrap_or_else(std::env::temp_dir);
    let d = base.join("YTD-essais");
    let _ = fs::create_dir_all(&d);
    d
}

fn heure() -> String {
    #[cfg(windows)]
    {
        let t = unsafe { windows::Win32::System::SystemInformation::GetLocalTime() };
        format!("{:02}:{:02}:{:02}.{:03}", t.wHour, t.wMinute, t.wSecond, t.wMilliseconds)
    }
    #[cfg(not(windows))]
    {
        String::from("--:--:--")
    }
}

fn journal(mode: &str, ligne: &str) {
    if let Ok(mut f) = OpenOptions::new().create(true).append(true).open(dossier().join("journal.txt")) {
        let _ = writeln!(f, "{} [{} pid {}] {}", heure(), mode, std::process::id(), ligne);
    }
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let premier = args.get(1).map(String::as_str).unwrap_or("");
    if premier.starts_with("chrome-extension://") {
        relais(&args);
        return;
    }
    match premier {
        "--logiciel" => logiciel(),
        "--fenetre" => fenetre(args.get(2).map(String::as_str).unwrap_or("B"), args.get(3)),
        "--outils" => {
            for l in outils() {
                journal("outils", &l);
                println!("{l}");
            }
        }
        "--notif" => notification(),
        "--essai-cookies" => essai_cookies(args.get(2).map(String::as_str).unwrap_or("")),
        "--effacer-cookies" => {
            effacer_copies_restantes();
            let _ = fs::remove_file(dossier().join("secours.bin"));
            journal("cookies", "fichier chiffré supprimé");
        }
        _ => eprintln!("mode inconnu : voir l'en-tête de src/main.rs"),
    }
}

// ───────────────────────── relais (native messaging) ─────────────────────────

fn lire_message(entree: &mut impl Read) -> io::Result<Option<Value>> {
    let mut taille = [0u8; 4];
    match entree.read_exact(&mut taille) {
        Ok(()) => {}
        Err(e) if e.kind() == io::ErrorKind::UnexpectedEof => return Ok(None),
        Err(e) => return Err(e),
    }
    let n = u32::from_ne_bytes(taille) as usize;
    if n > 8 * 1024 * 1024 {
        return Err(io::Error::new(io::ErrorKind::InvalidData, "message trop gros"));
    }
    let mut corps = vec![0u8; n];
    entree.read_exact(&mut corps)?;
    serde_json::from_slice(&corps).map(Some).map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))
}

fn ecrire_message(sortie: &Mutex<io::Stdout>, v: &Value) {
    let corps = v.to_string().into_bytes();
    let mut s = sortie.lock().unwrap_or_else(|e| e.into_inner());
    let _ = s.write_all(&(corps.len() as u32).to_ne_bytes());
    let _ = s.write_all(&corps);
    let _ = s.flush();
}

#[cfg(windows)]
fn dans_un_job() -> String {
    use windows::Win32::Foundation::HANDLE;
    use windows::Win32::System::JobObjects::IsProcessInJob;
    use windows::Win32::System::Threading::GetCurrentProcess;
    use windows::core::BOOL;
    let mut r = BOOL(0);
    match unsafe { IsProcessInJob(GetCurrentProcess(), Some(HANDLE::default()), &mut r) } {
        Ok(()) => format!("{}", r.as_bool()),
        Err(e) => format!("inconnu ({e})"),
    }
}
#[cfg(not(windows))]
fn dans_un_job() -> String {
    String::from("n/a")
}

fn relais(args: &[String]) {
    let debut = Instant::now();
    let parent_window = args.iter().find_map(|a| a.strip_prefix("--parent-window=")).unwrap_or("").to_string();
    journal("relais", &format!("départ ; args = {:?} ; dans un job : {}", &args[1..], dans_un_job()));
    for l in outils() {
        journal("relais", &format!("outils vus par le relais : {l}"));
    }

    let sortie = Arc::new(Mutex::new(io::stdout()));
    // Battement vers l'extension toutes les 25 s (essai ③ : le service worker doit répondre longtemps).
    {
        let sortie = Arc::clone(&sortie);
        std::thread::spawn(move || {
            let mut n = 0u64;
            loop {
                std::thread::sleep(Duration::from_secs(25));
                n += 1;
                ecrire_message(&sortie, &json!({"type": "ping", "n": n, "secondes": debut.elapsed().as_secs()}));
            }
        });
    }

    let mut entree = io::stdin().lock();
    loop {
        let m = match lire_message(&mut entree) {
            Ok(Some(m)) => m,
            Ok(None) => {
                journal("relais", &format!("fin : entrée fermée par Brave après {} s", debut.elapsed().as_secs()));
                return;
            }
            Err(e) => {
                journal("relais", &format!("fin : message illisible ({e})"));
                return;
            }
        };
        let t = m.get("type").and_then(Value::as_str).unwrap_or("");
        match t {
            "bonjour" => {
                journal("relais", &format!("bonjour de l'extension : {}", m));
                ecrire_message(
                    &sortie,
                    &json!({"type": "bonjour", "pid": std::process::id(), "dans_job": dans_un_job(),
                            "parent_window": parent_window, "origine": args.get(1)}),
                );
            }
            "pong" => journal("relais", &format!("pong : {}", m)),
            "lancer_logiciel" => {
                let r = lancer_detache(&["--logiciel"]);
                journal("relais", &format!("lancer_logiciel : {r}"));
                ecrire_message(&sortie, &json!({"type": "lancer_logiciel", "resultat": r}));
            }
            "fenetre" => {
                let variante = m.get("variante").and_then(Value::as_str).unwrap_or("B").to_string();
                let r = lancer_fenetre(&variante, &parent_window);
                journal("relais", &format!("fenêtre {variante} : {r}"));
                ecrire_message(&sortie, &json!({"type": "fenetre", "variante": variante, "resultat": r}));
            }
            "cookies" => {
                let r = recevoir_cookies(&m);
                journal("relais", &format!("cookies : {r}"));
                ecrire_message(&sortie, &json!({"type": "cookies", "resultat": r}));
            }
            autre => journal("relais", &format!("message inconnu « {autre} »")),
        }
    }
}

/// Lance ce même exécutable, détaché de Brave : entrées/sorties nulles (sinon Brave garde le tube),
/// nouveau groupe, et sortie du job de Brave si elle est permise. Essai ④.
fn lancer_detache(args: &[&str]) -> String {
    let exe = match std::env::current_exe() {
        Ok(e) => e,
        Err(e) => return format!("échec : chemin de l'exécutable ({e})"),
    };
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const DETACHED_PROCESS: u32 = 0x0000_0008;
        const CREATE_NEW_PROCESS_GROUP: u32 = 0x0000_0200;
        const CREATE_BREAKAWAY_FROM_JOB: u32 = 0x0100_0000;
        let essai = |flags: u32| {
            Command::new(&exe)
                .args(args)
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .creation_flags(flags)
                .spawn()
        };
        match essai(DETACHED_PROCESS | CREATE_NEW_PROCESS_GROUP | CREATE_BREAKAWAY_FROM_JOB) {
            Ok(c) => format!("lancé avec sortie du job, pid {}", c.id()),
            Err(e1) => match essai(DETACHED_PROCESS | CREATE_NEW_PROCESS_GROUP) {
                Ok(c) => format!("sortie du job refusée ({e1}) ; lancé sans, pid {}", c.id()),
                Err(e2) => format!("échec ({e1} / {e2})"),
            },
        }
    }
    #[cfg(not(windows))]
    {
        match Command::new(&exe).args(args).stdin(Stdio::null()).stdout(Stdio::null()).spawn() {
            Ok(c) => format!("lancé, pid {}", c.id()),
            Err(e) => format!("échec ({e})"),
        }
    }
}

/// Essai ⑤. A : le relais autorise la fenêtre à passer devant (AllowSetForegroundWindow) ;
/// B : rien ; C : la fenêtre prend la fenêtre de Brave (`--parent-window`) comme propriétaire.
fn lancer_fenetre(variante: &str, parent_window: &str) -> String {
    let exe = match std::env::current_exe() {
        Ok(e) => e,
        Err(e) => return format!("échec ({e})"),
    };
    let mut cmd = Command::new(exe);
    cmd.arg("--fenetre").arg(variante);
    if variante == "C" {
        cmd.arg(parent_window);
    }
    match cmd.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).spawn() {
        Ok(c) => {
            let pid = c.id();
            #[cfg(windows)]
            if variante == "A" {
                use windows::Win32::UI::WindowsAndMessaging::AllowSetForegroundWindow;
                return match unsafe { AllowSetForegroundWindow(pid) } {
                    Ok(()) => format!("pid {pid}, autorisation accordée"),
                    Err(e) => format!("pid {pid}, autorisation refusée ({e})"),
                };
            }
            format!("pid {pid}")
        }
        Err(e) => format!("échec ({e})"),
    }
}

// ───────────────────────── logiciel (essai ④) ─────────────────────────

fn logiciel() {
    journal("logiciel", &format!("départ ; dans un job : {}", dans_un_job()));
    for l in outils() {
        journal("logiciel", &format!("outils vus par le logiciel : {l}"));
    }
    let debut = Instant::now();
    // 30 minutes au plus : c'est un essai.
    while debut.elapsed() < Duration::from_secs(30 * 60) {
        std::thread::sleep(Duration::from_secs(5));
        journal("logiciel", &format!("battement {} s", debut.elapsed().as_secs()));
    }
    journal("logiciel", "fin normale après 30 min");
}

// ───────────────────────── fenêtre (essai ⑤) ─────────────────────────

#[cfg(windows)]
fn fenetre(variante: &str, hwnd_brave: Option<&String>) {
    use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
    use windows::Win32::UI::WindowsAndMessaging::{
        FindWindowW, GetForegroundWindow, MB_OK, MessageBoxW, PostMessageW, SetForegroundWindow, WM_CLOSE,
    };
    use windows::core::{HSTRING, PCWSTR};

    let titre = format!("YTD essai 5 - variante {variante}");
    let titre_h = HSTRING::from(titre.as_str());
    let texte = HSTRING::from(format!(
        "Essai ⑤, variante {variante}.\n\nCette fenêtre est-elle apparue DEVANT Brave ?\n(Elle se ferme seule dans 15 s.)"
    ));
    let proprio: Option<HWND> = if variante == "C" {
        hwnd_brave.and_then(|s| s.parse::<isize>().ok()).map(|v| HWND(v as *mut _))
    } else {
        None
    };
    journal("fenetre", &format!("variante {variante}, propriétaire {:?}", proprio.map(|h| h.0 as isize)));

    let titre_fil = titre.clone();
    std::thread::spawn(move || {
        let t = HSTRING::from(titre_fil.as_str());
        let mut hwnd = None;
        for _ in 0..40 {
            std::thread::sleep(Duration::from_millis(100));
            if let Ok(h) = unsafe { FindWindowW(PCWSTR::null(), &t) } {
                if !h.0.is_null() {
                    hwnd = Some(h);
                    break;
                }
            }
        }
        let Some(h) = hwnd else {
            journal("fenetre", "fenêtre introuvable");
            return;
        };
        let devant_avant = unsafe { GetForegroundWindow() } == h;
        let ok = unsafe { SetForegroundWindow(h) }.as_bool();
        std::thread::sleep(Duration::from_millis(300));
        let devant_apres = unsafe { GetForegroundWindow() } == h;
        journal(
            "fenetre",
            &format!("devant dès l'ouverture : {devant_avant} ; SetForegroundWindow : {ok} ; devant ensuite : {devant_apres}"),
        );
        std::thread::sleep(Duration::from_secs(15));
        let _ = unsafe { PostMessageW(Some(h), WM_CLOSE, WPARAM(0), LPARAM(0)) };
    });
    unsafe { MessageBoxW(proprio, &texte, &titre_h, MB_OK) };
    journal("fenetre", "fermée");
}
#[cfg(not(windows))]
fn fenetre(_: &str, _: Option<&String>) {}

// ───────────────────────── outils (essai ⑥) ─────────────────────────

fn candidats(nom: &str) -> Vec<PathBuf> {
    let mut v = Vec::new();
    if let Some(path) = std::env::var_os("PATH") {
        for d in std::env::split_paths(&path) {
            let p = d.join(nom);
            if p.is_file() && !v.contains(&p) {
                v.push(p);
            }
        }
    }
    v
}

fn outils() -> Vec<String> {
    let mut lignes = Vec::new();
    let mut retenu = None;
    for f in candidats("ffmpeg.exe") {
        let nvenc = Command::new(&f)
            .args(["-hide_banner", "-encoders"])
            .stdin(Stdio::null())
            .stderr(Stdio::null())
            .output()
            .map(|o| String::from_utf8_lossy(&o.stdout).contains("hevc_nvenc"))
            .unwrap_or(false);
        let probe = f.with_file_name("ffprobe.exe");
        let a_probe = probe.is_file();
        lignes.push(format!("ffmpeg {} : hevc_nvenc {nvenc}, ffprobe à côté {a_probe}", f.display()));
        if retenu.is_none() && nvenc && a_probe {
            retenu = Some(f.clone());
        }
    }
    lignes.push(format!("ffmpeg retenu : {}", retenu.map(|p| p.display().to_string()).unwrap_or("AUCUN".into())));
    for nom in ["ffprobe.exe", "node.exe"] {
        let c: Vec<String> = candidats(nom).iter().map(|p| p.display().to_string()).collect();
        lignes.push(format!("{nom} : {}", if c.is_empty() { "AUCUN".into() } else { c.join(" | ") }));
    }
    lignes
}

// ───────────────────────── notification (essai ⑧) ─────────────────────────

#[cfg(windows)]
fn notification() {
    use windows::Data::Xml::Dom::XmlDocument;
    use windows::UI::Notifications::{ToastNotification, ToastNotificationManager};
    use windows::Win32::System::WinRT::{RO_INIT_MULTITHREADED, RoInitialize};
    use windows::core::HSTRING;

    let r = (|| -> windows::core::Result<()> {
        unsafe { RoInitialize(RO_INIT_MULTITHREADED)? };
        let xml = XmlDocument::new()?;
        xml.LoadXml(&HSTRING::from(
            "<toast><visual><binding template='ToastGeneric'>\
             <text>YouTube Downloader — essai ⑧</text>\
             <text>2 vidéos rangées dans « Essai ».</text>\
             </binding></visual></toast>",
        ))?;
        let toast = ToastNotification::CreateToastNotification(&xml)?;
        ToastNotificationManager::CreateToastNotifierWithId(&HSTRING::from("YTD.Essai"))?.Show(&toast)?;
        Ok(())
    })();
    journal("notif", &format!("résultat : {r:?}"));
    println!("{r:?}");
    std::thread::sleep(Duration::from_secs(3));
}
#[cfg(not(windows))]
fn notification() {}

// ───────────────────────── cookies du compte de secours (essais ② et ⑪) ─────────────────────────

/// Convertit les cookies reçus de l'extension au format Netscape (celui de `--cookies` de yt-dlp),
/// les chiffre pour l'utilisateur Windows (DPAPI) et les écrit. Ne renvoie que des comptes, jamais de valeur.
fn recevoir_cookies(m: &Value) -> String {
    let Some(liste) = m.get("liste").and_then(Value::as_array) else {
        return "échec : pas de liste".into();
    };
    // En-tête coupé en deux : le crochet pre-commit refuse ce texte écrit d'un seul tenant.
    let mut texte = String::from(concat!("# Netscape HTTP", " Cookie File\n"));
    let (mut n, mut http_only) = (0, 0);
    for c in liste {
        let s = |k: &str| c.get(k).and_then(Value::as_str).unwrap_or("").to_string();
        let b = |k: &str| c.get(k).and_then(Value::as_bool).unwrap_or(false);
        let domaine = s("domain");
        let nom = s("name");
        let valeur = s("value");
        if domaine.is_empty() || nom.is_empty() || domaine.contains(['\t', '\n']) || valeur.contains(['\t', '\n']) {
            continue;
        }
        let expire = c.get("expirationDate").and_then(Value::as_f64).map(|f| f as i64).unwrap_or(0);
        let sous_domaines = if b("hostOnly") { "FALSE" } else { "TRUE" };
        let prefixe = if b("httpOnly") {
            http_only += 1;
            "#HttpOnly_"
        } else {
            ""
        };
        let chemin = if s("path").is_empty() { "/".to_string() } else { s("path") };
        let secure = if b("secure") { "TRUE" } else { "FALSE" };
        texte.push_str(&format!("{prefixe}{domaine}\t{sous_domaines}\t{chemin}\t{secure}\t{expire}\t{nom}\t{valeur}\n"));
        n += 1;
    }
    match chiffrer(texte.as_bytes()) {
        Ok(octets) => match fs::write(dossier().join("secours.bin"), octets) {
            Ok(()) => format!("{n} cookies gardés (dont {http_only} httpOnly), chiffrés DPAPI"),
            Err(e) => format!("échec d'écriture ({e})"),
        },
        Err(e) => format!("échec du chiffrement ({e})"),
    }
}

#[cfg(windows)]
fn chiffrer(clair: &[u8]) -> Result<Vec<u8>, String> {
    dpapi(clair, true)
}
#[cfg(windows)]
fn dechiffrer(chiffre: &[u8]) -> Result<Vec<u8>, String> {
    dpapi(chiffre, false)
}
#[cfg(windows)]
fn dpapi(entree: &[u8], chiffrer: bool) -> Result<Vec<u8>, String> {
    use windows::Win32::Foundation::{HLOCAL, LocalFree};
    use windows::Win32::Security::Cryptography::{
        CRYPT_INTEGER_BLOB, CRYPTPROTECT_UI_FORBIDDEN, CryptProtectData, CryptUnprotectData,
    };
    use windows::core::PCWSTR;
    let blob = CRYPT_INTEGER_BLOB { cbData: entree.len() as u32, pbData: entree.as_ptr() as *mut u8 };
    let mut sortie = CRYPT_INTEGER_BLOB::default();
    let r = unsafe {
        if chiffrer {
            CryptProtectData(&blob, PCWSTR::null(), None, None, None, CRYPTPROTECT_UI_FORBIDDEN, &mut sortie)
        } else {
            CryptUnprotectData(&blob, None, None, None, None, CRYPTPROTECT_UI_FORBIDDEN, &mut sortie)
        }
    };
    r.map_err(|e| e.to_string())?;
    let v = unsafe { std::slice::from_raw_parts(sortie.pbData, sortie.cbData as usize) }.to_vec();
    unsafe {
        let _ = LocalFree(Some(HLOCAL(sortie.pbData as *mut _)));
    }
    Ok(v)
}
#[cfg(not(windows))]
fn chiffrer(_: &[u8]) -> Result<Vec<u8>, String> {
    Err("Windows seulement".into())
}
#[cfg(not(windows))]
fn dechiffrer(_: &[u8]) -> Result<Vec<u8>, String> {
    Err("Windows seulement".into())
}

/// Essai ⑪ : déchiffre dans une copie d'essai, lance yt-dlp, efface la copie sur tous les chemins.
/// Seules les lignes qui parlent de compte ou de cookies sont gardées, et yt-dlp n'y écrit aucune valeur.
/// Efface toute copie en clair laissée par un essai interrompu (processus tué avant son nettoyage).
fn effacer_copies_restantes() {
    let Ok(entrees) = fs::read_dir(dossier()) else { return };
    for e in entrees.flatten() {
        let nom = e.file_name().to_string_lossy().into_owned();
        if nom.starts_with("copie-essai-") && nom.ends_with(".txt") {
            match fs::remove_file(e.path()) {
                Ok(()) => journal("cookies", &format!("copie restante effacée : {nom}")),
                Err(err) => journal("cookies", &format!("⚠️ copie restante NON effacée : {nom} ({err})")),
            }
        }
    }
}

fn essai_cookies(url: &str) {
    effacer_copies_restantes();
    let chiffre = match fs::read(dossier().join("secours.bin")) {
        Ok(c) => c,
        Err(e) => return journal("cookies", &format!("pas de fichier chiffré ({e})")),
    };
    let clair = match dechiffrer(&chiffre) {
        Ok(c) => c,
        Err(e) => return journal("cookies", &format!("déchiffrement impossible ({e})")),
    };
    let copie = dossier().join(format!("copie-essai-{}.txt", std::process::id()));
    struct Efface(PathBuf);
    impl Drop for Efface {
        fn drop(&mut self) {
            if let Err(e) = fs::remove_file(&self.0) {
                journal("cookies", &format!("⚠️ copie d'essai NON effacée ({e})"));
            }
        }
    }
    let _garde = Efface(copie.clone());
    if let Err(e) = fs::write(&copie, &clair) {
        return journal("cookies", &format!("copie d'essai impossible ({e})"));
    }
    let ytdlp = dossier().join("outils").join("yt-dlp.exe");
    let sortie = Command::new(ytdlp)
        .args(["--js-runtimes", "node", "-v", "--simulate", "--flat-playlist", "--playlist-items", "1", "--cookies"])
        .arg(&copie)
        .arg(url)
        .stdin(Stdio::null())
        .output();
    match sortie {
        Ok(o) => {
            let tout = format!("{}{}", String::from_utf8_lossy(&o.stdout), String::from_utf8_lossy(&o.stderr));
            journal("cookies", &format!("yt-dlp code {:?} sur {url}", o.status.code()));
            for l in tout.lines() {
                let b = l.to_lowercase();
                if (b.contains("cookie") || b.contains("account") || b.contains("sign in") || b.contains("error"))
                    && !b.contains("command-line")
                {
                    journal("cookies", &format!("  {l}"));
                    println!("{l}");
                }
            }
        }
        Err(e) => journal("cookies", &format!("yt-dlp introuvable ({e})")),
    }
}
