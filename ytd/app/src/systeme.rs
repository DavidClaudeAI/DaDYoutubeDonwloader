//! Ce qui touche Windows directement : identité de l'utilisateur (SID), verrou d'instance, tube nommé protégé,
//! chemin d'un processus, heure locale.

use std::fs::File;
use std::io;
use std::os::windows::io::{AsRawHandle, FromRawHandle};
use std::path::PathBuf;

use windows::Win32::Foundation::{
    CloseHandle, ERROR_ALREADY_EXISTS, ERROR_PIPE_CONNECTED, GetLastError, HANDLE, HLOCAL, HWND, LocalFree,
};
use windows::Win32::Security::Authorization::{
    ConvertSidToStringSidW, ConvertStringSecurityDescriptorToSecurityDescriptorW, SDDL_REVISION_1,
};
use windows::Win32::Security::{
    GetTokenInformation, PSECURITY_DESCRIPTOR, SECURITY_ATTRIBUTES, TOKEN_QUERY, TOKEN_USER, TokenUser,
};
use windows::Win32::Storage::FileSystem::{FILE_FLAG_FIRST_PIPE_INSTANCE, FILE_FLAGS_AND_ATTRIBUTES, PIPE_ACCESS_DUPLEX};
use windows::Win32::System::Pipes::{
    ConnectNamedPipe, CreateNamedPipeW, GetNamedPipeServerProcessId, PIPE_READMODE_BYTE, PIPE_REJECT_REMOTE_CLIENTS,
    PIPE_TYPE_BYTE, PIPE_UNLIMITED_INSTANCES, PIPE_WAIT,
};
use windows::Win32::System::Threading::{
    CreateMutexW, GetCurrentProcess, OpenProcess, OpenProcessToken, PROCESS_NAME_WIN32,
    PROCESS_QUERY_LIMITED_INFORMATION, QueryFullProcessImageNameW,
};
use windows::Win32::Foundation::{POINT, RECT};
use windows::Win32::Graphics::Gdi::{MONITOR_DEFAULTTOPRIMARY, MonitorFromPoint};
use windows::Win32::Graphics::Dwm::{DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_ROUND, DwmSetWindowAttribute};
use windows::Win32::UI::HiDpi::{GetDpiForMonitor, MDT_EFFECTIVE_DPI};
use windows::Win32::UI::WindowsAndMessaging::{
    AllowSetForegroundWindow, GWL_EXSTYLE, GetSystemMetrics, GetWindowLongPtrW, IsIconic, SM_CXSMICON, SM_CYSMICON, SPI_GETWORKAREA,
    SW_RESTORE, SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS, SetForegroundWindow, SetWindowLongPtrW, ShowWindow, SystemParametersInfoW,
    WS_EX_APPWINDOW, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW,
};
use windows::core::{HSTRING, PWSTR};

/// Le SID de l'utilisateur courant, en texte (`S-1-5-21-…`).
pub fn sid_utilisateur() -> io::Result<String> {
    unsafe {
        let mut jeton = HANDLE::default();
        OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut jeton).map_err(io::Error::other)?;
        let mut taille = 0u32;
        let _ = GetTokenInformation(jeton, TokenUser, None, 0, &mut taille);
        let mut tampon = vec![0u8; taille as usize];
        let r = GetTokenInformation(jeton, TokenUser, Some(tampon.as_mut_ptr().cast()), taille, &mut taille);
        let _ = CloseHandle(jeton);
        r.map_err(io::Error::other)?;
        let user = &*(tampon.as_ptr() as *const TOKEN_USER);
        let mut texte = PWSTR::null();
        ConvertSidToStringSidW(user.User.Sid, &mut texte).map_err(io::Error::other)?;
        let s = texte.to_string().map_err(io::Error::other);
        let _ = LocalFree(Some(HLOCAL(texte.0.cast())));
        s
    }
}

/// Le verrou d'instance unique. Tant qu'il vit, aucun autre logiciel principal ne démarre.
#[derive(Debug)]
pub struct Verrou(HANDLE);

// Le handle n'est utilisé que pour être fermé à la fin.
unsafe impl Send for Verrou {}

impl Drop for Verrou {
    fn drop(&mut self) {
        unsafe {
            let _ = CloseHandle(self.0);
        }
    }
}

/// Prend le verrou nommé. `None` si une autre instance le tient déjà.
pub fn prendre_verrou(nom: &str) -> io::Result<Option<Verrou>> {
    unsafe {
        // Le HSTRING vit jusqu'après la lecture de GetLastError (revue n° 1).
        let nom_large = HSTRING::from(nom);
        let h = CreateMutexW(None, true, &nom_large).map_err(io::Error::other)?;
        let deja = GetLastError() == ERROR_ALREADY_EXISTS;
        drop(nom_large);
        if deja {
            let _ = CloseHandle(h);
            return Ok(None);
        }
        Ok(Some(Verrou(h)))
    }
}

/// Descripteur de sécurité : accès complet pour ce SID seulement, rien pour les autres (Everyone et le compte anonyme
/// ont la lecture par défaut sur un tube nommé, documenté par Microsoft). `P` : ACL protégée, sans héritage.
pub fn sddl_utilisateur_seul(sid: &str) -> String {
    format!("D:P(A;;GA;;;{sid})")
}

/// Crée une instance du tube, protégée. `premiere` : refuse si le tube existe déjà (un autre programme ne peut pas le
/// créer avant nous et se faire passer pour le logiciel).
pub fn creer_instance_tube(nom: &str, sid: &str, premiere: bool) -> io::Result<File> {
    unsafe {
        let mut sd = PSECURITY_DESCRIPTOR::default();
        ConvertStringSecurityDescriptorToSecurityDescriptorW(
            &HSTRING::from(sddl_utilisateur_seul(sid)),
            SDDL_REVISION_1,
            &mut sd,
            None,
        )
        .map_err(io::Error::other)?;
        let sa = SECURITY_ATTRIBUTES {
            nLength: size_of::<SECURITY_ATTRIBUTES>() as u32,
            lpSecurityDescriptor: sd.0,
            bInheritHandle: false.into(),
        };
        let mut mode = PIPE_ACCESS_DUPLEX;
        if premiere {
            mode |= FILE_FLAG_FIRST_PIPE_INSTANCE;
        }
        let h = CreateNamedPipeW(
            &HSTRING::from(nom),
            FILE_FLAGS_AND_ATTRIBUTES(mode.0),
            PIPE_TYPE_BYTE | PIPE_READMODE_BYTE | PIPE_WAIT | PIPE_REJECT_REMOTE_CLIENTS,
            PIPE_UNLIMITED_INSTANCES,
            64 * 1024,
            64 * 1024,
            0,
            Some(&sa),
        );
        let erreur = io::Error::last_os_error();
        let _ = LocalFree(Some(HLOCAL(sd.0)));
        if h.is_invalid() {
            return Err(erreur);
        }
        Ok(File::from_raw_handle(h.0))
    }
}

/// Attend qu'un client se connecte à cette instance du tube.
pub fn attendre_client(tube: &File) -> io::Result<()> {
    unsafe {
        match ConnectNamedPipe(HANDLE(tube.as_raw_handle()), None) {
            Ok(()) => Ok(()),
            Err(e) if e.code() == ERROR_PIPE_CONNECTED.to_hresult() => Ok(()),
            Err(e) => Err(io::Error::other(e)),
        }
    }
}

/// Le relais ne doit pas faire hériter ses entrées-sorties (les tuyaux de Brave) au logiciel qu'il lance : sinon,
/// si le relais meurt, Brave ne le voit pas tant que le logiciel vit (revue n° 1, constat 3).
pub fn entrees_sorties_non_heritables() {
    use windows::Win32::Foundation::{HANDLE_FLAG_INHERIT, HANDLE_FLAGS, SetHandleInformation};
    use windows::Win32::System::Console::{GetStdHandle, STD_ERROR_HANDLE, STD_INPUT_HANDLE, STD_OUTPUT_HANDLE};
    for n in [STD_INPUT_HANDLE, STD_OUTPUT_HANDLE, STD_ERROR_HANDLE] {
        unsafe {
            if let Ok(h) = GetStdHandle(n)
                && !h.is_invalid()
                && !h.0.is_null()
            {
                let _ = SetHandleInformation(h, HANDLE_FLAG_INHERIT.0, HANDLE_FLAGS(0));
            }
        }
    }
}

/// Libère une instance du tube après un client parti (elle peut resservir).
pub fn deconnecter(tube: &File) {
    unsafe {
        let _ = windows::Win32::System::Pipes::DisconnectNamedPipe(HANDLE(tube.as_raw_handle()));
    }
}

/// Attend qu'une instance du tube se libère (`WaitNamedPipeW`).
pub fn attendre_instance_libre(nom: &str, millisecondes: u32) {
    unsafe {
        let _ = windows::Win32::System::Pipes::WaitNamedPipeW(&HSTRING::from(nom), millisecondes);
    }
}

/// Le SID du propriétaire du tube auquel on est connecté (revue n° 1, constat 2 : vérifié en plus du chemin de
/// l'exécutable serveur).
pub fn proprietaire_du_tube(tube: &File) -> io::Result<String> {
    use windows::Win32::Security::Authorization::{GetSecurityInfo, SE_KERNEL_OBJECT};
    use windows::Win32::Security::{OWNER_SECURITY_INFORMATION, PSID};
    unsafe {
        let mut proprietaire = PSID::default();
        let mut sd = PSECURITY_DESCRIPTOR::default();
        let r = GetSecurityInfo(
            HANDLE(tube.as_raw_handle()),
            SE_KERNEL_OBJECT,
            OWNER_SECURITY_INFORMATION,
            Some(&mut proprietaire),
            None,
            None,
            None,
            Some(&mut sd),
        );
        if r.is_err() {
            return Err(io::Error::other(format!("GetSecurityInfo : {r:?}")));
        }
        let mut texte = PWSTR::null();
        let c = ConvertSidToStringSidW(proprietaire, &mut texte);
        let s = c.map_err(io::Error::other).and_then(|()| texte.to_string().map_err(io::Error::other));
        if !texte.is_null() {
            let _ = LocalFree(Some(HLOCAL(texte.0.cast())));
        }
        let _ = LocalFree(Some(HLOCAL(sd.0)));
        s
    }
}

/// Cède au programme qui sert le tube le droit de passer au premier plan. Le relais l'a (il est lancé par Brave, qui
/// est au premier plan quand David clique dans le popup) et peut le transmettre : c'est la règle de Windows
/// (`AllowSetForegroundWindow`). Sans ce droit, une fenêtre déjà ouverte reste derrière Brave.
pub fn ceder_premier_plan(tube: &File) {
    unsafe {
        let mut pid = 0u32;
        if GetNamedPipeServerProcessId(HANDLE(tube.as_raw_handle()), &mut pid).is_ok()
            && let Err(e) = AllowSetForegroundWindow(pid)
        {
            crate::journal::ecrire("relais", &format!("droit de passer devant non cédé ({e})"));
        }
    }
}

/// Amène une fenêtre devant les autres, en la restaurant si elle est réduite dans la barre des tâches.
pub fn amener_devant(hwnd: isize) {
    unsafe {
        let h = HWND(hwnd as *mut core::ffi::c_void);
        if IsIconic(h).as_bool() {
            let _ = ShowWindow(h, SW_RESTORE);
        }
        let _ = SetForegroundWindow(h);
    }
}

/// Bords droit et bas (pixels physiques) de la zone de travail de l'écran principal, sans la barre des tâches.
pub fn zone_de_travail() -> Option<(i32, i32)> {
    let mut r = RECT::default();
    unsafe {
        SystemParametersInfoW(SPI_GETWORKAREA, 0, Some((&raw mut r).cast()), SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0)).ok()?;
    }
    Some((r.right, r.bottom))
}

/// L'échelle d'affichage de l'écran principal (1,0 à 100 %, 1,5 à 150 %), lue à chaque fois : elle suit un changement
/// fait sans se reconnecter.
pub fn echelle() -> f32 {
    let (mut x, mut y) = (0u32, 0u32);
    let ecran = unsafe { MonitorFromPoint(POINT { x: 0, y: 0 }, MONITOR_DEFAULTTOPRIMARY) };
    if unsafe { GetDpiForMonitor(ecran, MDT_EFFECTIVE_DPI, &mut x, &mut y) }.is_ok() && x > 0 {
        x as f32 / 96.0
    } else {
        1.0
    }
}

/// La taille des petites icônes de Windows (zone près de l'horloge), à l'échelle d'affichage.
pub fn petite_icone() -> (u32, u32) {
    let (x, y) = unsafe { (GetSystemMetrics(SM_CXSMICON), GetSystemMetrics(SM_CYSMICON)) };
    if x > 0 && y > 0 { (x as u32, y as u32) } else { (16, 16) }
}

/// Fenêtre de toast : un clic ne lui donne jamais la main (on continue de taper ailleurs), elle n'apparaît ni dans la
/// barre des tâches ni dans Alt+Tab (`WS_EX_APPWINDOW`, posé par défaut, l'y remettrait), et Windows 11 arrondit ses
/// coins.
pub fn preparer_toast(hwnd: isize) {
    unsafe {
        let h = HWND(hwnd as *mut core::ffi::c_void);
        let style = GetWindowLongPtrW(h, GWL_EXSTYLE) & !(WS_EX_APPWINDOW.0 as isize);
        SetWindowLongPtrW(h, GWL_EXSTYLE, style | WS_EX_NOACTIVATE.0 as isize | WS_EX_TOOLWINDOW.0 as isize);
        let coins = DWMWCP_ROUND;
        let _ = DwmSetWindowAttribute(
            h,
            DWMWA_WINDOW_CORNER_PREFERENCE,
            (&raw const coins).cast(),
            size_of_val(&coins) as u32,
        );
    }
}

/// Le chemin complet de l'exécutable qui sert le tube auquel on est connecté.
pub fn chemin_serveur_du_tube(tube: &File) -> io::Result<PathBuf> {
    unsafe {
        let mut pid = 0u32;
        GetNamedPipeServerProcessId(HANDLE(tube.as_raw_handle()), &mut pid).map_err(io::Error::other)?;
        chemin_processus(pid)
    }
}

pub fn chemin_processus(pid: u32) -> io::Result<PathBuf> {
    unsafe {
        let p = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).map_err(io::Error::other)?;
        let mut tampon = vec![0u16; 32_768];
        let mut taille = tampon.len() as u32;
        let r = QueryFullProcessImageNameW(p, PROCESS_NAME_WIN32, PWSTR(tampon.as_mut_ptr()), &mut taille);
        let _ = CloseHandle(p);
        r.map_err(io::Error::other)?;
        Ok(PathBuf::from(String::from_utf16_lossy(&tampon[..taille as usize])))
    }
}

/// Même fichier, sans tenir compte de la casse ni des formes `\\?\`.
pub fn meme_executable(a: &std::path::Path, b: &std::path::Path) -> bool {
    let norme = |p: &std::path::Path| {
        let c = std::fs::canonicalize(p).unwrap_or_else(|_| p.to_path_buf());
        c.to_string_lossy().trim_start_matches(r"\\?\").to_lowercase()
    };
    norme(a) == norme(b)
}

/// Heure locale `AAAA-MM-JJ` et `HH:MM:SS`.
pub fn date_heure_locales() -> (String, String) {
    let t = unsafe { windows::Win32::System::SystemInformation::GetLocalTime() };
    (
        format!("{:04}-{:02}-{:02}", t.wYear, t.wMonth, t.wDay),
        format!("{:02}:{:02}:{:02}", t.wHour, t.wMinute, t.wSecond),
    )
}

/// Un instant Unix en heure locale : `jj/mm à hh:mm`.
pub fn date_locale(unix: u64) -> String {
    heure_locale_brute(unix).map(|l| format!("{:02}/{:02} à {:02}:{:02}", l.wDay, l.wMonth, l.wHour, l.wMinute)).unwrap_or_default()
}

/// « 14 h 30 » en heure locale.
pub fn heure_locale(unix: u64) -> String {
    heure_locale_brute(unix).map(|l| format!("{} h {:02}", l.wHour, l.wMinute)).unwrap_or_default()
}

fn heure_locale_brute(unix: u64) -> Option<windows::Win32::Foundation::SYSTEMTIME> {
    use windows::Win32::Foundation::{FILETIME, SYSTEMTIME};
    use windows::Win32::System::Time::{FileTimeToSystemTime, SystemTimeToTzSpecificLocalTime};
    let intervalles = (unix + 11_644_473_600) * 10_000_000;
    let ft = FILETIME { dwLowDateTime: intervalles as u32, dwHighDateTime: (intervalles >> 32) as u32 };
    let (mut utc, mut local) = (SYSTEMTIME::default(), SYSTEMTIME::default());
    unsafe {
        if FileTimeToSystemTime(&ft, &mut utc).is_err() || SystemTimeToTzSpecificLocalTime(None, &utc, &mut local).is_err() {
            return None;
        }
    }
    Some(local)
}

/// Le descripteur de sécurité effectif d'un tube, en SDDL (pour les tests G1).
#[cfg(test)]
pub fn sddl_du_tube(tube: &File) -> io::Result<String> {
    use windows::Win32::Security::Authorization::{
        ConvertSecurityDescriptorToStringSecurityDescriptorW, GetSecurityInfo, SE_KERNEL_OBJECT,
    };
    use windows::Win32::Security::DACL_SECURITY_INFORMATION;
    unsafe {
        let mut sd = PSECURITY_DESCRIPTOR::default();
        let r = GetSecurityInfo(
            HANDLE(tube.as_raw_handle()),
            SE_KERNEL_OBJECT,
            DACL_SECURITY_INFORMATION,
            None,
            None,
            None,
            None,
            Some(&mut sd),
        );
        if r.is_err() {
            return Err(io::Error::other(format!("GetSecurityInfo : {r:?}")));
        }
        let mut texte = PWSTR::null();
        ConvertSecurityDescriptorToStringSecurityDescriptorW(sd, SDDL_REVISION_1, DACL_SECURITY_INFORMATION, &mut texte, None)
            .map_err(io::Error::other)?;
        let s = texte.to_string().map_err(io::Error::other);
        let _ = LocalFree(Some(HLOCAL(texte.0.cast())));
        let _ = LocalFree(Some(HLOCAL(sd.0)));
        s
    }
}
