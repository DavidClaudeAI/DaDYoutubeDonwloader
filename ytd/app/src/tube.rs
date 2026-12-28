//! Le tube nommé entre le relais (ou une seconde instance) et le logiciel : trames « longueur sur 4 octets + JSON »
//! dans les deux sens, comme le native messaging.

use std::fs::{File, OpenOptions};
use std::io::{self, Read, Write};
use std::os::windows::fs::OpenOptionsExt;
use std::sync::Arc;

use crate::journal;
use crate::systeme;

/// Ce qui traite une trame reçue et rend la réponse.
pub type Traiteur = Arc<dyn Fn(&[u8]) -> Vec<u8> + Send + Sync>;

/// Taille maximale d'une trame acceptée (le native messaging limite à 1 Mo vers le navigateur).
pub const TRAME_MAX: usize = 1024 * 1024;

pub fn lire_trame(r: &mut impl Read) -> io::Result<Option<Vec<u8>>> {
    let mut t = [0u8; 4];
    match r.read_exact(&mut t) {
        Ok(()) => {}
        Err(e) if e.kind() == io::ErrorKind::UnexpectedEof => return Ok(None),
        Err(e) => return Err(e),
    }
    let n = u32::from_le_bytes(t) as usize;
    if n > TRAME_MAX {
        return Err(io::Error::new(io::ErrorKind::InvalidData, "trame trop grande"));
    }
    let mut corps = vec![0u8; n];
    r.read_exact(&mut corps)?;
    Ok(Some(corps))
}

pub fn ecrire_trame(w: &mut impl Write, corps: &[u8]) -> io::Result<()> {
    w.write_all(&(corps.len() as u32).to_le_bytes())?;
    w.write_all(corps)?;
    w.flush()
}

/// Se connecte au tube du logiciel. Niveau d'emprunt d'identité « identification » : le serveur ne peut pas agir sous
/// l'identité du client.
pub fn se_connecter(nom: &str) -> io::Result<File> {
    const SECURITY_SQOS_PRESENT: u32 = 0x0010_0000;
    const SECURITY_IDENTIFICATION: u32 = 1 << 16;
    const ERROR_PIPE_BUSY: i32 = 231;
    let ouvrir = || {
        OpenOptions::new().read(true).write(true).security_qos_flags(SECURITY_SQOS_PRESENT | SECURITY_IDENTIFICATION).open(nom)
    };
    match ouvrir() {
        // Toutes les instances sont occupées un court instant : on attend une instance libre (2 s au plus).
        Err(e) if e.raw_os_error() == Some(ERROR_PIPE_BUSY) => {
            systeme::attendre_instance_libre(nom, 2000);
            ouvrir()
        }
        r => r,
    }
}

/// Le serveur du tube : une instance par client, chacun servi dans son fil. `traiter` reçoit une trame et rend la
/// réponse.
///
/// Le nom du tube n'est **jamais** libre (revue n° 1, constat 2) : la première instance est exclusive
/// (`FILE_FLAG_FIRST_PIPE_INSTANCE`), et l'instance suivante est créée **avant** que le client connecté soit confié à
/// son fil. Tant qu'une de nos instances existe, un autre compte ne peut pas en créer une (il lui faudrait le droit
/// de création d'instance, que notre descripteur ne donne qu'à notre SID). Si le fil du tube meurt, le logiciel
/// s'arrête : un logiciel sourd qui tient le verrou serait pire.
pub fn servir(nom: String, sid: String, traiter: Traiteur) -> io::Result<()> {
    let premiere = systeme::creer_instance_tube(&nom, &sid, true)?;
    std::thread::Builder::new().name("tube".into()).spawn(move || {
        let mut ecoute = premiere;
        loop {
            if let Err(e) = systeme::attendre_client(&ecoute) {
                // Client parti trop tôt : on libère l'instance et on la réutilise (le nom reste à nous).
                journal::ecrire("logiciel", &format!("tube : connexion ratée ({e})"));
                systeme::deconnecter(&ecoute);
                continue;
            }
            let suivante = loop {
                match systeme::creer_instance_tube(&nom, &sid, false) {
                    Ok(t) => break t,
                    Err(e) => {
                        journal::ecrire("logiciel", &format!("tube : nouvelle instance impossible ({e})"));
                        std::thread::sleep(std::time::Duration::from_millis(500));
                    }
                }
            };
            let client = std::mem::replace(&mut ecoute, suivante);
            let traiter = Arc::clone(&traiter);
            let _ = std::thread::Builder::new().name("client".into()).spawn(move || servir_client(client, traiter));
        }
    })?;
    Ok(())
}

fn servir_client(mut tube: File, traiter: Traiteur) {
    loop {
        match lire_trame(&mut tube) {
            Ok(Some(demande)) => {
                let reponse = traiter(&demande);
                if ecrire_trame(&mut tube, &reponse).is_err() {
                    return;
                }
            }
            Ok(None) => return,
            Err(e) => {
                journal::ecrire("logiciel", &format!("tube : trame refusée ({e})"));
                return;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn nom_unique(etiquette: &str) -> String {
        format!(r"\\.\pipe\ytd-test-{}-{etiquette}", std::process::id())
    }

    #[test]
    fn trames_aller_retour() {
        let mut v = Vec::new();
        ecrire_trame(&mut v, b"{\"a\":1}").expect("écrite");
        let mut c = io::Cursor::new(v);
        assert_eq!(lire_trame(&mut c).expect("lue"), Some(b"{\"a\":1}".to_vec()));
        assert_eq!(lire_trame(&mut c).expect("fin"), None);
    }

    #[test]
    fn trame_trop_grande_refusee() {
        let mut c = io::Cursor::new(((TRAME_MAX + 1) as u32).to_le_bytes().to_vec());
        assert!(lire_trame(&mut c).is_err());
    }

    #[test]
    fn g1_descripteur_limite_a_l_utilisateur() {
        let sid = systeme::sid_utilisateur().expect("sid");
        let t = systeme::creer_instance_tube(&nom_unique("sddl"), &sid, true).expect("tube");
        let sddl = systeme::sddl_du_tube(&t).expect("sddl");
        assert!(sddl.contains(&sid), "{sddl}");
        assert!(sddl.starts_with("D:P"), "ACL protégée : {sddl}");
        // Aucune autre entrée : ni Everyone (WD), ni anonyme (AN), ni administrateurs (BA), ni système (SY).
        for autre in [";;;WD)", ";;;AN)", ";;;BA)", ";;;SY)", ";;;BU)"] {
            assert!(!sddl.contains(autre), "{autre} dans {sddl}");
        }
        assert_eq!(sddl.matches("(A;").count(), 1, "{sddl}");
    }

    #[test]
    fn g1_un_second_serveur_ne_peut_pas_prendre_le_tube() {
        let sid = systeme::sid_utilisateur().expect("sid");
        let nom = nom_unique("premier");
        let _t = systeme::creer_instance_tube(&nom, &sid, true).expect("premier");
        assert!(systeme::creer_instance_tube(&nom, &sid, true).is_err());
    }

    /// G1 : un appelant anonyme (jeton anonyme, comme un autre compte sans droit) ne peut pas ouvrir le tube.
    #[test]
    fn g1_un_jeton_anonyme_ne_peut_pas_ouvrir_le_tube() {
        use windows::Win32::Security::{ImpersonateAnonymousToken, RevertToSelf};
        use windows::Win32::System::Threading::GetCurrentThread;
        let sid = systeme::sid_utilisateur().expect("sid");
        let nom = nom_unique("anonyme");
        servir(nom.clone(), sid, Arc::new(|d: &[u8]| d.to_vec())).expect("serveur");
        assert!(se_connecter(&nom).is_ok(), "notre compte, lui, peut");
        let fil = std::thread::spawn(move || {
            unsafe { ImpersonateAnonymousToken(GetCurrentThread()) }.expect("jeton anonyme");
            let r = se_connecter(&nom);
            let _ = unsafe { RevertToSelf() };
            r.map(|_| ())
        });
        let r = fil.join().expect("fil");
        assert!(r.is_err(), "ouverture anonyme refusée");
    }

    #[test]
    fn serveur_et_client_echangent() {
        let sid = systeme::sid_utilisateur().expect("sid");
        let nom = nom_unique("echange");
        servir(nom.clone(), sid, Arc::new(|d: &[u8]| [b"echo:".as_slice(), d].concat())).expect("serveur");
        let mut c = se_connecter(&nom).expect("client");
        ecrire_trame(&mut c, b"bonjour").expect("envoi");
        assert_eq!(lire_trame(&mut c).expect("réponse"), Some(b"echo:bonjour".to_vec()));
        let exe = std::env::current_exe().expect("exe");
        assert!(systeme::meme_executable(&systeme::chemin_serveur_du_tube(&c).expect("serveur"), &exe));
    }
}
