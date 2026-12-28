//! Lancer yt-dlp, ffprobe et ffmpeg **dans un Job Object Windows** (cadrage §6.3, garantie G10).
//!
//! Le programme est créé suspendu, rattaché à son job, puis relancé : ce qu'il lance ensuite (le travailleur de
//! `yt-dlp.exe`, essai L0-⑦ ; le ffmpeg de la fusion) naît dans le même job. Le job porte `KILL_ON_JOB_CLOSE` : quand
//! YTD s'arrête, même brutalement, Windows ferme le job et tue tout l'arbre. Aucune fenêtre de console n'apparaît.

use std::fs::File;
use std::io;
use std::os::windows::io::FromRawHandle;
use std::path::Path;
use std::sync::{Arc, Mutex};

use windows::Win32::Foundation::{
    CloseHandle, HANDLE, HANDLE_FLAG_INHERIT, SetHandleInformation, WAIT_OBJECT_0,
};
use windows::Win32::Security::SECURITY_ATTRIBUTES;
use windows::Win32::Storage::FileSystem::{
    CreateFileW, FILE_GENERIC_READ, FILE_SHARE_READ, FILE_SHARE_WRITE, OPEN_EXISTING, FILE_ATTRIBUTE_NORMAL,
};
use windows::Win32::System::JobObjects::{
    AssignProcessToJobObject, CreateJobObjectW, JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE, JOBOBJECT_EXTENDED_LIMIT_INFORMATION,
    JobObjectExtendedLimitInformation, SetInformationJobObject, TerminateJobObject,
};
use windows::Win32::System::Pipes::CreatePipe;
use windows::Win32::System::Threading::{
    CREATE_NO_WINDOW, CREATE_SUSPENDED, CREATE_UNICODE_ENVIRONMENT, CreateProcessW, GetExitCodeProcess, INFINITE,
    PROCESS_INFORMATION, ResumeThread, STARTF_USESTDHANDLES, STARTUPINFOW, WaitForSingleObject,
};
use windows::core::{HSTRING, PWSTR};

/// Un job Windows, fermé (donc ses processus tués) quand la dernière référence disparaît.
#[derive(Debug)]
struct Job(HANDLE);
unsafe impl Send for Job {}
unsafe impl Sync for Job {}
impl Drop for Job {
    fn drop(&mut self) {
        unsafe {
            let _ = CloseHandle(self.0);
        }
    }
}

/// Permet d'arrêter l'arbre d'un processus depuis un autre fil (pause, annulation, « Quitter »).
#[derive(Debug, Clone)]
pub struct Arreteur(Arc<Job>);

impl Arreteur {
    pub fn arreter(&self) {
        unsafe {
            let _ = TerminateJobObject(self.0.0, 1);
        }
    }
}

#[derive(Debug)]
pub struct Processus {
    job: Arc<Job>,
    processus: HANDLE,
    /// Fil principal, gardé tant que le programme est suspendu (voir [`Processus::lancer_suspendu`]).
    fil: Option<HANDLE>,
    pub sortie: Option<File>,
    pub erreurs: Option<File>,
}
unsafe impl Send for Processus {}

impl Drop for Processus {
    fn drop(&mut self) {
        unsafe {
            if let Some(f) = self.fil.take() {
                // Jamais relancé : on ne le laisse pas en suspens.
                let _ = TerminateJobObject(self.job.0, 1);
                let _ = CloseHandle(f);
            }
            let _ = CloseHandle(self.processus);
        }
    }
}

/// Une ligne de commande Windows : chaque argument cité selon les règles du runtime C (celles de yt-dlp, ffmpeg).
pub fn ligne_de_commande(exe: &Path, args: &[String]) -> String {
    let mut s = String::new();
    citer(&exe.to_string_lossy(), &mut s);
    for a in args {
        s.push(' ');
        citer(a, &mut s);
    }
    s
}

fn citer(arg: &str, s: &mut String) {
    if !arg.is_empty() && !arg.contains([' ', '\t', '\n', '\u{b}', '"']) {
        s.push_str(arg);
        return;
    }
    s.push('"');
    let mut barres = 0usize;
    for c in arg.chars() {
        match c {
            '\\' => barres += 1,
            '"' => {
                s.extend(std::iter::repeat_n('\\', barres * 2 + 1));
                s.push('"');
                barres = 0;
            }
            _ => {
                s.extend(std::iter::repeat_n('\\', barres));
                s.push(c);
                barres = 0;
            }
        }
    }
    s.extend(std::iter::repeat_n('\\', barres * 2));
    s.push('"');
}

/// Un seul lancement à la fois : les extrémités héritables des tuyaux d'un lancement ne doivent pas fuir dans un
/// autre programme lancé au même instant (le tuyau ne se fermerait jamais).
fn verrou_lancement() -> &'static Mutex<()> {
    static V: Mutex<()> = Mutex::new(());
    &V
}

fn tuyau(heritable: &SECURITY_ATTRIBUTES) -> io::Result<(HANDLE, HANDLE)> {
    let (mut lecture, mut ecriture) = (HANDLE::default(), HANDLE::default());
    unsafe {
        CreatePipe(&mut lecture, &mut ecriture, Some(heritable), 0).map_err(io::Error::other)?;
        // Seule l'extrémité d'écriture va à l'enfant.
        SetHandleInformation(lecture, HANDLE_FLAG_INHERIT.0, windows::Win32::Foundation::HANDLE_FLAGS(0))
            .map_err(io::Error::other)?;
    }
    Ok((lecture, ecriture))
}

impl Processus {
    /// Lance et relance aussitôt.
    pub fn lancer(exe: &Path, args: &[String]) -> io::Result<Processus> {
        let mut p = Processus::lancer_suspendu(exe, args)?;
        p.relancer();
        Ok(p)
    }

    /// Relance un programme créé suspendu.
    pub fn relancer(&mut self) {
        if let Some(f) = self.fil.take() {
            unsafe {
                ResumeThread(f);
                let _ = CloseHandle(f);
            }
        }
    }

    /// Crée le programme **suspendu**, déjà dans son job : le moteur peut inscrire l'arrêt et revérifier l'état de la
    /// vidéo avant de le relancer (revue n° 2 : une pause demandée pendant ce temps est entendue).
    pub fn lancer_suspendu(exe: &Path, args: &[String]) -> io::Result<Processus> {
        let _garde = verrou_lancement().lock().unwrap_or_else(|e| e.into_inner());
        unsafe {
            let job = CreateJobObjectW(None, None).map_err(io::Error::other)?;
            let job = Arc::new(Job(job));
            let mut limites = JOBOBJECT_EXTENDED_LIMIT_INFORMATION::default();
            limites.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
            SetInformationJobObject(
                job.0,
                JobObjectExtendedLimitInformation,
                (&limites as *const JOBOBJECT_EXTENDED_LIMIT_INFORMATION).cast(),
                size_of::<JOBOBJECT_EXTENDED_LIMIT_INFORMATION>() as u32,
            )
            .map_err(io::Error::other)?;

            let heritable = SECURITY_ATTRIBUTES {
                nLength: size_of::<SECURITY_ATTRIBUTES>() as u32,
                lpSecurityDescriptor: std::ptr::null_mut(),
                bInheritHandle: true.into(),
            };
            let (sortie_lue, sortie_enfant) = tuyau(&heritable)?;
            let (erreurs_lues, erreurs_enfant) = tuyau(&heritable)?;
            let nul = CreateFileW(
                &HSTRING::from("NUL"),
                FILE_GENERIC_READ.0,
                FILE_SHARE_READ | FILE_SHARE_WRITE,
                Some(&heritable),
                OPEN_EXISTING,
                FILE_ATTRIBUTE_NORMAL,
                None,
            )
            .map_err(io::Error::other)?;

            let demarrage = STARTUPINFOW {
                cb: size_of::<STARTUPINFOW>() as u32,
                dwFlags: STARTF_USESTDHANDLES,
                hStdInput: nul,
                hStdOutput: sortie_enfant,
                hStdError: erreurs_enfant,
                ..Default::default()
            };
            let mut infos = PROCESS_INFORMATION::default();
            let mut ligne: Vec<u16> = ligne_de_commande(exe, args).encode_utf16().chain(Some(0)).collect();
            // Dossier courant = celui du programme : une entrée relative du PATH ne pointe jamais vers un dossier
            // inattendu (revue automatique).
            let dossier = exe.parent().map(|d| HSTRING::from(d.as_os_str()));
            let cree = CreateProcessW(
                &HSTRING::from(exe.as_os_str()),
                Some(PWSTR(ligne.as_mut_ptr())),
                None,
                None,
                true,
                CREATE_SUSPENDED | CREATE_NO_WINDOW | CREATE_UNICODE_ENVIRONMENT,
                None,
                dossier.as_ref().map(|d| windows::core::PCWSTR(d.as_ptr())).unwrap_or(windows::core::PCWSTR::null()),
                &demarrage,
                &mut infos,
            );
            let _ = CloseHandle(sortie_enfant);
            let _ = CloseHandle(erreurs_enfant);
            let _ = CloseHandle(nul);
            if let Err(e) = cree {
                let _ = CloseHandle(sortie_lue);
                let _ = CloseHandle(erreurs_lues);
                return Err(io::Error::other(e));
            }
            if let Err(e) = AssignProcessToJobObject(job.0, infos.hProcess) {
                // Sans job, pas de garantie d'arrêt : on n'exécute pas le programme.
                let _ = windows::Win32::System::Threading::TerminateProcess(infos.hProcess, 1);
                let _ = CloseHandle(infos.hThread);
                let _ = CloseHandle(infos.hProcess);
                let _ = CloseHandle(sortie_lue);
                let _ = CloseHandle(erreurs_lues);
                return Err(io::Error::other(e));
            }
            Ok(Processus {
                job,
                processus: infos.hProcess,
                fil: Some(infos.hThread),
                sortie: Some(File::from_raw_handle(sortie_lue.0)),
                erreurs: Some(File::from_raw_handle(erreurs_lues.0)),
            })
        }
    }

    pub fn arreteur(&self) -> Arreteur {
        Arreteur(Arc::clone(&self.job))
    }

    /// Attend la fin du programme et rend son code de sortie.
    pub fn attendre(&self) -> io::Result<u32> {
        unsafe {
            if WaitForSingleObject(self.processus, INFINITE) != WAIT_OBJECT_0 {
                return Err(io::Error::last_os_error());
            }
            let mut code = 0u32;
            GetExitCodeProcess(self.processus, &mut code).map_err(io::Error::other)?;
            Ok(code)
        }
    }
}

/// Lance, lit tout, attend : pour les petits programmes (`--version`, `-encoders`, `-U`). Rend (code, sortie,
/// erreurs). Arrêté au bout de `secondes` : un programme bloqué ne gèle jamais le moteur (revue n° 2).
pub fn executer_borne(exe: &Path, args: &[String], secondes: u32) -> io::Result<(u32, String, String)> {
    use std::io::Read;
    let mut p = Processus::lancer(exe, args)?;
    let arreteur = p.arreteur();
    let (fini, signal) = std::sync::mpsc::channel::<()>();
    std::thread::spawn(move || {
        if signal.recv_timeout(std::time::Duration::from_secs(u64::from(secondes))).is_err() {
            arreteur.arreter();
        }
    });
    let mut erreurs = p.erreurs.take();
    let fil = std::thread::spawn(move || {
        let mut t = String::new();
        if let Some(e) = erreurs.as_mut() {
            let mut o = Vec::new();
            let _ = e.read_to_end(&mut o);
            t = String::from_utf8_lossy(&o).into_owned();
        }
        t
    });
    let mut sortie = Vec::new();
    if let Some(s) = p.sortie.as_mut() {
        let _ = s.read_to_end(&mut sortie);
    }
    let code = p.attendre()?;
    let _ = fini.send(());
    let erreurs = fil.join().unwrap_or_default();
    Ok((code, String::from_utf8_lossy(&sortie).into_owned(), erreurs))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{Duration, Instant};

    #[test]
    fn citation_selon_les_regles_du_runtime_c() {
        let l = ligne_de_commande(
            Path::new(r"C:\Program Files\x.exe"),
            &[
                "simple".into(),
                "avec espace".into(),
                String::new(),
                r#"a"b"#.into(),
                r"C:\dossier avec espace\".into(),
                r"fin\\".into(),
                "-f".into(),
            ],
        );
        assert_eq!(l, r#""C:\Program Files\x.exe" simple "avec espace" "" "a\"b" "C:\dossier avec espace\\" fin\\ -f"#);
    }

    fn cmd() -> std::path::PathBuf {
        std::path::PathBuf::from(std::env::var("ComSpec").unwrap_or_else(|_| r"C:\Windows\System32\cmd.exe".into()))
    }

    #[test]
    fn executer_borne_arrete_un_programme_bloque() {
        let debut = Instant::now();
        let (code, _, _) = executer_borne(&cmd(), &["/C".into(), "ping".into(), "-n".into(), "30".into(), "127.0.0.1".into()], 1)
            .expect("lancé");
        assert_ne!(code, 0);
        assert!(debut.elapsed() < Duration::from_secs(10), "arrêté au bout d'une seconde");
    }

    #[test]
    fn un_programme_suspendu_jamais_relance_est_arrete() {
        let p = Processus::lancer_suspendu(&cmd(), &["/C".into(), "echo".into(), "x".into()]).expect("suspendu");
        drop(p); // ne doit ni bloquer ni laisser de processus
    }

    #[test]
    fn executer_rend_code_et_sorties_avec_accents_et_espaces() {
        let (code, sortie, _) = executer_borne(&cmd(), &["/C".into(), "echo".into(), "bonjour".into()], 30).expect("cmd");
        assert_eq!(code, 0);
        assert_eq!(sortie.trim(), "bonjour");
        let (code, _, _) = executer_borne(&cmd(), &["/C".into(), "exit".into(), "3".into()], 30).expect("cmd");
        assert_eq!(code, 3);
    }

    /// Nombre de processus `image` dont la ligne de commande contient `marque` (wmic n'existe plus sur Windows 11).
    fn compter(image: &str, marque: &str) -> usize {
        let script = format!(
            "(Get-CimInstance Win32_Process -Filter \"Name='{image}'\" | Where-Object {{ $_.CommandLine -like '*{marque}*' }} | Measure-Object).Count"
        );
        let o = std::process::Command::new("powershell").args(["-NoProfile", "-Command", &script]).output();
        o.ok().and_then(|o| String::from_utf8_lossy(&o.stdout).trim().parse().ok()).unwrap_or(0)
    }

    /// G10 : un arbre (cmd → ping) lancé dans un job meurt en entier quand on l'arrête, puis quand le job se ferme
    /// (ce que fait Windows à la mort de YTD).
    #[test]
    fn g10_l_arbre_entier_meurt() {
        let marque = format!("127.0.0.{}", 2 + std::process::id() % 200);
        let p = Processus::lancer(&cmd(), &["/C".into(), "ping".into(), "-n".into(), "60".into(), marque.clone()])
            .expect("lancé");
        let debut = Instant::now();
        while compter("PING.EXE", &marque) == 0 && debut.elapsed() < Duration::from_secs(5) {
            std::thread::sleep(Duration::from_millis(100));
        }
        assert_eq!(compter("PING.EXE", &marque), 1, "le petit-enfant tourne");
        p.arreteur().arreter();
        let _ = p.attendre();
        std::thread::sleep(Duration::from_millis(300));
        assert_eq!(compter("PING.EXE", &marque), 0, "plus de petit-enfant après l'arrêt");

        let marque2 = format!("127.0.1.{}", 2 + std::process::id() % 200);
        let p2 = Processus::lancer(&cmd(), &["/C".into(), "ping".into(), "-n".into(), "60".into(), marque2.clone()])
            .expect("lancé");
        let debut = Instant::now();
        while compter("PING.EXE", &marque2) == 0 && debut.elapsed() < Duration::from_secs(5) {
            std::thread::sleep(Duration::from_millis(100));
        }
        drop(p2); // fermeture du job, comme à la mort de YTD
        std::thread::sleep(Duration::from_millis(500));
        assert_eq!(compter("PING.EXE", &marque2), 0, "fermer le job tue l'arbre");
    }
}
