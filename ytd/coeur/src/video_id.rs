//! L'identifiant d'une vidéo YouTube : exactement 11 caractères `A-Z a-z 0-9 _ -`.
//! Un identifiant valide peut commencer par `-` : il n'est donc **jamais** passé seul à yt-dlp (il serait lu comme une
//! option), toujours dans une adresse complète (garantie G2).

use std::fmt;

use serde::{Deserialize, Deserializer, Serialize};

#[derive(Clone, PartialEq, Eq, Hash, Serialize)]
#[serde(transparent)]
pub struct VideoId(String);

impl VideoId {
    /// Valide un identifiant venu de l'extension ou de l'état enregistré.
    pub fn nouveau(texte: &str) -> Option<VideoId> {
        let ok = texte.len() == 11 && texte.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-');
        ok.then(|| VideoId(texte.to_string()))
    }

    pub fn texte(&self) -> &str {
        &self.0
    }

    /// L'adresse complète, la seule forme passée à yt-dlp.
    pub fn url(&self) -> String {
        format!("https://www.youtube.com/watch?v={}", self.0)
    }
}

impl fmt::Debug for VideoId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "VideoId({})", self.0)
    }
}

impl fmt::Display for VideoId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl<'de> Deserialize<'de> for VideoId {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        let s = String::deserialize(d)?;
        VideoId::nouveau(&s).ok_or_else(|| serde::de::Error::custom("identifiant de vidéo invalide"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn accepte_onze_caracteres_surs() {
        assert!(VideoId::nouveau("dQw4w9WgXcQ").is_some());
        assert!(VideoId::nouveau("a_b-c_d-e_f").is_some());
    }

    #[test]
    fn accepte_un_tiret_initial_mais_ne_le_donne_jamais_seul() {
        let id = VideoId::nouveau("-abcdefghij").expect("valide");
        assert_eq!(id.url(), "https://www.youtube.com/watch?v=-abcdefghij");
        assert!(!id.url().starts_with('-'));
    }

    #[test]
    fn refuse_tout_le_reste() {
        for mauvais in [
            "", "abcdefghij", "abcdefghijkl", "abc;efghijk", "abc&efghijk", "abc..fghijk", "abc\"efghijk",
            "abc efghijk", "abcdéfghijk", "abc/efghijk", "abc\\efghijk", "abc\nefghijk",
        ] {
            assert!(VideoId::nouveau(mauvais).is_none(), "{mauvais:?} aurait dû être refusé");
        }
    }

    #[test]
    fn la_lecture_depuis_json_valide_aussi() {
        assert!(serde_json::from_str::<VideoId>("\"dQw4w9WgXcQ\"").is_ok());
        assert!(serde_json::from_str::<VideoId>("\"abc;efghijk\"").is_err());
    }
}
