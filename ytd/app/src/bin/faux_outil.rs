//! Faux yt-dlp / ffmpeg / ffprobe pour les tests du moteur (revue n° 2, constat 6). **Jamais installé** : seul
//! `ytd.exe` part dans l'installeur. Le rôle vient du nom de l'exécutable (copié sous `yt-dlp.exe`, `ffmpeg.exe`,
//! `ffprobe.exe`), le scénario de la variable `YTD_FAUX` : `nominal`, `lent` (ffmpeg dure 60 s), `tronque` (durée
//! relue de 5 s au lieu de 19), `sans-son` (le fichier final n'a pas de son).

use std::io::Write;
use std::time::Duration;

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let role = std::env::current_exe()
        .ok()
        .and_then(|e| e.file_stem().map(|s| s.to_string_lossy().to_lowercase()))
        .unwrap_or_default();
    let scenario = std::env::var("YTD_FAUX").unwrap_or_else(|_| "nominal".into());
    let a = |x: &str| args.iter().any(|y| y == x);
    let apres = |x: &str| args.iter().position(|y| y == x).and_then(|i| args.get(i + 1)).cloned();
    let mut sortie = std::io::stdout();
    match role.as_str() {
        "yt-dlp" => {
            if a("--version") {
                let _ = writeln!(sortie, "2099.01.01");
            } else if a("--skip-download") {
                let _ = writeln!(
                    sortie,
                    r#"{{"title":"Titre d'essai","channel":"Chaîne d'essai","duration":19.0,"live_status":"not_live","availability":"public","filesize_approx":5000}}"#
                );
            } else if let Some(modele) = apres("-o") {
                let chemin = modele.replace("%(ext)s", "mkv");
                std::fs::write(&chemin, vec![7u8; 3000]).expect("source");
                let _ = writeln!(sortie, "[download] 100% of 3.00KiB");
                let _ = writeln!(sortie, "{chemin}");
            }
        }
        "ffmpeg" => {
            if a("-encoders") {
                let _ = writeln!(sortie, " V....D hevc_nvenc           NVIDIA NVENC hevc encoder");
            } else if a("-progress") {
                if scenario == "lent" {
                    for _ in 0..600 {
                        std::thread::sleep(Duration::from_millis(100));
                    }
                }
                let chemin = args.last().cloned().unwrap_or_default();
                std::fs::write(&chemin, vec![9u8; 3000]).expect("sortie");
                let _ = writeln!(sortie, "out_time_us=9500000");
            }
        }
        "ffprobe" => {
            if args.iter().any(|x| x.contains("codec_name")) {
                let _ = writeln!(
                    sortie,
                    r#"{{"streams":[{{"codec_type":"video","codec_name":"h264","pix_fmt":"yuv420p"}},{{"codec_type":"audio","codec_name":"aac"}}],"format":{{"duration":"19.0"}}}}"#
                );
            } else {
                let duree = if scenario == "tronque" { "5.0" } else { "19.0" };
                let flux = if scenario == "sans-son" {
                    r#"[{"codec_type":"video"}]"#
                } else {
                    r#"[{"codec_type":"video"},{"codec_type":"audio"}]"#
                };
                let _ = writeln!(sortie, r#"{{"streams":{flux},"format":{{"duration":"{duree}"}}}}"#);
            }
        }
        _ => std::process::exit(2),
    }
}
