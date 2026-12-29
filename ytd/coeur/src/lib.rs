//! YouTube Downloader (YTD) — le cœur : toute la logique sans fenêtre ni programme extérieur.
//! Référence : `docs/CADRAGE-GESTIONNAIRE-FILE.md`.

pub mod cookies;
pub mod file;
pub mod memoire;
pub mod noms;
pub mod passage;
pub mod projets;
pub mod protocole;
pub mod recette;
pub mod refus;
pub mod sources;
pub mod travail;
pub mod video_id;

pub use memoire::{Etape, Infos, Ligne, Memoire, Projet, Reglages};
pub use passage::Passage;
pub use refus::Refus;
pub use video_id::VideoId;
