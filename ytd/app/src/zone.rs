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

/// L'icône dessinée en mémoire (32 × 32) : carré rouge aux coins arrondis et triangle blanc « lecture », comme le logo
/// de la maquette.
fn pixels() -> Vec<u8> {
    const T: i32 = 32;
    let mut v = vec![0u8; (T * T * 4) as usize];
    for y in 0..T {
        for x in 0..T {
            let (cx, cy) = (x.clamp(6, T - 7), y.clamp(6, T - 7));
            let dans_carre = (x - cx).pow(2) + (y - cy).pow(2) <= 36;
            // Triangle : sommets (12, 9), (12, 23), (23, 16).
            let dans_triangle = (12..=23).contains(&x) && (y - 16).abs() * 11 <= (23 - x) * 7;
            let i = ((y * T + x) * 4) as usize;
            if dans_triangle {
                v[i..i + 4].copy_from_slice(&[255, 255, 255, 255]);
            } else if dans_carre {
                v[i..i + 4].copy_from_slice(&[0xe5, 0x48, 0x4d, 255]);
            }
        }
    }
    v
}

fn image() -> Option<Icon> {
    Icon::from_rgba(pixels(), 32, 32).ok()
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
