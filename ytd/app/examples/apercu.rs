//! Aperçu de la fenêtre principale **rendu en mémoire** (aucune capture d'écran), avec des données d'exemple proches
//! de la maquette, pour la comparer à `design/maquette.pen`. Usage : `cargo run --example apercu -- <fichier.ppm>`.

use std::rc::Rc;

use slint::platform::software_renderer::{MinimalSoftwareWindow, RepaintBufferType};
use slint::platform::{Platform, WindowAdapter};
use slint::{ComponentHandle, Image, ModelRc, PhysicalSize, Rgb8Pixel, VecModel};

#[allow(unused_qualifications, missing_debug_implementations, clippy::all)]
mod ui {
    slint::include_modules!();
}
use ui::{FenetreNouveauProjet, FenetrePrincipale, FenetreQuestion, FenetreReglages, FenetreSources, FenetreToast, LigneUi, ProjetUi};

struct Plateforme(Rc<MinimalSoftwareWindow>);
impl Platform for Plateforme {
    fn create_window_adapter(&self) -> Result<Rc<dyn WindowAdapter>, slint::PlatformError> {
        Ok(self.0.clone())
    }
}

fn projet(id: &str, nom: &str, detail: &str, actif: bool) -> ProjetUi {
    ProjetUi { id: id.into(), nom: nom.into(), detail: detail.into(), actif, choisi: actif }
}

#[allow(clippy::too_many_arguments)]
fn ligne(titre: &str, chaine: &str, duree: &str, taille: &str, etat: &str, detail: &str, p: f32, genre: &str) -> LigneUi {
    LigneUi {
        cle: 1,
        vignette: Image::default(),
        titre: titre.into(),
        chaine: chaine.into(),
        duree: duree.into(),
        taille: taille.into(),
        etat: etat.into(),
        detail: detail.into(),
        progression: p,
        genre: genre.into(),
        peut_pause: matches!(genre, "telechargement" | "conversion" | "attente"),
        peut_reprendre: genre == "pause",
        peut_annuler: genre != "rangee",
        peut_reessayer: genre == "erreur",
        peut_retirer: true,
        peut_tete: genre == "attente",
        peut_reconnecter: etat == "Connexion demandée",
        passage: if duree == "0:05" { "12:34 → 12:39".into() } else { "".into() },
    }
}

fn rendre(fenetre: &MinimalSoftwareWindow, l: u32, h: u32, sortie: &str) {
    fenetre.set_size(PhysicalSize::new(l, h));
    let mut tampon = vec![Rgb8Pixel::default(); (l * h) as usize];
    fenetre.draw_if_needed(|r| {
        r.render(&mut tampon, l as usize);
    });
    let mut ppm = format!("P6\n{l} {h}\n255\n").into_bytes();
    for p in &tampon {
        ppm.extend([p.r, p.g, p.b]);
    }
    std::fs::write(sortie, ppm).expect("écriture");
    println!("{sortie}");
}

fn main() {
    let sortie = std::env::args().nth(1).unwrap_or_else(|| "apercu.ppm".into());
    let quoi = std::env::args().nth(2).unwrap_or_default();
    let (l, h) = (1280u32, 800u32);
    let fenetre = MinimalSoftwareWindow::new(RepaintBufferType::NewBuffer);
    slint::platform::set_platform(Box::new(Plateforme(fenetre.clone()))).expect("plateforme");
    match quoi.as_str() {
        "question" => {
            let f = FenetreQuestion::new().expect("fenêtre");
            f.set_question("Retirer cette vidéo du projet ?".into());
            f.set_detail("Elle sort de la liste et de sources.txt. Le fichier reste dans le dossier du projet.".into());
            f.set_bouton("Retirer".into());
            f.show().expect("montrer");
            return rendre(&fenetre, 440, 150, &sortie);
        }
        "toast" => {
            let f = FenetreToast::new().expect("fenêtre");
            f.set_titre("✓ 3 vidéos rangées dans Vidéo 18".into());
            f.set_texte("Me at the zoo · FPV freestyle · Review O4 Pro — le test complet".into());
            f.set_teinte(slint::Color::from_rgb_u8(0x46, 0xa7, 0x58));
            f.set_restant(0.55);
            f.show().expect("montrer");
            return rendre(&fenetre, 340, 66, &sortie);
        }
        "nouveau" => {
            let f = FenetreNouveauProjet::new().expect("fenêtre");
            f.set_nom("Vidéo 19".into());
            f.set_dossier(r"F:\Montages\Vidéo 19".into());
            f.show().expect("montrer");
            return rendre(&fenetre, 480, 330, &sortie);
        }
        "sources" => {
            let f = FenetreSources::new().expect("fenêtre");
            f.set_projet("Vidéo 18".into());
            f.set_texte("Le premier vol FPV de l'histoire — archive 1987\nINA Société\nhttps://www.youtube.com/watch?v=7dSzKnf5WWg\n\nTeaser officiel DJI Avata 3\nDJI\nhttps://www.youtube.com/watch?v=aoeDliH0zeo".into());
            f.set_confirmation("Copié dans le presse-papiers ✓".into());
            f.show().expect("montrer");
            return rendre(&fenetre, 560, 460, &sortie);
        }
        "reglages" => {
            let f = FenetreReglages::new().expect("fenêtre");
            f.set_demarrage_windows(true);
            f.set_notifications(true);
            f.set_simultanes(2);
            f.set_version_outil("yt-dlp 2026.12.12".into());
            f.set_etat_outil("vérifié chaque jour, mis à jour tout seul".into());
            f.set_secours("Connecté le 28/12 à 02:48. Utilisé seulement si YouTube bloque. Ton compte principal n'est jamais lu.".into());
            f.set_secours_connecte(true);
            f.set_montages(r"F:\Montages — un nouveau projet y range ses vidéos dans « <nom> ».".into());
            f.set_outils_chemins("ffmpeg : C:\\…\\ffmpeg.exe\nnode : C:\\Program Files\\nodejs\\node.exe".into());
            f.show().expect("montrer");
            return rendre(&fenetre, 560, 560, &sortie);
        }
        _ => {}
    }
    let f = FenetrePrincipale::new().expect("fenêtre");
    f.set_projets(ModelRc::new(VecModel::from(vec![
        projet("p1", "Vidéo 18", "12 vidéos · 3 en cours", true),
        projet("p2", "TinyDoc 4 — Le Mirage", "27 vidéos", false),
        projet("p3", "Vidéo 17", "9 vidéos", false),
        projet("p4", "Rushes divers", "4 vidéos", false),
    ])));
    f.set_termines(ModelRc::new(VecModel::from(vec![projet("p5", "Vidéo 12", "", false); 6])));
    f.set_a_un_projet(true);
    f.set_projet_actif(true);
    f.set_projet_nom("Vidéo 18".into());
    f.set_projet_dossier(r"F:\Montages\Vidéo 18".into());
    f.set_projet_resume("· 12 vidéos · 3 en cours · 1 erreur · 41,2 Go".into());
    f.set_onglet_tout("Tout 12".into());
    f.set_onglet_en_cours("En cours 3".into());
    f.set_onglet_ranges("Rangés 8".into());
    f.set_onglet_erreurs("Erreurs 1".into());
    f.set_lignes(ModelRc::new(VecModel::from(vec![
        ligne("Le premier vol FPV de l'histoire — archive 1987", "INA Société", "12:48", "1,8 Go", "62 % · Téléchargement", "", 0.62, "telechargement"),
        ligne("Face To Face | Carl Gustav Jung (1959) HQ", "KidMillions", "0:05", "1,7 Mo", "64 % · Téléchargement", "", 0.64, "telechargement"),
        ligne("Comment fonctionne un gyroscope MEMS ?", "Science Étonnante", "18:02", "—", "30 % · Conversion pour Resolve", "", 0.30, "conversion"),
        ligne("Drone Racing League — finale 2016", "DRL", "1:02:33", "—", "En attente", "Attend un essai libre · vers 14 h 30", 0.0, "pause"),
        ligne("Reportage : les pilotes de la Marne", "France 3 Grand Est", "9:41", "—", "Connexion demandée", "", 0.0, "erreur"),
        ligne("Teaser officiel DJI Avata 3", "DJI", "2:14", "412 Mo", "Rangé", "Rangé · le 28/12 à 18:40", 1.0, "rangee"),
        ligne("Les ailes volantes de Horten", "Lumières de l'Histoire", "31:05", "4,6 Go", "En pause", "", 0.0, "pause"),
    ])));
    f.set_barre_gauche("2 téléchargements · 1 conversion (carte graphique)".into());
    f.set_barre_secours("Compte de secours : connecté le 28/12 à 02:48".into());
    f.set_barre_outil("yt-dlp 2026.12.12".into());
    // `apercu <fichier> connexion` : la fenêtre de reconnexion par-dessus la liste (planche 6).
    if quoi == "connexion" {
        f.set_connexion_visible(true);
        f.set_connexion_resume("1 vidéo attend — elle repartira toute seule".into());
        f.set_connexion_videos(ModelRc::new(VecModel::from(vec![slint::SharedString::from("Reportage : les pilotes de la Marne")])));
    }
    f.show().expect("montrer");
    rendre(&fenetre, l, h, &sortie);
}
