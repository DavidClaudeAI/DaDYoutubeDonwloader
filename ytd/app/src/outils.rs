//! Les outils extérieurs (cadrage §6.6) : yt-dlp (dans `%LOCALAPPDATA%\YTD\outils`), ffmpeg, ffprobe, node.
//!
//! ffmpeg : le **premier qui possède `hevc_nvenc` et un ffprobe à côté**, cherché seulement dans les entrées
//! **absolues** du PATH (essai L0-⑥ : lancé par l'Explorateur, une entrée relative faisait trouver un ffmpeg dans le
//! dossier courant). Chemins complets, affichés dans les réglages.

use std::path::{Path, PathBuf};

use crate::processus;
use crate::{config, journal};

#[derive(Debug, Clone, Default)]
pub struct Outils {
    pub ytdlp: Option<PathBuf>,
    pub ffmpeg: Option<PathBuf>,
    pub ffprobe: Option<PathBuf>,
    pub node: Option<PathBuf>,
    /// ffmpeg trouvé sans `hevc_nvenc` : la copie marche, la conversion non.
    pub sans_nvenc: bool,
}

pub fn dossier_outils() -> PathBuf {
    config::dossier_donnees().join("outils")
}

/// Les fichiers `nom` présents dans les entrées absolues du PATH, dans l'ordre.
pub fn candidats(nom: &str) -> Vec<PathBuf> {
    candidats_dans(&std::env::var_os("PATH").unwrap_or_default(), nom)
}

fn candidats_dans(path: &std::ffi::OsStr, nom: &str) -> Vec<PathBuf> {
    let mut v = Vec::new();
    for d in std::env::split_paths(path).filter(|d| d.is_absolute()) {
        let p = d.join(nom);
        if p.is_file() && !v.iter().any(|x: &PathBuf| x.as_os_str().eq_ignore_ascii_case(p.as_os_str())) {
            v.push(p);
        }
    }
    v
}

fn a_nvenc(ffmpeg: &Path) -> bool {
    processus::executer_borne(ffmpeg, &["-hide_banner".into(), "-encoders".into()], 30)
        .map(|(_, sortie, _)| sortie.contains("hevc_nvenc"))
        .unwrap_or(false)
}

impl Outils {
    pub fn trouver() -> Outils {
        let mut o = Outils::default();
        let ytdlp = dossier_outils().join("yt-dlp.exe");
        o.ytdlp = ytdlp.is_file().then_some(ytdlp);
        let ffmpegs: Vec<PathBuf> =
            candidats("ffmpeg.exe").into_iter().filter(|f| f.with_file_name("ffprobe.exe").is_file()).collect();
        let choisi = ffmpegs.iter().find(|f| a_nvenc(f)).cloned();
        o.sans_nvenc = choisi.is_none() && !ffmpegs.is_empty();
        o.ffmpeg = choisi.or_else(|| ffmpegs.first().cloned());
        o.ffprobe = o.ffmpeg.as_ref().map(|f| f.with_file_name("ffprobe.exe"));
        o.node = candidats("node.exe").into_iter().next();
        journal::ecrire(
            "moteur",
            &format!(
                "outils : yt-dlp {} ; ffmpeg {} ; node {}{}",
                o.ytdlp.as_ref().map_or("ABSENT".into(), |p| p.display().to_string()),
                o.ffmpeg.as_ref().map_or("ABSENT".into(), |p| p.display().to_string()),
                o.node.as_ref().map_or("ABSENT".into(), |p| p.display().to_string()),
                if o.sans_nvenc { " (sans hevc_nvenc)" } else { "" }
            ),
        );
        o
    }

    pub fn version_ytdlp(&self) -> Option<String> {
        let y = self.ytdlp.as_ref()?;
        processus::executer_borne(y, &["--version".into()], 60).ok().map(|(_, s, _)| s.trim().to_string()).filter(|s| !s.is_empty())
    }

    /// Vide le cache de yt-dlp au démarrage, comme `server.js`.
    pub fn vider_cache(&self) {
        if let Some(y) = &self.ytdlp {
            let _ = processus::executer_borne(y, &["--rm-cache-dir".into()], 60);
        }
    }

    /// Met yt-dlp à jour (une fois par jour, seulement quand rien ne tourne) : copie `.bak` **avant** `-U` (qui
    /// remplace le fichier sur place), retour à la copie si la nouvelle version ne répond plus.
    pub fn mettre_a_jour_ytdlp(&self) -> Result<String, String> {
        let y = self.ytdlp.as_ref().ok_or("yt-dlp absent")?;
        // La date est écrite même en cas d'échec : pas de nouvel essai toutes les 5 s (revue n° 2).
        let _ = std::fs::write(dossier_outils().join("derniere-maj.txt"), crate::service::maintenant().to_string());
        // On ne sauvegarde qu'une version qui répond : jamais un exécutable cassé par-dessus la bonne copie.
        if self.version_ytdlp().is_none() {
            journal::ecrire("moteur", "yt-dlp ne répond pas : pas de mise à jour, copie de sécurité gardée");
            return Err("yt-dlp ne répond pas".into());
        }
        let avant = self.version_ytdlp().unwrap_or_default();
        let bak = y.with_extension("exe.bak");
        std::fs::copy(y, &bak).map_err(|e| format!("copie de sécurité impossible ({e})"))?;
        // Borné : un `-U` bloqué ne gèle jamais la file.
        let r = processus::executer_borne(y, &["-U".into()], 300);
        let code = r.as_ref().map(|x| x.0).unwrap_or(1);
        match self.version_ytdlp() {
            // Jamais « à jour » sur un échec (passe finale : pas de rapport faussement rassurant).
            Some(v) if code != 0 => {
                journal::ecrire("moteur", &format!("vérification de yt-dlp impossible (code {code}) : {v} gardé"));
                Err(format!("vérification impossible (réseau ?) : version {v} gardée"))
            }
            Some(v) if v == avant => {
                journal::ecrire("moteur", &format!("yt-dlp déjà à jour : {v}"));
                Ok(format!("déjà à jour ({v})"))
            }
            Some(v) => {
                journal::ecrire("moteur", &format!("yt-dlp mis à jour : {avant} → {v}"));
                Ok(format!("mis à jour vers {v}"))
            }
            None => {
                let remis = std::fs::copy(&bak, y).is_ok();
                journal::ecrire(
                    "moteur",
                    &format!("mise à jour de yt-dlp ratée ({:?}) : version précédente {}", r.map(|x| x.0), if remis { "remise" } else { "NON remise" }),
                );
                Err("la nouvelle version ne répond pas : la précédente a été remise".into())
            }
        }
    }

    /// Dernière mise à jour il y a plus d'un jour ?
    pub fn mise_a_jour_due(&self) -> bool {
        let derniere = std::fs::read_to_string(dossier_outils().join("derniere-maj.txt"))
            .ok()
            .and_then(|s| s.trim().parse::<u64>().ok())
            .unwrap_or(0);
        self.ytdlp.is_some() && crate::service::maintenant().saturating_sub(derniere) > 24 * 3600
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn les_entrees_relatives_du_path_sont_ignorees() {
        // Le dossier courant des tests est `ytd/app` : « ..\target\… » est une entrée relative qui existe vraiment.
        let relatif = Path::new(r"..\target\ytd-outils-test-relatif");
        let absolu = std::env::temp_dir().join(format!("ytd-outils-test-{}", std::process::id()));
        for d in [relatif, absolu.as_path()] {
            std::fs::create_dir_all(d).expect("dossier");
            std::fs::write(d.join("outil.exe"), b"x").expect("faux outil");
        }
        let path = std::env::join_paths([relatif, absolu.as_path()]).expect("PATH");
        assert_eq!(candidats_dans(&path, "outil.exe"), vec![absolu.join("outil.exe")]);
        let _ = std::fs::remove_dir_all(relatif);
        let _ = std::fs::remove_dir_all(&absolu);
    }
}
