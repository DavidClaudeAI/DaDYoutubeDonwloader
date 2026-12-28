//! L'icône près de l'horloge (`tray-icon`, comme Kéo) et son menu (maquette, planche 3 D) : l'état, « Ouvrir YouTube
//! Downloader », le projet actif, « Tout mettre en pause / reprendre », « Quitter ». Un clic gauche ouvre la fenêtre.

use tray_icon::menu::{Menu, MenuEvent, MenuItem, PredefinedMenuItem};
use tray_icon::{Icon, MouseButton, MouseButtonState, TrayIcon, TrayIconBuilder, TrayIconEvent};

/// Ce que David a demandé depuis l'icône.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Demande {
    Ouvrir,
    BasculerPause,
    Quitter,
}

pub struct Zone {
    icone: TrayIcon,
    etat: MenuItem,
    actif: MenuItem,
    pause: MenuItem,
}

impl std::fmt::Debug for Zone {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Zone").finish_non_exhaustive()
    }
}

/// L'icône du programme (ressource n° 1 de `ytd.exe`, fichier `ressources/ytd.ico` dessiné par David), à la taille des
/// petites icônes de Windows (elle suit l'échelle d'affichage ; sans taille, Windows chargerait la grande).
fn image() -> Option<Icon> {
    match Icon::from_resource(1, Some(crate::systeme::petite_icone())) {
        Ok(i) => Some(i),
        Err(e) => {
            crate::journal::ecrire("logiciel", &format!("icône du programme illisible ({e})"));
            None
        }
    }
}

impl Zone {
    /// Pose l'icône. `repondre` reçoit chaque demande, sur le fil où le système la signale.
    pub fn creer(repondre: impl Fn(Demande) + Send + Sync + Clone + 'static) -> Result<Zone, String> {
        let etat = MenuItem::new("YouTube Downloader", false, None);
        let ouvrir = MenuItem::new("Ouvrir YouTube Downloader", true, None);
        let actif = MenuItem::new("Projet actif : —", false, None);
        let pause = MenuItem::new("Tout mettre en pause", true, None);
        let quitter = MenuItem::new("Quitter", true, None);
        let menu = Menu::new();
        menu.append_items(&[&etat, &PredefinedMenuItem::separator(), &ouvrir, &actif, &pause, &PredefinedMenuItem::separator(), &quitter])
            .map_err(|e| e.to_string())?;
        let (id_ouvrir, id_pause, id_quitter) = (ouvrir.id().clone(), pause.id().clone(), quitter.id().clone());
        let r = repondre.clone();
        MenuEvent::set_event_handler(Some(move |e: MenuEvent| {
            if e.id == id_ouvrir {
                r(Demande::Ouvrir);
            } else if e.id == id_pause {
                r(Demande::BasculerPause);
            } else if e.id == id_quitter {
                r(Demande::Quitter);
            }
        }));
        TrayIconEvent::set_event_handler(Some(move |e: TrayIconEvent| {
            if let TrayIconEvent::Click { button: MouseButton::Left, button_state: MouseButtonState::Up, .. } = e {
                repondre(Demande::Ouvrir);
            }
        }));
        // Clic gauche : la fenêtre seulement (le menu s'ouvre au clic droit).
        let mut b = TrayIconBuilder::new()
            .with_menu(Box::new(menu))
            .with_menu_on_left_click(false)
            .with_tooltip("YouTube Downloader");
        if let Some(i) = image() {
            b = b.with_icon(i);
        }
        let icone = b.build().map_err(|e| format!("icône impossible ({e})"))?;
        Ok(Zone { icone, etat, actif, pause })
    }

    /// Met à jour le menu et l'info-bulle.
    pub fn mettre_a_jour(&self, etat: &str, actif: &str, en_pause: bool) {
        self.etat.set_text(etat);
        self.actif.set_text(format!("Projet actif : {actif}"));
        self.pause.set_text(if en_pause { "Tout reprendre" } else { "Tout mettre en pause" });
        let _ = self.icone.set_tooltip(Some(format!("YouTube Downloader — {etat}")));
    }
}
