//! La recette de téléchargement et de préparation, **figée dans les tests** (garantie G11, cadrage §6.6).
//!
//! Reprise de `backend/server.js` : même choix de qualité (meilleure ≤ 2160p, SDR d'abord ; ordre de codecs par défaut
//! de yt-dlp, AV1 en tête), même conversion pour Resolve (H.264, HEVC, AV1 8 bits copiés ; VP9 et AV1 10 bits →
//! HEVC NVENC ; son → AAC sauf s'il l'est déjà). Écarts voulus, chacun nommé dans un test :
//! - cookies **conditionnels** (essai 3 seulement, compte de secours) ;
//! - champs `channel`, `live_status`, `availability`, `filesize_approx` demandés en plus ;
//! - modèle de sortie fondé sur `<id>-<clé>` dans `.ytd-en-cours` ;
//! - **retrait du `--user-agent` Chrome/120 figé** (incohérent avec des cookies récents ; yt-dlp choisit le sien) ;
//! - `--ffmpeg-location` : yt-dlp utilise le ffmpeg choisi par YTD (pas celui de `System32`, essai L0-⑥) ;
//! - `--no-playlist` et `--` avant l'adresse ;
//! - jamais `-v` (le journal ne reçoit pas les détails de yt-dlp).

use std::path::Path;

use serde_json::Value;

use crate::file::Suite;
use crate::memoire::Infos;

pub const HAUTEUR_MAX: u32 = 2160;

pub fn selecteur_prefere() -> String {
    format!("bv*[height<={h}][dynamic_range=SDR]+ba/bv*[height<={h}]+ba/b[height<={h}]/b", h = HAUTEUR_MAX)
}

pub fn selecteur_repli() -> String {
    format!("b[height<={HAUTEUR_MAX}]/b")
}

/// Champs demandés à l'étape « informations » (JSON filtré, quelques centaines d'octets).
pub const CHAMPS_INFOS: &str =
    "%(.{title,channel,uploader,duration,thumbnail,live_status,availability,filesize_approx})j";

fn texte(p: &Path) -> String {
    p.to_string_lossy().into_owned()
}

fn communs(cookies: Option<&Path>, ffmpeg_dossier: Option<&Path>, node: Option<&Path>) -> Vec<String> {
    // Node en chemin complet quand il est connu : yt-dlp ne le cherche alors pas lui-même (pas de programme posé
    // dans un dossier relatif du PATH).
    // `--ignore-config` d'abord : aucun fichier de configuration de yt-dlp sur le PC ne peut changer la recette (un
    // `--cookies-from-browser` y ferait lire le compte principal, contre D1 ; revue n° 2).
    let mut a: Vec<String> = vec!["--ignore-config".into()];
    match node {
        // Avec Node connu : les autres moteurs (deno, actif par défaut) sont coupés, seul ce Node sert.
        Some(n) => a.extend(["--no-js-runtimes".into(), "--js-runtimes".into(), format!("node:{}", texte(n))]),
        None => a.extend(["--js-runtimes".into(), "node".into()]),
    }
    if let Some(c) = cookies {
        a.extend(["--cookies".into(), texte(c)]);
    }
    if let Some(f) = ffmpeg_dossier {
        a.extend(["--ffmpeg-location".into(), texte(f)]);
    }
    a.extend(["--encoding".into(), "utf-8".into(), "--no-playlist".into()]);
    a
}

/// Arguments de l'étape « informations ». `url` vient toujours de [`crate::VideoId::url`].
pub fn args_infos(url: &str, cookies: Option<&Path>, node: Option<&Path>) -> Vec<String> {
    let mut a = communs(cookies, None, node);
    a.extend(["--print".into(), CHAMPS_INFOS.into(), "--skip-download".into(), "--".into(), url.into()]);
    a
}

/// Arguments du téléchargement pour l'essai donné (1 : format préféré ; 2 : repli ; 3 : préféré + cookies).
pub fn args_telechargement(
    url: &str,
    essai: u8,
    modele_sortie: &Path,
    cookies: Option<&Path>,
    ffmpeg_dossier: Option<&Path>,
    node: Option<&Path>,
    section: Option<&str>,
) -> Vec<String> {
    let selecteur = if essai == 2 { selecteur_repli() } else { selecteur_prefere() };
    let mut a = communs(if essai == 3 { cookies } else { None }, ffmpeg_dossier, node);
    a.extend([
        "--sleep-requests".into(),
        "1".into(),
        "-f".into(),
        selecteur,
        "--merge-output-format".into(),
        // Un passage en .mp4 : sa liste de montage garde « temps 0 = début demandé » ; le .mkv, lui, fait partir l'image
        // de l'image clé précédente (essai réel du 29/12 : 1,4 s d'écart).
        if section.is_some() { "mp4" } else { "mkv" }.into(),
        "--fixup".into(),
        "detect_or_warn".into(),
        "--newline".into(),
        "--progress".into(),
        "--print".into(),
        "after_move:filepath".into(),
        "-o".into(),
        texte(modele_sortie),
    ]);
    // Un passage (cadrage passage) : yt-dlp le fait récupérer par ffmpeg, qui écrit son avancement sur la sortie
    // (`out_time_us=…`, essai réel du 29/12). `section` vient de `Passage::section` : uniquement des nombres.
    if let Some(s) = section {
        a.extend([
            "--download-sections".into(),
            s.into(),
            "--downloader-args".into(),
            "ffmpeg:-progress pipe:1 -nostats".into(),
        ]);
    }
    a.extend(["--".into(), url.into()]);
    a
}

/// Où couper la source à la préparation, pour un passage (cadrage passage, règles 1 à 3).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Coupe {
    /// Position du début du passage dans la source (secondes).
    pub depuis: f64,
    /// Durée du passage (secondes) : c'est aussi la durée attendue du fichier final.
    pub duree: f64,
}

/// La taille annoncée, proratisée à la section d'un passage récupéré par morceau (règle 10).
pub fn taille_attendue(infos: &Infos, passage: Option<crate::Passage>) -> Option<u64> {
    let t = infos.taille?;
    match (passage, infos.duree) {
        (Some(p), Some(d)) if d > 0.0 && p.par_morceau(d) => {
            let s = p.section_bornes(d)?;
            Some((t as f64 * (s.duree() / d).min(1.0)) as u64)
        }
        _ => Some(t),
    }
}

/// Ce que contient la source d'un passage, reconnu à sa durée.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SourcePassage {
    /// La section récupérée par morceau : son temps 0 est le début de la section (essai réel du 29/12, en .mp4).
    Section,
    /// La vidéo entière (long passage, ou yt-dlp retombé sur le téléchargement normal) : temps absolu.
    Entiere,
}

/// Reconnaît la source à sa durée (règle 1 ; relecture du 29/12) : la plus proche de la section ou de la vidéo
/// entière, à condition d'en être assez près. `None` : source inattendue, à retélécharger plutôt que mal couper.
pub fn reconnaitre_source(passage: &crate::Passage, duree_video: f64, duree_source: Option<f64>) -> Option<SourcePassage> {
    let d = duree_source?;
    let ecart_entiere = (d - duree_video).abs();
    let ecart_section = passage
        .par_morceau(duree_video)
        .then(|| passage.section_bornes(duree_video))
        .flatten()
        .map(|s| (d - s.duree()).abs());
    match ecart_section {
        Some(e) if e <= 1.5 && e <= ecart_entiere => Some(SourcePassage::Section),
        _ if ecart_entiere <= 2.5 => Some(SourcePassage::Entiere),
        _ => None,
    }
}

/// La coupe d'un passage dans une source reconnue : où commencer, et combien de temps.
pub fn coupe(passage: &crate::Passage, duree_video: f64, source: SourcePassage) -> Result<Coupe, String> {
    let b = passage.bornes(duree_video)?;
    let depuis = match source {
        SourcePassage::Entiere => b.debut,
        SourcePassage::Section => b.debut - passage.section_bornes(duree_video).map_or(0.0, |s| s.debut),
    };
    Ok(Coupe { depuis, duree: b.duree() })
}

/// Ce que yt-dlp a répondu à l'étape « informations », ou un refus clair (direct, privée, membres…).
pub fn lire_infos(sortie: &str) -> Result<Infos, String> {
    let ligne = sortie.lines().rev().find(|l| l.trim_start().starts_with('{')).ok_or("réponse de yt-dlp illisible")?;
    let v: Value = serde_json::from_str(ligne).map_err(|_| "réponse de yt-dlp illisible".to_string())?;
    let s = |k: &str| v.get(k).and_then(Value::as_str).unwrap_or("").to_string();
    match s("live_status").as_str() {
        "is_live" => return Err("C'est un direct en cours : il sera téléchargeable une fois terminé.".into()),
        "is_upcoming" => return Err("C'est une première à venir : pas encore diffusée.".into()),
        "post_live" => return Err("Le direct vient de finir : YouTube le prépare encore, réessaie plus tard.".into()),
        _ => {}
    }
    match s("availability").as_str() {
        "private" => return Err("Vidéo privée.".into()),
        "premium_only" => return Err("Vidéo réservée à YouTube Premium.".into()),
        "subscriber_only" => return Err("Vidéo réservée aux membres de la chaîne.".into()),
        _ => {}
    }
    let chaine = if s("channel").is_empty() { s("uploader") } else { s("channel") };
    Ok(Infos {
        titre: s("title"),
        chaine,
        duree: v.get("duration").and_then(Value::as_f64),
        taille: v.get("filesize_approx").and_then(Value::as_f64).map(|f| f as u64),
        vignette: v.get("thumbnail").and_then(Value::as_str).map(str::to_string),
    })
}

/// Ce que l'erreur de yt-dlp veut dire, et quoi faire ensuite (ordre des essais, cadrage §6.3).
pub fn classer_echec_ytdlp(sortie_erreur: &str, essai: u8, secours_disponible: bool) -> (String, Suite) {
    let e = sortie_erreur;
    let format = e.contains("nsig extraction failed")
        || e.contains("SABR")
        || e.contains("HTTP Error 403")
        || e.contains("Server returned 403")
        || e.contains("403 Forbidden")
        || e.contains("Requested format is not available");
    let robot = e.contains("Sign in to confirm") || e.contains("not a bot");
    let age = e.contains("confirm your age") || e.contains("age-restricted") || e.contains("Sign in to confirm your age");
    let refus = [
        ("Private video", "Vidéo privée."),
        ("Video unavailable", "Vidéo indisponible (supprimée ou bloquée)."),
        ("has been removed", "Vidéo supprimée."),
        ("members-only", "Vidéo réservée aux membres de la chaîne."),
        ("Join this channel", "Vidéo réservée aux membres de la chaîne."),
        ("not available in your country", "Vidéo bloquée dans ton pays."),
    ];
    if (robot || age) && essai < 3 && secours_disponible {
        let pourquoi = if age { "limitée par l'âge" } else { "YouTube demande une connexion" };
        return (format!("{pourquoi} : nouvel essai avec le compte de secours"), Suite::EssaiSuivant(3));
    }
    if format && essai == 1 {
        return ("format refusé par YouTube : nouvel essai avec un format de repli".into(), Suite::EssaiSuivant(2));
    }
    if let Some((_, message)) = refus.iter().find(|(motif, _)| e.contains(motif)) {
        return ((*message).into(), Suite::Definitive);
    }
    if robot || age {
        if !secours_disponible {
            return ("YouTube demande une connexion : reconnecte le compte de secours, la vidéo repartira seule.".into(), Suite::AttendreConnexion);
        }
        return (
            "YouTube bloque encore, même avec le compte de secours : reconnecte-le, ou réessaie plus tard.".into(),
            Suite::Definitive,
        );
    }
    if format {
        return ("YouTube refuse le téléchargement : yt-dlp va être mis à jour, réessaie plus tard.".into(), Suite::Definitive);
    }
    let derniere = e.lines().rev().find(|l| l.contains("ERROR")).unwrap_or("erreur inconnue de yt-dlp");
    (derniere.trim().chars().take(300).collect(), Suite::Definitive)
}

/// Les cookies du compte de secours ont-ils été refusés par YouTube (expirés) ?
pub fn cookies_expires(sortie_erreur: &str) -> bool {
    sortie_erreur.contains("cookies are no longer valid")
}

/// L'avancement d'une ligne `[download]  42.3% of …` de yt-dlp, entre 0 et 1.
pub fn progression_ytdlp(ligne: &str) -> Option<f32> {
    let reste = ligne.trim_start().strip_prefix("[download]")?.trim_start();
    let pourcent = reste.split('%').next()?.trim();
    (reste.contains('%')).then(|| pourcent.parse::<f32>().ok()).flatten().map(|p| (p / 100.0).clamp(0.0, 1.0))
}

/// Plan de préparation de l'image pour Resolve (constaté sur Resolve 21.1 / RTX 3080 Ti, voir `server.js`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PlanImage {
    pub copie: bool,
    pub dix_bits: bool,
}

pub fn plan_image(codec: &str, pix_fmt: &str) -> PlanImage {
    let dix_bits = pix_fmt.contains("10");
    let copie = matches!(codec, "h264" | "hevc") || (codec == "av1" && !dix_bits);
    PlanImage { copie, dix_bits }
}

/// Arguments de ffmpeg pour produire le `.mp4` final. `son` : codec du son, s'il y en a un.
/// `coupe` : un passage, toujours réencodé (seule une conversion coupe à l'image près ; règle 2), `-ss` avant `-i`.
pub fn args_ffmpeg(source: &Path, sortie: &Path, plan: PlanImage, son: Option<&str>, coupe: Option<Coupe>) -> Vec<String> {
    let mut a: Vec<String> = ["-y", "-hide_banner", "-v", "error"].map(String::from).to_vec();
    let plan = if coupe.is_some() { PlanImage { copie: false, ..plan } } else { plan };
    if let Some(c) = coupe {
        a.extend(["-ss".into(), format!("{:.3}", c.depuis)]);
    }
    a.push("-i".into());
    a.push(texte(source));
    if let Some(c) = coupe {
        a.extend(["-t".into(), format!("{:.3}", c.duree)]);
    }
    a.extend(["-map".into(), "0:v:0".into()]);
    if son.is_some() {
        a.extend(["-map".into(), "0:a:0".into()]);
    }
    if plan.copie {
        a.extend(["-c:v".into(), "copy".into()]);
    } else {
        a.extend(
            [
                "-c:v", "hevc_nvenc", "-preset", "p6", "-tune", "hq", "-rc", "vbr", "-cq", "19", "-b:v", "0", "-pix_fmt",
                if plan.dix_bits { "p010le" } else { "yuv420p" },
                "-profile:v",
                if plan.dix_bits { "main10" } else { "main" },
                "-tag:v", "hvc1",
            ]
            .map(String::from),
        );
    }
    match son {
        // Un passage : le son est réencodé aussi, pour être coupé au même instant que l'image (relecture du 29/12).
        Some("aac") if coupe.is_none() => a.extend(["-c:a".into(), "copy".into()]),
        Some(_) => a.extend(["-c:a".into(), "aac".into(), "-b:a".into(), "320k".into()]),
        None => {}
    }
    a.extend(["-movflags", "+faststart", "-progress", "pipe:1", "-nostats"].map(String::from));
    a.push(texte(sortie));
    a
}

/// Le disque s'est rempli pendant l'écriture (yt-dlp ou ffmpeg) : le projet attend de la place, sans erreur.
pub fn disque_plein(sortie_erreur: &str) -> bool {
    let e = sortie_erreur.to_lowercase();
    e.contains("no space left on device") || e.contains("errno 28") || e.contains("not enough space")
        || e.contains("espace insuffisant") || e.contains("[winerror 112]")
}

/// La carte graphique a-t-elle refusé l'encodage (pilote, sessions occupées par Resolve) ? → décision D3.
pub fn nvenc_indisponible(sortie_erreur: &str) -> bool {
    let e = sortie_erreur.to_lowercase();
    e.contains("nvenc")
        && (e.contains("openencodesessionex failed") || e.contains("no capable devices") || e.contains("out of memory")
            || e.contains("cannot load") || e.contains("incompatible client key"))
}

/// Avancement de ffmpeg (`out_time_us=…` de `-progress pipe:1`) rapporté à la durée.
pub fn progression_ffmpeg(ligne: &str, duree: Option<f64>) -> Option<f32> {
    let us: f64 = ligne.trim().strip_prefix("out_time_us=")?.parse().ok()?;
    let d = duree.filter(|d| *d > 0.0)?;
    Some(((us / 1e6) / d).clamp(0.0, 1.0) as f32)
}

/// La vérification (cadrage §6.3, constat 39) : la durée relue doit correspondre à celle annoncée, à `tolerance` près
/// (2 s pour une vidéo entière, 0,5 s pour un passage).
pub fn duree_conforme(attendue: Option<f64>, relue: f64, tolerance: f64) -> bool {
    match attendue {
        Some(a) if a > 0.0 => (a - relue).abs() <= tolerance,
        _ => relue > 0.0,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    const URL: &str = "https://www.youtube.com/watch?v=dQw4w9WgXcQ";

    /// G11 : la recette de référence, argument par argument. Toute dérive casse ce test.
    #[test]
    fn g11_recette_du_telechargement_figee() {
        let a = args_telechargement(URL, 1, Path::new(r"D:\P\.ytd-en-cours\id-1.source.%(ext)s"), None, Some(Path::new(r"C:\ff\bin")), None, None);
        assert_eq!(
            a,
            [
                "--ignore-config", "--js-runtimes", "node", "--ffmpeg-location", r"C:\ff\bin", "--encoding", "utf-8", "--no-playlist",
                "--sleep-requests", "1",
                "-f", "bv*[height<=2160][dynamic_range=SDR]+ba/bv*[height<=2160]+ba/b[height<=2160]/b",
                "--merge-output-format", "mkv", "--fixup", "detect_or_warn", "--newline", "--progress",
                "--print", "after_move:filepath", "-o", r"D:\P\.ytd-en-cours\id-1.source.%(ext)s", "--", URL,
            ]
        );
    }

    #[test]
    fn g11_ecart_nomme_pas_de_user_agent_ni_de_verbeux() {
        for essai in 1..=3 {
            let a = args_telechargement(URL, essai, Path::new("o"), Some(Path::new("c.txt")), None, None, None);
            assert!(!a.iter().any(|x| x == "--user-agent" || x == "-v" || x == "--verbose"));
        }
        assert!(!args_infos(URL, None, None).iter().any(|x| x == "--user-agent"));
    }

    #[test]
    fn g11_ecart_nomme_cookies_a_l_essai_3_seulement() {
        let c = PathBuf::from(r"D:\P\.ytd-en-cours\cookies-id-1.txt");
        assert!(!args_telechargement(URL, 1, Path::new("o"), Some(&c), None, None, None).iter().any(|x| x == "--cookies"));
        assert!(!args_telechargement(URL, 2, Path::new("o"), Some(&c), None, None, None).iter().any(|x| x == "--cookies"));
        let a3 = args_telechargement(URL, 3, Path::new("o"), Some(&c), None, None, None);
        let i = a3.iter().position(|x| x == "--cookies").expect("cookies à l'essai 3");
        assert_eq!(a3[i + 1], c.to_string_lossy());
    }

    #[test]
    fn g11_ecart_nomme_node_en_chemin_complet() {
        let a = args_infos(URL, None, Some(Path::new(r"C:\Program Files\nodejs\node.exe")));
        assert_eq!(&a[..4], ["--ignore-config", "--no-js-runtimes", "--js-runtimes", r"node:C:\Program Files\nodejs\node.exe"]);
    }

    #[test]
    fn g11_essai_2_prend_le_repli() {
        let a = args_telechargement(URL, 2, Path::new("o"), None, None, None, None);
        let i = a.iter().position(|x| x == "-f").expect("-f");
        assert_eq!(a[i + 1], "b[height<=2160]/b");
    }

    #[test]
    fn g2_l_adresse_est_toujours_apres_le_separateur() {
        let url = crate::VideoId::nouveau("-abcdefghij").expect("id").url();
        for a in [args_infos(&url, None, None), args_telechargement(&url, 1, Path::new("o"), None, None, None, None)] {
            let n = a.len();
            assert_eq!((a[n - 2].as_str(), a[n - 1].as_str()), ("--", url.as_str()));
        }
    }

    #[test]
    fn g11_recette_des_infos_figee() {
        assert_eq!(
            args_infos(URL, None, None),
            ["--ignore-config", "--js-runtimes", "node", "--encoding", "utf-8", "--no-playlist", "--print", CHAMPS_INFOS, "--skip-download", "--", URL]
        );
    }

    #[test]
    fn lecture_des_infos_et_refus_clairs() {
        let i = lire_infos(r#"{"title":"Titre","channel":"Chaîne","duration":313.7,"thumbnail":"https://i/x.jpg","live_status":"not_live","availability":"public","filesize_approx":900000000}"#)
            .expect("infos");
        assert_eq!((i.titre.as_str(), i.chaine.as_str(), i.duree, i.taille), ("Titre", "Chaîne", Some(313.7), Some(900_000_000)));
        assert!(lire_infos(r#"{"title":"x","live_status":"is_live"}"#).unwrap_err().contains("direct"));
        assert!(lire_infos(r#"{"title":"x","live_status":"is_upcoming"}"#).unwrap_err().contains("première"));
        assert!(lire_infos(r#"{"title":"x","availability":"subscriber_only"}"#).unwrap_err().contains("membres"));
        assert_eq!(lire_infos(r#"{"title":"x","uploader":"U"}"#).expect("ok").chaine, "U");
        assert!(lire_infos("rien").is_err());
    }

    #[test]
    fn ordre_des_essais() {
        let (_, s) = classer_echec_ytdlp("ERROR: nsig extraction failed", 1, true);
        assert_eq!(s, Suite::EssaiSuivant(2));
        let (_, s) = classer_echec_ytdlp("ERROR: Sign in to confirm you're not a bot", 1, true);
        assert_eq!(s, Suite::EssaiSuivant(3));
        let (_, s) = classer_echec_ytdlp("ERROR: Sign in to confirm you're not a bot", 2, true);
        assert_eq!(s, Suite::EssaiSuivant(3));
        let (m, s) = classer_echec_ytdlp("ERROR: Sign in to confirm you're not a bot", 1, false);
        assert_eq!(s, Suite::AttendreConnexion);
        assert!(m.contains("compte de secours"));
        // Cookies refusés à l'essai 3 : ils viennent d'être effacés, la vidéo attend la reconnexion.
        let (_, s) = classer_echec_ytdlp("ERROR: Sign in to confirm you're not a bot", 3, false);
        assert_eq!(s, Suite::AttendreConnexion);
        let (_, s) = classer_echec_ytdlp("ERROR: Sign in to confirm your age", 1, false);
        assert_eq!(s, Suite::AttendreConnexion);
        let (m, s) = classer_echec_ytdlp("ERROR: Sign in to confirm you're not a bot", 3, true);
        assert_eq!(s, Suite::Definitive);
        assert!(m.contains("même avec le compte de secours"));
        let (m, s) = classer_echec_ytdlp("ERROR: [youtube] x: Private video. Sign in if you've been granted access", 1, true);
        assert_eq!((m.as_str(), s), ("Vidéo privée.", Suite::Definitive));
        let (_, s) = classer_echec_ytdlp("ERROR: HTTP Error 403: Forbidden", 2, true);
        assert_eq!(s, Suite::Definitive);
    }

    #[test]
    fn progression_de_yt_dlp() {
        assert_eq!(progression_ytdlp("[download]  42.5% of  899.25MiB at 88.39MiB/s ETA 00:00"), Some(0.425));
        assert_eq!(progression_ytdlp("[download] 100% of  899.25MiB in 00:00:16"), Some(1.0));
        assert_eq!(progression_ytdlp("[download] Destination: x.webm"), None);
        assert_eq!(progression_ytdlp("[youtube] x: Downloading webpage"), None);
    }

    #[test]
    fn plan_de_preparation_repris_de_server_js() {
        assert_eq!(plan_image("h264", "yuv420p"), PlanImage { copie: true, dix_bits: false });
        assert_eq!(plan_image("hevc", "yuv420p10le"), PlanImage { copie: true, dix_bits: true });
        assert!(plan_image("av1", "yuv420p").copie);
        assert_eq!(plan_image("av1", "yuv420p10le"), PlanImage { copie: false, dix_bits: true });
        assert_eq!(plan_image("vp9", "yuv420p"), PlanImage { copie: false, dix_bits: false });
    }

    #[test]
    fn g11_recette_ffmpeg_figee() {
        let a = args_ffmpeg(Path::new("s.mkv"), Path::new("o.mp4"), plan_image("vp9", "yuv420p"), Some("opus"), None);
        assert_eq!(
            a,
            [
                "-y", "-hide_banner", "-v", "error", "-i", "s.mkv", "-map", "0:v:0", "-map", "0:a:0", "-c:v", "hevc_nvenc",
                "-preset", "p6", "-tune", "hq", "-rc", "vbr", "-cq", "19", "-b:v", "0", "-pix_fmt", "yuv420p",
                "-profile:v", "main", "-tag:v", "hvc1", "-c:a", "aac", "-b:a", "320k", "-movflags", "+faststart",
                "-progress", "pipe:1", "-nostats", "o.mp4",
            ]
        );
        let b = args_ffmpeg(Path::new("s.mkv"), Path::new("o.mp4"), plan_image("av1", "yuv420p"), Some("aac"), None);
        assert!(b.windows(2).any(|w| w == ["-c:v", "copy"]) && b.windows(2).any(|w| w == ["-c:a", "copy"]));
        let c = args_ffmpeg(Path::new("s.mkv"), Path::new("o.mp4"), plan_image("h264", "yuv420p"), None, None);
        assert!(!c.iter().any(|x| x == "0:a:0" || x == "-c:a"));
    }

    #[test]
    fn carte_graphique_occupee_reconnue() {
        assert!(nvenc_indisponible("[hevc_nvenc @ 0x1] OpenEncodeSessionEx failed: out of memory (10)"));
        assert!(nvenc_indisponible("[hevc_nvenc @ 0x1] No capable devices found"));
        assert!(!nvenc_indisponible("Invalid data found when processing input"));
    }

    #[test]
    fn g11_ecart_nomme_configuration_ignoree() {
        assert_eq!(args_infos(URL, None, None)[0], "--ignore-config");
        assert_eq!(args_telechargement(URL, 3, Path::new("o"), None, None, None, None)[0], "--ignore-config");
    }

    #[test]
    fn disque_plein_reconnu() {
        assert!(disque_plein("ERROR: unable to write data: [Errno 28] No space left on device"));
        assert!(disque_plein("av_interleaved_write_frame(): No space left on device"));
        assert!(!disque_plein("HTTP Error 403"));
    }

    #[test]
    fn verification_de_la_duree() {
        assert!(duree_conforme(Some(313.78), 313.0, 2.0));
        assert!(!duree_conforme(Some(313.78), 200.0, 2.0));
        assert!(duree_conforme(None, 12.0, 2.0));
        assert!(!duree_conforme(None, 0.0, 2.0));
        assert_eq!(progression_ffmpeg("out_time_us=156890000", Some(313.78)), Some(0.5));
    }

    #[test]
    fn un_passage_ajoute_la_section_et_l_avancement_de_ffmpeg() {
        let a = args_telechargement(URL, 1, Path::new("o"), None, None, None, Some("*752-761"));
        let n = a.len();
        assert_eq!(
            a[n - 6..],
            ["--download-sections", "*752-761", "--downloader-args", "ffmpeg:-progress pipe:1 -nostats", "--", URL]
        );
        assert!(a.windows(2).any(|w| w == ["--merge-output-format", "mp4"]), "passage en .mp4");
        // Aux trois essais.
        for essai in 1..=3 {
            assert!(args_telechargement(URL, essai, Path::new("o"), None, None, None, Some("*0-7")).iter().any(|x| x == "*0-7"));
        }
    }

    #[test]
    fn coupe_dans_la_section_ou_en_temps_absolu() {
        use SourcePassage::{Entiere, Section};
        let p = crate::Passage::nouveau(Some(754), Some(759)).expect("ok").expect("passage");
        // Section *752-761 (9 s) : le début est à 2 s dans la source.
        assert_eq!(reconnaitre_source(&p, 5467.0, Some(9.01)), Some(Section));
        assert_eq!(coupe(&p, 5467.0, Section), Ok(Coupe { depuis: 2.0, duree: 5.0 }));
        // yt-dlp a rendu la vidéo entière : temps absolu.
        assert_eq!(reconnaitre_source(&p, 5467.0, Some(5466.5)), Some(Entiere));
        assert_eq!(coupe(&p, 5467.0, Entiere), Ok(Coupe { depuis: 754.0, duree: 5.0 }));
        // Ni l'une ni l'autre, ou durée inconnue : à retélécharger.
        assert_eq!(reconnaitre_source(&p, 5467.0, Some(40.0)), None);
        assert_eq!(reconnaitre_source(&p, 5467.0, None), None);
        // Début à 1 s : marge bornée à 0.
        let p1 = crate::Passage::nouveau(Some(1), Some(5)).expect("ok").expect("passage");
        assert_eq!(coupe(&p1, 5467.0, Section), Ok(Coupe { depuis: 1.0, duree: 4.0 }));
        // Long passage : téléchargé en entier.
        let long = crate::Passage::nouveau(Some(60), None).expect("ok").expect("passage");
        assert_eq!(reconnaitre_source(&long, 600.0, Some(599.2)), Some(Entiere));
        assert_eq!(coupe(&long, 600.0, Entiere), Ok(Coupe { depuis: 60.0, duree: 540.0 }));
        // Vidéo très courte : section et vidéo presque confondues → la plus proche.
        let mini = crate::Passage::nouveau(Some(5), Some(8)).expect("ok").expect("passage");
        assert_eq!(reconnaitre_source(&mini, 14.0, Some(7.0)), Some(Section));
        assert_eq!(reconnaitre_source(&mini, 14.0, Some(13.9)), Some(Entiere));
        assert!(coupe(&p, 700.0, Section).is_err());
    }

    #[test]
    fn un_passage_est_toujours_reencode_et_coupe_avant_la_lecture() {
        let c = Coupe { depuis: 2.0, duree: 5.0 };
        let a = args_ffmpeg(Path::new("s.mkv"), Path::new("o.mp4"), plan_image("h264", "yuv420p"), Some("aac"), Some(c));
        let i = a.iter().position(|x| x == "-i").expect("-i");
        assert_eq!(a[i - 2..i], ["-ss", "2.000"]);
        assert_eq!(a[i + 2..i + 4], ["-t", "5.000"]);
        assert!(a.iter().any(|x| x == "hevc_nvenc"), "réencodé même si l'image pourrait être copiée");
    }

    #[test]
    fn refus_de_ffmpeg_pendant_la_recuperation_d_un_passage() {
        let (_, suite) = classer_echec_ytdlp("[https @ 0x1] HTTP error 403 Forbidden\nServer returned 403 Forbidden (access denied)", 1, false);
        assert_eq!(suite, Suite::EssaiSuivant(2));
    }

    #[test]
    fn taille_attendue_proratisee_a_la_section() {
        let infos = Infos { duree: Some(1000.0), taille: Some(1_000_000), ..Infos::default() };
        let court = crate::Passage::nouveau(Some(100), Some(106)).expect("ok");
        assert_eq!(taille_attendue(&infos, court), Some(10_000), "section de 10 s sur 1000");
        let long = crate::Passage::nouveau(Some(100), None).expect("ok");
        assert_eq!(taille_attendue(&infos, long), Some(1_000_000), "téléchargé en entier");
        assert_eq!(taille_attendue(&infos, None), Some(1_000_000));
    }
}
