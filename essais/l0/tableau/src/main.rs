//! YTD — lot 0, essai ⑩ (jetable) : un tableau Slint à lignes sur mesure (vignette, titre, chaîne, état,
//! barre de progression, bouton) qui défile sans à-coup avec 300 lignes. Vignettes lues sur disque.
//! Usage : ytd-essai-tableau <dossier des vignettes>

use std::rc::Rc;

use slint::{Image, ModelRc, SharedString, VecModel};

slint::slint! {
    import { Button, ListView, ProgressIndicator } from "std-widgets.slint";

    export struct Ligne {
        vignette: image,
        titre: string,
        chaine: string,
        etat: string,
        progression: float,
        couleur: color,
    }

    export component Fenetre inherits Window {
        title: "YTD — essai ⑩ : tableau à vignettes";
        preferred-width: 980px;
        preferred-height: 620px;
        background: #1e2126;
        in property <[Ligne]> lignes;
        in property <string> resume;
        callback action(int);

        VerticalLayout {
            padding: 12px;
            spacing: 8px;
            Text { text: root.resume; color: #c8ccd2; font-size: 13px; }
            ListView {
                for l[i] in root.lignes: Rectangle {
                    height: 76px;
                    background: mod(i, 2) == 0 ? #262a30 : #2b3036;
                    HorizontalLayout {
                        padding: 6px;
                        spacing: 12px;
                        Image { source: l.vignette; width: 112px; height: 63px; image-fit: cover; }
                        VerticalLayout {
                            alignment: center;
                            spacing: 4px;
                            Text { text: l.titre; color: #ffffff; font-size: 14px; overflow: elide; }
                            Text { text: l.chaine; color: #9aa1aa; font-size: 12px; }
                        }
                        VerticalLayout {
                            alignment: center;
                            width: 220px;
                            spacing: 6px;
                            Text { text: l.etat; color: l.couleur; font-size: 12px; }
                            ProgressIndicator { progress: l.progression; height: 6px; }
                        }
                        Button { text: "Pause"; width: 80px; clicked => { root.action(i); } }
                    }
                }
            }
        }
    }
}

fn main() -> Result<(), slint::PlatformError> {
    let dossier = std::env::args().nth(1).unwrap_or_else(|| ".".into());
    let vignettes: Vec<Image> = ["v10", "v60", "v120", "v180", "v240", "v300"]
        .iter()
        .map(|n| Image::load_from_path(std::path::Path::new(&dossier).join(format!("{n}.png")).as_path()).unwrap_or_default())
        .collect();
    let chargees = vignettes.iter().filter(|i| i.size().width > 0).count();
    let etats = [
        ("En attente", 0.0, slint::Color::from_rgb_u8(0x9a, 0xa1, 0xaa)),
        ("Téléchargement — 42 %", 0.42, slint::Color::from_rgb_u8(0x4f, 0xa3, 0xff)),
        ("Préparation (HEVC)", 0.8, slint::Color::from_rgb_u8(0xf0, 0xb4, 0x29)),
        ("Rangée", 1.0, slint::Color::from_rgb_u8(0x4c, 0xc3, 0x6a)),
        ("Erreur — réessayer", 0.1, slint::Color::from_rgb_u8(0xe5, 0x53, 0x4b)),
    ];
    let lignes: Vec<Ligne> = (0..300)
        .map(|i| {
            let (etat, p, c) = etats[i % etats.len()];
            Ligne {
                vignette: vignettes[i % vignettes.len()].clone(),
                titre: SharedString::from(format!("Vidéo n° {} — un titre assez long pour vérifier la coupure propre du texte", i + 1)),
                chaine: SharedString::from(format!("Chaîne {}", i % 7 + 1)),
                etat: SharedString::from(etat),
                progression: p,
                couleur: c,
            }
        })
        .collect();
    let f = Fenetre::new()?;
    f.set_resume(SharedString::from(format!("300 lignes, {chargees}/6 vignettes chargées depuis {dossier}")));
    f.set_lignes(ModelRc::from(Rc::new(VecModel::from(lignes))));
    f.on_action(|i| println!("clic sur la ligne {}", i + 1));
    f.run()
}
