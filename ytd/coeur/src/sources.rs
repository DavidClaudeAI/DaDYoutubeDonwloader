//! `sources.txt` dans le dossier de chaque projet (cadrage §6.4, garantie G8) : régénéré depuis la liste à chaque
//! changement, écrit de façon atomique, une source par bloc, **dédoublonnée par identifiant de vidéo**. Seules les
//! vidéos rangées y figurent ; « Retirer du projet » la fait sortir (D2).

use std::collections::HashSet;
use std::fs;
use std::io::Write;
use std::path::Path;

use crate::memoire::{Etape, Memoire};

pub const NOM_FICHIER: &str = "sources.txt";
pub const EN_TETE: &str = "Fichier tenu par YouTube Downloader — modifié à chaque vidéo rangée";

impl Memoire {
    /// Le texte de `sources.txt` du projet (sans l'en-tête, c'est ce que « Copier les sources » met dans le
    /// presse-papiers).
    pub fn sources(&self, projet: &str) -> String {
        let mut vues = HashSet::new();
        let mut blocs = Vec::new();
        for l in self.lignes.iter().filter(|l| l.projet == projet && l.etape == Etape::Rangee) {
            if !vues.insert(l.video.clone()) {
                continue;
            }
            let (titre, chaine) = l
                .infos
                .as_ref()
                .map(|i| (i.titre.trim(), i.chaine.trim()))
                .unwrap_or(("(titre inconnu)", "(chaîne inconnue)"));
            let titre = if titre.is_empty() { "(titre inconnu)" } else { titre };
            let chaine = if chaine.is_empty() { "(chaîne inconnue)" } else { chaine };
            blocs.push(format!("{titre}\n{chaine}\n{}", l.video.url()));
        }
        blocs.join("\n\n")
    }

    /// Le contenu complet du fichier, avec l'en-tête.
    pub fn fichier_sources(&self, projet: &str) -> String {
        let corps = self.sources(projet);
        if corps.is_empty() { format!("{EN_TETE}\n") } else { format!("{EN_TETE}\n\n{corps}\n") }
    }
}

/// Écrit un fichier de façon atomique : temporaire à côté, vidage, renommage par-dessus l'ancien.
pub fn ecrire_atomique(chemin: &Path, contenu: &str) -> std::io::Result<()> {
    let mut t = chemin.as_os_str().to_owned();
    t.push(".tmp");
    let t = std::path::PathBuf::from(t);
    {
        let mut f = fs::File::create(&t)?;
        // Marque UTF-8 : le Bloc-notes et Word reconnaissent alors les accents à coup sûr.
        f.write_all("\u{FEFF}".as_bytes())?;
        f.write_all(contenu.replace('\n', "\r\n").as_bytes())?;
        f.sync_all()?;
    }
    fs::rename(&t, chemin).inspect_err(|_| {
        let _ = fs::remove_file(&t);
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::file::Ajout;
    use crate::memoire::Infos;
    use crate::memoire::tests::Temp;
    use crate::video_id::VideoId;

    fn ranger(m: &mut Memoire, p: &str, id: &str, titre: &str, forcer: bool) -> u64 {
        let Ajout::Ajoutee { cle, .. } =
            m.ajouter(VideoId::nouveau(id).expect("id"), p, forcer, 0).expect("ajout")
        else {
            panic!("déjà présente")
        };
        m.demarrer_suivantes(0);
        m.infos_recues(cle, Infos { titre: titre.into(), chaine: "Chaîne FPV".into(), ..Infos::default() })
            .expect("infos");
        m.telechargement_fini(cle).expect("dl");
        m.demarrer_suivantes(0);
        m.preparation_finie(cle).expect("prép");
        m.rangee(cle, 1).expect("rangée");
        cle
    }

    #[test]
    fn g8_liste_exacte_dedoublonnee_et_retrait() {
        let mut m = Memoire::default();
        let p = m.creer_projet("V18", Some(r"D:\V18"), 0, |_| Ok(())).expect("p");
        let a = ranger(&mut m, &p, "aaaaaaaaaaa", "Première", false);
        ranger(&mut m, &p, "bbbbbbbbbbb", "Deuxième", false);
        ranger(&mut m, &p, "aaaaaaaaaaa", "Première", true); // ajoutée deux fois (forcer)
        // Une vidéo en cours n'y est pas.
        m.ajouter(VideoId::nouveau("ccccccccccc").expect("id"), &p, false, 0).expect("ajout");
        assert_eq!(
            m.fichier_sources(&p),
            format!(
                "{EN_TETE}\n\nPremière\nChaîne FPV\nhttps://www.youtube.com/watch?v=aaaaaaaaaaa\n\n\
                 Deuxième\nChaîne FPV\nhttps://www.youtube.com/watch?v=bbbbbbbbbbb\n"
            )
        );
        m.retirer(a).expect("retirée");
        // L'autre ligne de la même vidéo (forcée) reste : la source aussi.
        assert!(m.sources(&p).contains("aaaaaaaaaaa"));
        let autre = m.lignes.iter().find(|l| l.video.texte() == "aaaaaaaaaaa").expect("2e").cle;
        m.retirer(autre).expect("retirée");
        assert_eq!(m.sources(&p), "Deuxième\nChaîne FPV\nhttps://www.youtube.com/watch?v=bbbbbbbbbbb");
    }

    #[test]
    fn projet_sans_video_rangee() {
        let mut m = Memoire::default();
        let p = m.creer_projet("V18", Some(r"D:\V18"), 0, |_| Ok(())).expect("p");
        assert_eq!(m.fichier_sources(&p), format!("{EN_TETE}\n"));
    }

    #[test]
    fn ecriture_atomique_remplace_et_ne_laisse_rien() {
        let t = Temp::nouveau("sources");
        let c = t.0.join(NOM_FICHIER);
        ecrire_atomique(&c, "un\n").expect("1");
        ecrire_atomique(&c, "deux\ntrois\n").expect("2");
        assert_eq!(fs::read_to_string(&c).expect("lu"), "\u{FEFF}deux\r\ntrois\r\n");
        assert_eq!(fs::read_dir(&t.0).expect("dossier").count(), 1, "pas de temporaire laissé");
    }
}
