//! Le passage d'une vidéo (cadrage `docs/CADRAGE-PASSAGE.md`) : ne télécharger et convertir qu'un morceau.
//!
//! Les marques sont en **secondes entières** (règle 4) : deux clics au même endroit donnent le même passage, et la clé
//! de doublon (vidéo + projet + passage) fonctionne. Un début à 0 vaut « pas de début ».
//!
//! Essai réel du 29/12 : une section récupérée en .mp4 a son temps 0 au début demandé (liste de montage), et la coupe
//! réencodée à la préparation tombe à l'image près (première image identique à celle de la vidéo à cet instant).

use serde::{Deserialize, Serialize};

/// Marge prise de chaque côté au téléchargement (règle 14) : la coupe exacte se fait à la préparation.
pub const MARGE: u32 = 2;
/// Borne haute d'une marque (100 h) : au-delà, la demande est refusée à la lecture.
pub const MARQUE_MAX: u32 = 360_000;

/// Un passage : au moins une des deux marques. « Vidéo entière » s'écrit `None` là où un passage est attendu.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Passage {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub debut: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fin: Option<u32>,
}

/// Les bornes d'un passage, une fois la durée de la vidéo connue (secondes, fin exclue de la vidéo entière).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Bornes {
    pub debut: f64,
    pub fin: f64,
}

impl Bornes {
    pub fn duree(&self) -> f64 {
        self.fin - self.debut
    }
}

impl Passage {
    /// Construit un passage à partir des marques reçues ; `Ok(None)` = vidéo entière.
    pub fn nouveau(debut: Option<u32>, fin: Option<u32>) -> Result<Option<Passage>, &'static str> {
        if debut.is_some_and(|d| d > MARQUE_MAX) || fin.is_some_and(|f| f > MARQUE_MAX) {
            return Err("marque trop grande");
        }
        let debut = debut.filter(|&d| d > 0);
        if let (Some(d), Some(f)) = (debut, fin)
            && f <= d
        {
            return Err("la fin doit venir après le début");
        }
        if fin == Some(0) {
            return Err("la fin doit venir après le début");
        }
        Ok((debut.is_some() || fin.is_some()).then_some(Passage { debut, fin }))
    }

    /// Les bornes réelles pour une vidéo de `duree` secondes (règles 4 et 5) : une fin au-delà de la vidéo vaut « jusqu'à
    /// la fin » ; un début au-delà de la vidéo, ou un passage de moins d'une seconde, est refusé.
    pub fn bornes(&self, duree: f64) -> Result<Bornes, String> {
        let debut = f64::from(self.debut.unwrap_or(0));
        let fin = self.fin.map_or(duree, |f| f64::from(f).min(duree));
        if debut >= duree {
            return Err(format!("Le début marqué ({}) est après la fin de la vidéo ({}).", horloge(debut), horloge(duree)));
        }
        if fin - debut < 1.0 {
            return Err("Le passage marqué dure moins d'une seconde.".into());
        }
        Ok(Bornes { debut, fin })
    }

    /// Règle 9 : un passage qui couvre plus de la moitié de la vidéo se télécharge en entier (le téléchargeur normal
    /// va plus vite que la récupération par morceau), puis se coupe à la préparation.
    pub fn par_morceau(&self, duree: f64) -> bool {
        self.bornes(duree).is_ok_and(|b| b.duree() <= duree / 2.0)
    }

    /// La section récupérée par morceau : le passage plus la marge de chaque côté, bornée à 0 et à la durée. Seule
    /// source de vérité pour l'argument de yt-dlp, la coupe, la taille et la progression (relecture du 29/12).
    pub fn section_bornes(&self, duree: f64) -> Option<Bornes> {
        let b = self.bornes(duree).ok()?;
        Some(Bornes { debut: (b.debut - f64::from(MARGE)).max(0.0), fin: (b.fin + f64::from(MARGE)).min(duree) })
    }

    /// L'argument de `--download-sections` : uniquement des nombres.
    pub fn section(&self, duree: f64) -> Option<String> {
        let s = self.section_bornes(duree)?;
        Some(format!("*{:.0}-{:.0}", s.debut, s.fin))
    }

    /// Tolérance de la vérification du fichier final : 0,5 s, mais 2 s quand le passage va jusqu'au bout de la vidéo
    /// (la durée annoncée par YouTube est arrondie, souvent au-dessus de la durée réelle — relecture du 29/12).
    pub fn tolerance(&self, duree: f64) -> f64 {
        match self.bornes(duree) {
            Ok(b) if b.fin < duree - 1.0 => 0.5,
            _ => 2.0,
        }
    }

    /// Le suffixe du nom de fichier (règle 8) : `[12m34-12m39]`, `[1h02m34-1h02m39]`, `[12m34-fin]`, `[debut-12m39]`.
    pub fn suffixe(&self) -> String {
        let m = |s: u32| {
            let (h, mi, se) = (s / 3600, s / 60 % 60, s % 60);
            if h > 0 { format!("{h}h{mi:02}m{se:02}") } else { format!("{mi}m{se:02}") }
        };
        let debut = self.debut.map_or("debut".into(), m);
        let fin = self.fin.map_or("fin".into(), m);
        format!("[{debut}-{fin}]")
    }

    /// Le passage tel que la liste l'affiche : « 12:34 → 12:39 », « 12:34 → fin », « début → 12:39 ».
    pub fn texte(&self) -> String {
        let debut = self.debut.map_or("début".into(), |d| horloge(f64::from(d)));
        let fin = self.fin.map_or("fin".into(), |f| horloge(f64::from(f)));
        format!("{debut} → {fin}")
    }
}

/// « 12:34 », « 1:02:34 ».
pub fn horloge(secondes: f64) -> String {
    let s = secondes.max(0.0) as u64;
    let (h, m, se) = (s / 3600, s / 60 % 60, s % 60);
    if h > 0 { format!("{h}:{m:02}:{se:02}") } else { format!("{m}:{se:02}") }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn p(d: Option<u32>, f: Option<u32>) -> Passage {
        Passage::nouveau(d, f).expect("valide").expect("un passage")
    }

    #[test]
    fn les_quatre_cas_de_marques() {
        assert_eq!(Passage::nouveau(None, None), Ok(None));
        assert_eq!(Passage::nouveau(Some(0), None), Ok(None), "début 0 = pas de début");
        assert_eq!(p(Some(754), None), Passage { debut: Some(754), fin: None });
        assert_eq!(p(None, Some(759)), Passage { debut: None, fin: Some(759) });
        assert_eq!(p(Some(754), Some(759)), Passage { debut: Some(754), fin: Some(759) });
        assert_eq!(p(Some(0), Some(759)), Passage { debut: None, fin: Some(759) });
    }

    #[test]
    fn marques_refusees() {
        assert!(Passage::nouveau(Some(10), Some(10)).is_err());
        assert!(Passage::nouveau(Some(10), Some(5)).is_err());
        assert!(Passage::nouveau(None, Some(0)).is_err());
        assert!(Passage::nouveau(Some(MARQUE_MAX + 1), None).is_err());
    }

    #[test]
    fn bornes_selon_la_duree() {
        assert_eq!(p(Some(754), Some(759)).bornes(5467.0), Ok(Bornes { debut: 754.0, fin: 759.0 }));
        assert_eq!(p(Some(754), None).bornes(5467.0), Ok(Bornes { debut: 754.0, fin: 5467.0 }));
        assert_eq!(p(None, Some(759)).bornes(5467.0), Ok(Bornes { debut: 0.0, fin: 759.0 }));
        assert_eq!(p(Some(10), Some(9000)).bornes(600.0), Ok(Bornes { debut: 10.0, fin: 600.0 }), "fin au-delà = jusqu'à la fin");
        assert!(p(Some(700), None).bornes(600.0).is_err(), "début après la fin de la vidéo");
        assert!(p(Some(599), Some(9000)).bornes(599.5).is_err(), "moins d'une seconde");
    }

    #[test]
    fn section_avec_marge_bornee() {
        assert_eq!(p(Some(754), Some(759)).section(5467.0).as_deref(), Some("*752-761"));
        assert_eq!(p(Some(1), Some(5)).section(5467.0).as_deref(), Some("*0-7"));
        assert_eq!(p(Some(590), None).section(600.0).as_deref(), Some("*588-600"));
        assert_eq!(p(Some(700), None).section(600.0), None);
    }

    #[test]
    fn long_passage_telecharge_en_entier() {
        assert!(p(Some(754), Some(759)).par_morceau(5467.0));
        assert!(!p(Some(60), None).par_morceau(600.0));
        assert!(!p(None, Some(500)).par_morceau(600.0));
        assert!(p(None, Some(300)).par_morceau(600.0));
    }

    #[test]
    fn suffixe_et_texte() {
        assert_eq!(p(Some(754), Some(759)).suffixe(), "[12m34-12m39]");
        assert_eq!(p(Some(3754), Some(3759)).suffixe(), "[1h02m34-1h02m39]");
        assert_eq!(p(Some(754), None).suffixe(), "[12m34-fin]");
        assert_eq!(p(None, Some(759)).suffixe(), "[debut-12m39]");
        assert_eq!(p(Some(754), Some(759)).texte(), "12:34 → 12:39");
        assert_eq!(p(Some(3754), None).texte(), "1:02:34 → fin");
        assert_eq!(p(None, Some(59)).texte(), "début → 0:59");
    }

    #[test]
    fn section_et_tolerance() {
        let court = p(Some(754), Some(759));
        assert_eq!(court.section_bornes(5467.0), Some(Bornes { debut: 752.0, fin: 761.0 }));
        assert_eq!(court.section_bornes(5467.0).map(|s| s.duree()), Some(9.0));
        assert_eq!(p(Some(590), None).section_bornes(600.0), Some(Bornes { debut: 588.0, fin: 600.0 }));
        assert_eq!(court.tolerance(5467.0), 0.5);
        assert_eq!(p(Some(180), None).tolerance(213.0), 2.0, "jusqu'à la fin : durée annoncée arrondie");
        assert_eq!(p(Some(10), Some(213)).tolerance(213.0), 2.0);
    }
}
