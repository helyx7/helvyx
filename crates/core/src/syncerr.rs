//! Sync errors in plain French (#28). The engine stores the raw error text of a
//! failed sync; this module turns it, at read time, into a message a person can
//! act on. Existing rows benefit without a migration. The raw text is kept as
//! `detail` for the collapsed « Détail technique »: [`explain`] masks every URL
//! in it with [`crate::mask::mask_urls`] (host only: no credentials, path,
//! query or fragment), so callers may pass stored text as it is.

use serde::Serialize;

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Friendly {
    /// Stable id of the case (tests, styling): `config`, `unreachable`, `http_auth`...
    pub code: &'static str,
    /// What happened, one short sentence.
    pub message: String,
    /// What to do next.
    pub action: String,
    /// The raw error text, masked. Secondary: shown collapsed.
    pub detail: String,
}

/// `needle` as a whole word: not glued to letters, digits, `-`, `_` or `.`
/// (so « dns » does not match a host hint like `dns.google/…`).
fn word(lower: &str, needle: &str) -> bool {
    let bytes = lower.as_bytes();
    lower.match_indices(needle).any(|(i, _)| {
        let glued = |b: u8| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.');
        let before = i > 0 && glued(bytes[i - 1]);
        let after = bytes.get(i + needle.len()).is_some_and(|&b| glued(b));
        !before && !after
    })
}

/// The status number of « le flux ICS a répondu 404 Not Found ».
fn http_status(lower: &str) -> Option<u16> {
    let rest = lower.split("a répondu").nth(1)?;
    rest.split_whitespace().next()?.parse().ok()
}

fn make(code: &'static str, message: &str, action: &str, raw: &str) -> Friendly {
    Friendly {
        code,
        message: message.to_string(),
        action: action.to_string(),
        detail: raw.to_string(),
    }
}

/// How to name a source of one kind in a sentence.
struct Words {
    the: &'static str,
    of: &'static str,
    a: &'static str,
    /// What the user copies from the service.
    link: &'static str,
}

fn words(kind: &str) -> Words {
    let (the, of, a, link) = match kind {
        "ics" => (
            "Le calendrier",
            "du calendrier",
            "un calendrier ICS",
            "le lien ICS",
        ),
        "rss" => (
            "Le flux RSS",
            "du flux RSS",
            "un flux RSS ou Atom",
            "l’adresse du flux",
        ),
        "caldav" => (
            "L’agenda CalDAV",
            "de l’agenda CalDAV",
            "un agenda CalDAV",
            "l’adresse de l’agenda",
        ),
        "webdav" => (
            "Le dossier WebDAV",
            "du dossier WebDAV",
            "un dossier WebDAV",
            "l’adresse du dossier",
        ),
        "github" => (
            "GitHub",
            "de GitHub",
            "une liste de tickets GitHub",
            "le jeton GitHub",
        ),
        "gitlab" => (
            "GitLab",
            "de GitLab",
            "une liste de tickets GitLab",
            "l’adresse de GitLab",
        ),
        "local" => ("Le dossier", "du dossier", "un dossier", "le dossier"),
        _ => (
            "Le service",
            "du service",
            "un contenu",
            "l’adresse de la source",
        ),
    };
    Words { the, of, a, link }
}

/// Explain a stored sync error of a source of this `kind` (`sources.kind`). Unknown text gets
/// a generic message and keeps its detail.
pub fn explain(kind: &str, raw: &str) -> Friendly {
    let masked = crate::mask::mask_urls(raw);
    let raw = masked.as_str();
    let lower = raw.to_lowercase();
    let has = |needles: &[&str]| needles.iter().any(|n| lower.contains(n));
    let Words { the, of, a, link } = words(kind);

    if has(&[
        " source config",
        "configuration webdav illisible",
        "configuration caldav illisible",
        "configuration de la source illisible",
        "is not implemented yet",
    ]) {
        return make(
            "config",
            "La configuration de cette source est illisible.",
            "Retire la source, puis ajoute-la de nouveau.",
            raw,
        );
    }
    if has(&["mot de passe de la source introuvable"]) {
        return make(
            "no_password",
            "Le mot de passe de cette source manque sur le serveur.",
            "Donne-le de nouveau, ou retire la source puis ajoute-la.",
            raw,
        );
    }
    if has(&["adresse locale ou privée refusée", "allow_private_ics"]) {
        return make(
            "private_address",
            "Cette adresse pointe vers un réseau privé : Helvyx la refuse par sécurité.",
            &format!(
                "Utilise l’adresse publique {of}, ou autorise les adresses privées avec allow_private_ics = true dans config.toml."
            ),
            raw,
        );
    }
    if has(&["adresse invalide"]) || (has(&["adresse du "]) && has(&["invalide"])) {
        return make(
            "bad_url",
            &format!("L’adresse {of} n’est pas valide."),
            &format!("Copie de nouveau {link} depuis le service d’origine, et remplace la source."),
            raw,
        );
    }
    if has(&["a répondu"]) {
        let status = http_status(&lower).unwrap_or(0);
        return match status {
            401 | 403 if matches!(kind, "caldav" | "webdav") => make(
                "http_auth",
                &format!("{the} refuse l’identifiant ou le mot de passe (HTTP {status})."),
                "Vérifie-les ; avec la double authentification, crée un mot de passe d’application.",
                raw,
            ),
            401 | 403 if matches!(kind, "github" | "gitlab") => make(
                "http_auth",
                &format!("{the} refuse le jeton (HTTP {status})."),
                "Il a sans doute expiré, ou il lui manque un droit : crée un nouveau jeton en lecture seule, et remplace-le.",
                raw,
            ),
            401 | 403 => make(
                "http_auth",
                &format!("{the} refuse l’accès (HTTP {status})."),
                &format!(
                    "Le lien a sans doute expiré ou été révoqué : copie de nouveau {link} depuis le service d’origine, et remplace la source."
                ),
                raw,
            ),
            404 | 410 => make(
                "http_not_found",
                &format!("{the} est introuvable (HTTP {status})."),
                &format!(
                    "Vérifie {link} ; si besoin, copie de nouveau depuis le service d’origine."
                ),
                raw,
            ),
            429 => make(
                "http_busy",
                &format!("{the} demande d’attendre (trop de requêtes)."),
                "Rien à faire : Helvyx réessaie à la prochaine synchro. Espace les synchros si ça revient.",
                raw,
            ),
            500..=599 => make(
                "http_server",
                &format!("Le serveur {of} a un problème (HTTP {status})."),
                "Ce n’est pas chez toi : Helvyx réessaie à la prochaine synchro.",
                raw,
            ),
            _ => make(
                "http_other",
                &format!("Réponse inattendue {of} (HTTP {status})."),
                &format!("Vérifie {link}, puis relance la synchro."),
                raw,
            ),
        };
    }
    if has(&["trop volumineux"]) {
        // « flux ICS trop volumineux (max 20 Mo) »
        let limit = raw
            .split_once("(max ")
            .and_then(|(_, rest)| rest.split_once(')'))
            .map(|(max, _)| format!(" (plus de {max})"))
            .unwrap_or_default();
        return make(
            "too_big",
            &format!("{the} est trop gros pour être lu{limit}."),
            match kind {
                "ics" | "caldav" => "Exporte une période plus courte, ou un seul agenda.",
                "webdav" => "Choisis un sous-dossier plus petit.",
                _ => "Choisis une source plus petite.",
            },
            raw,
        );
    }
    if has(&["délai dépassé", "timed out"]) || word(&lower, "timeout") {
        return make(
            "timeout",
            &format!("{the} ne répond pas assez vite."),
            "Vérifie la connexion du serveur ; Helvyx réessaie à la prochaine synchro.",
            raw,
        );
    }
    if has(&[
        "redirection refusée",
        "too many redirects",
        "vers un autre site refusée",
    ]) {
        return make(
            "redirect",
            &format!("{the} renvoie vers un autre site : Helvyx refuse par sécurité."),
            &format!("Utilise l’adresse finale {of}, sans redirection vers un autre domaine."),
            raw,
        );
    }
    if has(&[
        "connexion impossible",
        "injoignable",
        "erreur réseau",
        "failed to lookup",
        "name or service not known",
        "connection refused",
    ]) || word(&lower, "dns")
    {
        return make(
            "unreachable",
            &format!("Impossible de joindre le serveur {of}."),
            &format!(
                "Vérifie la connexion internet du serveur (réseau, DNS, Tailscale) et {link}."
            ),
            raw,
        );
    }
    if has(&[
        "begin:vcalendar",
        "not a valid ics",
        "ics invalide",
        "invalid ics",
        "flux rss invalide",
        "réponse du dossier webdav illisible",
        "réponse du serveur caldav illisible",
        "réponse du serveur github illisible",
        "réponse du serveur gitlab illisible",
        "lecture du ",
    ]) {
        let message = format!("Ce que l’adresse renvoie n’est pas {a} lisible.");
        return match kind {
            "ics" => make(
                "bad_ics",
                &message,
                "Vérifie que le lien se termine bien par un fichier .ics, ou recopie-le depuis le service d’origine.",
                raw,
            ),
            _ => make(
                "bad_answer",
                &message,
                &format!(
                    "Vérifie {link} ; si besoin, copie de nouveau depuis le service d’origine."
                ),
                raw,
            ),
        };
    }
    if has(&[
        "pas dans les dossiers autorisés",
        "aucun dossier autorisé",
        "local_roots",
        "outside the allowed",
    ]) {
        return make(
            "folder_outside",
            "Ce dossier est en dehors des emplacements autorisés.",
            "Ajoute son dossier parent dans [sources] local_roots de config.toml, puis redémarre Helvyx.",
            raw,
        );
    }
    if has(&[
        "permission denied",
        "accès refusé",
        "operation not permitted",
    ]) {
        return make(
            "folder_denied",
            "Helvyx n’a pas le droit de lire ce dossier.",
            "Donne à l’utilisateur « helvyx » un accès en lecture au dossier.",
            raw,
        );
    }
    if has(&[
        "local folder does not exist",
        "no such file or directory",
        "n’existe pas",
        "n'existe pas",
        "not a directory",
    ]) {
        return make(
            "folder_missing",
            "Le dossier de cette source n’existe plus.",
            "Remets le dossier à sa place (disque monté ?), ou retire la source.",
            raw,
        );
    }
    if has(&[
        "no space left",
        "disk is full",
        "database or disk is full",
        "espace disque",
    ]) {
        return make(
            "disk_full",
            "Le disque du serveur est plein.",
            "Libère de la place sur le serveur (voir État du hub), puis relance la synchro.",
            raw,
        );
    }
    if has(&[
        "verrou de synchronisation",
        "database is locked",
        "sync lock",
        "already running",
    ]) {
        return make(
            "busy",
            "Une autre synchronisation est déjà en cours.",
            "Attends qu’elle se termine, puis relance.",
            raw,
        );
    }
    make(
        "unknown",
        "Erreur inattendue pendant la synchro.",
        "Relance la synchro ; si ça continue, regarde le détail technique.",
        raw,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn code(raw: &str) -> &'static str {
        explain("ics", raw).code
    }

    #[test]
    fn every_known_case_maps_to_plain_french() {
        for (raw, want) in [
            ("parsing ics source config", "config"),
            ("parsing local source config", "config"),
            (
                "adresse locale ou privée refusée (autoriser avec [sources] allow_private_ics = true)",
                "private_address",
            ),
            ("adresse du flux ICS invalide", "bad_url"),
            ("adresse invalide : nom de domaine manquant", "bad_url"),
            ("le flux ICS a répondu 401 Unauthorized", "http_auth"),
            ("le flux ICS a répondu 403 Forbidden", "http_auth"),
            ("le flux ICS a répondu 404 Not Found", "http_not_found"),
            ("le flux ICS a répondu 429 Too Many Requests", "http_busy"),
            (
                "le flux ICS a répondu 503 Service Unavailable",
                "http_server",
            ),
            ("le flux ICS a répondu 418 I'm a teapot", "http_other"),
            ("flux ICS trop volumineux (max 20 Mo)", "too_big"),
            ("flux ICS injoignable : délai dépassé", "timeout"),
            ("flux ICS injoignable : connexion impossible", "unreachable"),
            ("flux ICS injoignable : erreur réseau", "unreachable"),
            ("flux ICS injoignable : redirection refusée", "redirect"),
            (
                "lecture du flux ICS : error decoding response body",
                "bad_ics",
            ),
            (
                "local folder does not exist: /srv/vault/cours",
                "folder_missing",
            ),
            ("Permission denied (os error 13)", "folder_denied"),
            (
                "ce dossier n'est pas dans les dossiers autorisés",
                "folder_outside",
            ),
            ("verrou de synchronisation indisponible", "busy"),
            (
                "error returned from database: (code: 13) database or disk is full",
                "disk_full",
            ),
            ("quelque chose d'imprévu", "unknown"),
            ("", "unknown"),
        ] {
            assert_eq!(code(raw), want, "{raw}");
        }
    }

    #[test]
    fn messages_are_french_with_a_next_step_and_unknown_keeps_its_detail() {
        let f = explain("ics", "le flux ICS a répondu 404 Not Found");
        assert_eq!(f.message, "Le calendrier est introuvable (HTTP 404).");
        assert!(f.action.contains("lien ICS"));
        assert_eq!(f.detail, "le flux ICS a répondu 404 Not Found");
        let u = explain("ics", "boum interne");
        assert_eq!(u.message, "Erreur inattendue pendant la synchro.");
        assert_eq!(u.detail, "boum interne");
    }

    /// The texts the fetchers really write, for each kind.
    #[test]
    fn only_a_calendar_link_is_called_a_calendar() {
        for (kind, label, name) in [
            ("rss", "flux RSS", "flux RSS"),
            ("caldav", "calendrier CalDAV", "agenda CalDAV"),
            ("webdav", "dossier WebDAV", "dossier WebDAV"),
            ("local", "dossier", "dossier"),
            ("graph", "service", "service"),
        ] {
            for (raw, code) in [
                (format!("adresse du {label} invalide"), "bad_url"),
                ("adresse locale ou privée refusée".into(), "private_address"),
                (
                    format!("le {label} a répondu 401 Unauthorized"),
                    "http_auth",
                ),
                (
                    format!("le {label} a répondu 404 Not Found"),
                    "http_not_found",
                ),
                (format!("le {label} a répondu 429 Too Many"), "http_busy"),
                (
                    format!("le {label} a répondu 502 Bad Gateway"),
                    "http_server",
                ),
                (format!("le {label} a répondu 418 Teapot"), "http_other"),
                (format!("{label} trop volumineux (max 4 Mo)"), "too_big"),
                (format!("{label} injoignable : délai dépassé"), "timeout"),
                (format!("{label} : redirection refusée"), "redirect"),
                (
                    format!("{label} : adresse vers un autre site refusée"),
                    "redirect",
                ),
                (
                    format!("{label} injoignable : connexion impossible"),
                    "unreachable",
                ),
                (format!("lecture du {label} : error"), "bad_answer"),
            ] {
                let f = explain(kind, &raw);
                assert_eq!(f.code, code, "{kind}: {raw}");
                let text = format!("{} {}", f.message, f.action);
                assert!(
                    !text.contains("calendrier") && !text.contains("ICS"),
                    "{kind}: {text}"
                );
                if code != "private_address" && code != "http_auth" {
                    assert!(text.contains(name), "{kind}: {text}");
                }
            }
        }
        let big = explain("rss", "flux RSS trop volumineux (max 4 Mo)");
        assert_eq!(
            big.message,
            "Le flux RSS est trop gros pour être lu (plus de 4 Mo)."
        );
        for (kind, raw, code) in [
            ("rss", "parsing rss source config", "config"),
            ("webdav", "configuration WebDAV illisible", "config"),
            ("caldav", "configuration CalDAV illisible", "config"),
            (
                "caldav",
                "réponse du serveur CalDAV illisible",
                "bad_answer",
            ),
            (
                "webdav",
                "réponse du dossier WebDAV illisible",
                "bad_answer",
            ),
            (
                "rss",
                "flux RSS invalide : ce lien ne renvoie ni du RSS ni de l'Atom",
                "bad_answer",
            ),
            (
                "webdav",
                "mot de passe de la source introuvable : supprime la source",
                "no_password",
            ),
        ] {
            assert_eq!(explain(kind, raw).code, code, "{raw}");
        }
    }

    #[test]
    fn a_refused_login_talks_about_the_password_only_where_there_is_one() {
        for (kind, password) in [
            ("ics", false),
            ("rss", false),
            ("caldav", true),
            ("webdav", true),
        ] {
            let f = explain(kind, "le service a répondu 401 Unauthorized");
            assert_eq!(f.message.contains("mot de passe"), password, "{kind}");
            assert_eq!(f.action.contains("lien"), !password, "{kind}");
        }
    }

    #[test]
    fn no_token_survives_in_the_detail() {
        let f = explain(
            "ics",
            "error sending request for url (https://u:pw@moodle.ex.ch/cal/TOK/export.php?authtoken=SECRET123&x=1#FR): timeout",
        );
        for leaked in ["SECRET123", "TOK", "pw", "FR)"] {
            assert!(!f.detail.contains(leaked), "{}", f.detail);
        }
        assert!(f.detail.contains("moodle.ex.ch/…"), "{}", f.detail);
        assert_eq!(f.code, "timeout");
        let g = explain(
            "ics",
            "flux https://a.ch/x.ics?token=ABC injoignable : connexion impossible",
        );
        assert!(!g.detail.contains("ABC"), "{}", g.detail);
        assert_eq!(explain("ics", "a ? b").detail, "a ? b");
    }

    #[test]
    fn keywords_inside_hosts_or_unrelated_texts_do_not_match() {
        // A host hint that merely contains « dns » or « timeout ».
        assert_eq!(
            code("flux https://dns.google/cal/T.ics illisible"),
            "unknown"
        );
        assert_eq!(code("flux https://my-dns.ch/x illisible"), "unknown");
        assert_eq!(
            code("flux https://timeout.example.ch/x illisible"),
            "unknown"
        );
        // « outside » in an OS error is not the allowed-roots case.
        assert_eq!(code("write failed: outside of the file range"), "unknown");
        assert_eq!(code("a redirected page was fine"), "unknown");
        // The real cases still match.
        assert_eq!(code("dns error: failed"), "unreachable");
        assert_eq!(code("lookup: DNS failure"), "unreachable");
        assert_eq!(code("path is outside the allowed roots"), "folder_outside");
        assert_eq!(code("request timeout"), "timeout");
    }
}
