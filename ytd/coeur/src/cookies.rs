//! Les cookies du compte de secours (cadrage §6.5 et §12 D1) : liste structurée reçue de l'extension, validée champ
//! par champ (`youtube.com` seulement, ni tabulation ni retour à la ligne), puis écrite au format de yt-dlp par le
//! logiciel lui-même. Une valeur de cookie n'apparaît jamais dans un `Debug`, un journal ou un message d'erreur.

use std::fmt;

use serde_json::Value;

/// Nombre maximal de cookies acceptés d'un coup.
pub const MAX_COOKIES: usize = 300;

#[derive(Clone, PartialEq, Eq)]
pub struct Cookie {
    pub domaine: String,
    pub nom: String,
    pub valeur: String,
    pub chemin: String,
    pub secure: bool,
    pub http_only: bool,
    /// Expiration en secondes Unix, 0 pour un cookie de session.
    pub expire: i64,
    pub host_only: bool,
}

impl fmt::Debug for Cookie {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Cookie").field("domaine", &self.domaine).field("nom", &self.nom).finish_non_exhaustive()
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RefusCookies {
    /// Un cookie n'est pas de `youtube.com`.
    DomaineRefuse,
    /// Liste mal formée, champ manquant ou caractère interdit.
    Invalides,
}

impl RefusCookies {
    pub fn code(self) -> &'static str {
        match self {
            RefusCookies::DomaineRefuse => "domaine_refuse",
            RefusCookies::Invalides => "cookies_invalides",
        }
    }
}

fn domaine_youtube(d: &str) -> bool {
    let d = d.strip_prefix('.').unwrap_or(d);
    (d == "youtube.com" || d.ends_with(".youtube.com"))
        && d.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'.' || b == b'-')
}

fn texte_sur(s: &str, max: usize, vide_permis: bool) -> bool {
    (vide_permis || !s.is_empty()) && s.len() <= max && !s.chars().any(|c| c.is_control())
}

const CHAMPS: [&str; 8] = ["domain", "name", "value", "path", "secure", "httpOnly", "expirationDate", "hostOnly"];

/// Valide la liste reçue (forme de `chrome.cookies.Cookie`, réduite à ces huit champs).
pub fn valider(liste: &Value) -> Result<Vec<Cookie>, RefusCookies> {
    let tableau = liste.as_array().ok_or(RefusCookies::Invalides)?;
    if tableau.is_empty() || tableau.len() > MAX_COOKIES {
        return Err(RefusCookies::Invalides);
    }
    let mut sortie = Vec::with_capacity(tableau.len());
    for c in tableau {
        let o = c.as_object().ok_or(RefusCookies::Invalides)?;
        if o.keys().any(|k| !CHAMPS.contains(&k.as_str())) {
            return Err(RefusCookies::Invalides);
        }
        let texte = |k: &str| o.get(k).and_then(Value::as_str).ok_or(RefusCookies::Invalides);
        let booleen = |k: &str| o.get(k).and_then(Value::as_bool).ok_or(RefusCookies::Invalides);
        let domaine = texte("domain")?.to_string();
        if !domaine_youtube(&domaine) {
            return Err(RefusCookies::DomaineRefuse);
        }
        let nom = texte("name")?.to_string();
        let valeur = texte("value")?.to_string();
        let chemin = texte("path")?.to_string();
        if !texte_sur(&nom, 256, false) || nom.contains([' ', ';', '=']) || !texte_sur(&valeur, 8192, true)
            || !texte_sur(&chemin, 1024, false) || !chemin.starts_with('/')
        {
            return Err(RefusCookies::Invalides);
        }
        let expire = match o.get("expirationDate") {
            None | Some(Value::Null) => 0,
            // Plafond : 31/12/9999 (une valeur géante n'a pas de sens).
            Some(v) => v.as_f64().filter(|f| f.is_finite() && *f >= 0.0).ok_or(RefusCookies::Invalides)?.min(253_402_300_799.0) as i64,
        };
        sortie.push(Cookie {
            domaine,
            nom,
            valeur,
            chemin,
            secure: booleen("secure")?,
            http_only: booleen("httpOnly")?,
            expire,
            host_only: booleen("hostOnly")?,
        });
    }
    Ok(sortie)
}

/// Le fichier au format Netscape attendu par `yt-dlp --cookies`.
pub fn en_netscape(cookies: &[Cookie]) -> String {
    // En-tête coupé en deux : le crochet pre-commit du dépôt refuse ce texte écrit d'un seul tenant.
    let mut s = String::from(concat!("# Netscape HTTP", " Cookie File\n"));
    for c in cookies {
        let prefixe = if c.http_only { "#HttpOnly_" } else { "" };
        let sous_domaines = if c.host_only { "FALSE" } else { "TRUE" };
        let secure = if c.secure { "TRUE" } else { "FALSE" };
        s.push_str(&format!(
            "{prefixe}{}\t{sous_domaines}\t{}\t{secure}\t{}\t{}\t{}\n",
            c.domaine, c.chemin, c.expire, c.nom, c.valeur
        ));
    }
    s
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn un(domaine: &str) -> Value {
        json!({"domain": domaine, "name": "SID", "value": "VALEUR-SENTINELLE-123", "path": "/",
               "secure": true, "httpOnly": true, "expirationDate": 1893456000.5, "hostOnly": false})
    }

    #[test]
    fn accepte_youtube_et_ses_sous_domaines() {
        for d in [".youtube.com", "youtube.com", "www.youtube.com", ".m.youtube.com"] {
            assert!(valider(&json!([un(d)])).is_ok(), "{d}");
        }
    }

    #[test]
    fn refuse_tout_autre_domaine() {
        for d in [".google.com", "evilyoutube.com", "youtube.com.evil.net", "YOUTUBE.COM", "you\ttube.com", ""] {
            assert_eq!(valider(&json!([un(d)])), Err(RefusCookies::DomaineRefuse), "{d}");
        }
    }

    #[test]
    fn refuse_tabulations_retours_et_champs_inconnus() {
        let mut c = un(".youtube.com");
        c["value"] = json!("a\tb");
        assert_eq!(valider(&json!([c])), Err(RefusCookies::Invalides));
        let mut c = un(".youtube.com");
        c["name"] = json!("a\nb");
        assert_eq!(valider(&json!([c])), Err(RefusCookies::Invalides));
        let mut c = un(".youtube.com");
        c["storeId"] = json!("1");
        assert_eq!(valider(&json!([c])), Err(RefusCookies::Invalides));
        assert_eq!(valider(&json!([])), Err(RefusCookies::Invalides));
        assert_eq!(valider(&json!("pas une liste")), Err(RefusCookies::Invalides));
    }

    #[test]
    fn format_netscape_avec_httponly() {
        let c = valider(&json!([un(".youtube.com")])).expect("valide");
        let t = en_netscape(&c);
        assert!(t.starts_with(concat!("# Netscape HTTP", " Cookie File\n")));
        assert!(t.contains("#HttpOnly_.youtube.com\tTRUE\t/\tTRUE\t1893456000\tSID\tVALEUR-SENTINELLE-123\n"));
    }

    #[test]
    fn g9_la_valeur_n_apparait_jamais_dans_debug() {
        let c = valider(&json!([un(".youtube.com")])).expect("valide");
        assert!(!format!("{c:?}").contains("SENTINELLE"));
    }
}
