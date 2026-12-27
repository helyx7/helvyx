//! Sync errors in plain words (#28). The engine stores the raw error text of a
//! failed sync; this module turns it, at read time, into a message a person can
//! act on. Existing rows benefit without a migration. The raw text is kept as
//! `detail` for the collapsed « Détail technique »: [`explain`] masks every URL
//! in it with [`crate::mask::mask_urls`] (host only: no credentials, path,
//! query or fragment), so callers may pass stored text as it is.

use crate::lang::tr;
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

/// The status number of « le flux ICS a répondu 404 Not Found » or English equivalent.
fn http_status(lower: &str) -> Option<u16> {
    let rest = lower
        .split("a répondu")
        .nth(1)
        .or_else(|| lower.split("responded").nth(1))?;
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
            tr("The calendar", "Le calendrier"),
            tr("of the calendar", "du calendrier"),
            tr("an ICS calendar", "un calendrier ICS"),
            tr("the ICS link", "le lien ICS"),
        ),
        "rss" => (
            tr("The RSS feed", "Le flux RSS"),
            tr("of the RSS feed", "du flux RSS"),
            tr("an RSS or Atom feed", "un flux RSS ou Atom"),
            tr("the feed address", "l’adresse du flux"),
        ),
        "caldav" => (
            tr("The CalDAV calendar", "L’agenda CalDAV"),
            tr("of the CalDAV calendar", "de l’agenda CalDAV"),
            tr("a CalDAV calendar", "un agenda CalDAV"),
            tr("the calendar address", "l’adresse de l’agenda"),
        ),
        "webdav" => (
            tr("The WebDAV folder", "Le dossier WebDAV"),
            tr("of the WebDAV folder", "du dossier WebDAV"),
            tr("a WebDAV folder", "un dossier WebDAV"),
            tr("the folder address", "l’adresse du dossier"),
        ),
        "github" => (
            tr("GitHub", "GitHub"),
            tr("of GitHub", "de GitHub"),
            tr("a list of GitHub issues", "une liste de tickets GitHub"),
            tr("the GitHub token", "le jeton GitHub"),
        ),
        "gitlab" => (
            tr("GitLab", "GitLab"),
            tr("of GitLab", "de GitLab"),
            tr("a list of GitLab issues", "une liste de tickets GitLab"),
            tr("the GitLab address", "l’adresse de GitLab"),
        ),
        "local" => (
            tr("The folder", "Le dossier"),
            tr("of the folder", "du dossier"),
            tr("a folder", "un dossier"),
            tr("the folder", "le dossier"),
        ),
        _ => (
            tr("The service", "Le service"),
            tr("of the service", "du service"),
            tr("content", "un contenu"),
            tr("the source address", "l’adresse de la source"),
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
        "unreadable webdav configuration",
        "configuration caldav illisible",
        "unreadable caldav configuration",
        "configuration de la source illisible",
        "is not implemented yet",
    ]) {
        return make(
            "config",
            tr(
                "This source's configuration cannot be read.",
                "La configuration de cette source est illisible.",
            ),
            tr(
                "Remove the source, then add it again.",
                "Retire la source, puis ajoute-la de nouveau.",
            ),
            raw,
        );
    }
    if has(&[
        "mot de passe de la source introuvable",
        "source password not found",
    ]) {
        return make(
            "no_password",
            tr(
                "This source's password is missing on the server.",
                "Le mot de passe de cette source manque sur le serveur.",
            ),
            tr(
                "Enter it again, or remove the source and add it back.",
                "Donne-le de nouveau, ou retire la source puis ajoute-la.",
            ),
            raw,
        );
    }
    if has(&[
        "adresse locale ou privée refusée",
        "local or private address refused",
        "allow_private_ics",
    ]) {
        let action = tr!(
            "Use the public address {of}, or allow private addresses with allow_private_ics = true in config.toml.",
            "Utilise l’adresse publique {of}, ou autorise les adresses privées avec allow_private_ics = true dans config.toml."
        );
        return make(
            "private_address",
            tr(
                "This address points to a private network: Helvyx blocks it for security.",
                "Cette adresse pointe vers un réseau privé : Helvyx la refuse par sécurité.",
            ),
            &action,
            raw,
        );
    }
    if has(&["adresse invalide", "invalid address"])
        || (has(&["adresse du "]) && has(&["invalide"]))
    {
        let msg = tr!(
            "The address {of} is not valid.",
            "L’adresse {of} n’est pas valide."
        );
        let action = tr!(
            "Copy {link} again from the service it comes from, and replace the source.",
            "Copie de nouveau {link} depuis le service d’origine, et remplace la source."
        );
        return make("bad_url", &msg, &action, raw);
    }
    if has(&["a répondu", "responded"]) {
        let status = http_status(&lower).unwrap_or(0);
        return match status {
            401 | 403 if matches!(kind, "caldav" | "webdav") => {
                let msg = tr!(
                    "{the} rejected the username or password (HTTP {status}).",
                    "{the} refuse l’identifiant ou le mot de passe (HTTP {status})."
                );
                make(
                    "http_auth",
                    &msg,
                    tr(
                        "Check them; with two-factor authentication, create an app password.",
                        "Vérifie-les ; avec la double authentification, crée un mot de passe d’application.",
                    ),
                    raw,
                )
            }
            401 | 403 if matches!(kind, "github" | "gitlab") => {
                let msg = tr!(
                    "{the} rejected the token (HTTP {status}).",
                    "{the} refuse le jeton (HTTP {status})."
                );
                make(
                    "http_auth",
                    &msg,
                    tr(
                        "It may have expired or lack a permission: create a new read-only token and replace it.",
                        "Il a sans doute expiré, ou il lui manque un droit : crée un nouveau jeton en lecture seule, et remplace-le.",
                    ),
                    raw,
                )
            }
            401 | 403 => {
                let msg = tr!(
                    "{the} refused access (HTTP {status}).",
                    "{the} refuse l’accès (HTTP {status})."
                );
                let action = tr!(
                    "The link may have expired or been revoked: copy {link} again from the service it comes from, and replace the source.",
                    "Le lien a sans doute expiré ou été révoqué : copie de nouveau {link} depuis le service d’origine, et remplace la source."
                );
                make("http_auth", &msg, &action, raw)
            }
            404 | 410 => {
                let msg = tr!(
                    "{the} was not found (HTTP {status}).",
                    "{the} est introuvable (HTTP {status})."
                );
                let action = tr!(
                    "Check {link}; if needed, copy it again from the service it comes from.",
                    "Vérifie {link} ; si besoin, copie de nouveau depuis le service d’origine."
                );
                make("http_not_found", &msg, &action, raw)
            }
            429 => {
                let msg = tr!(
                    "{the} asks to wait (too many requests).",
                    "{the} demande d’attendre (trop de requêtes)."
                );
                make(
                    "http_busy",
                    &msg,
                    tr(
                        "Nothing to do: Helvyx tries again at the next sync. If it comes back, sync less often.",
                        "Rien à faire : Helvyx réessaie à la prochaine synchro. Espace les synchros si ça revient.",
                    ),
                    raw,
                )
            }
            500..=599 => {
                let msg = tr!(
                    "The server {of} has a problem (HTTP {status}).",
                    "Le serveur {of} a un problème (HTTP {status})."
                );
                make(
                    "http_server",
                    &msg,
                    tr(
                        "The problem is not on your side: Helvyx tries again at the next sync.",
                        "Ce n’est pas chez toi : Helvyx réessaie à la prochaine synchro.",
                    ),
                    raw,
                )
            }
            _ => {
                let msg = tr!(
                    "{the} gave an unexpected answer (HTTP {status}).",
                    "Réponse inattendue {of} (HTTP {status})."
                );
                let action = tr!(
                    "Check {link}, then sync again.",
                    "Vérifie {link}, puis relance la synchro."
                );
                make("http_other", &msg, &action, raw)
            }
        };
    }
    if has(&["trop volumineux", "too large"]) {
        // « flux ICS trop volumineux (max 20 Mo) »
        let limit = raw
            .split_once("(max ")
            .and_then(|(_, rest)| rest.split_once(')'))
            .map(|(max, _)| tr!(" (over {max})", " (plus de {max})"))
            .unwrap_or_default();
        let msg = tr!(
            "{the} is too large to read{limit}.",
            "{the} est trop gros pour être lu{limit}."
        );
        return make(
            "too_big",
            &msg,
            match kind {
                "ics" | "caldav" => tr(
                    "Export a shorter period, or a single calendar.",
                    "Exporte une période plus courte, ou un seul agenda.",
                ),
                "webdav" => tr(
                    "Choose a smaller subfolder.",
                    "Choisis un sous-dossier plus petit.",
                ),
                _ => tr(
                    "Choose a smaller source.",
                    "Choisis une source plus petite.",
                ),
            },
            raw,
        );
    }
    if has(&["délai dépassé", "timed out"]) || word(&lower, "timeout") {
        let msg = tr!(
            "{the} does not answer fast enough.",
            "{the} ne répond pas assez vite."
        );
        return make(
            "timeout",
            &msg,
            tr(
                "Check the server's connection; Helvyx tries again at the next sync.",
                "Vérifie la connexion du serveur ; Helvyx réessaie à la prochaine synchro.",
            ),
            raw,
        );
    }
    if has(&[
        "redirection refusée",
        "redirect refused",
        "too many redirects",
        "trop de redirections",
        "vers un autre site refusée",
        "to another site refused",
    ]) {
        let msg = tr!(
            "{the} redirects to another site: Helvyx blocks it for security.",
            "{the} renvoie vers un autre site : Helvyx refuse par sécurité."
        );
        let action = tr!(
            "Use the final address {of}, with no redirect to another domain.",
            "Utilise l’adresse finale {of}, sans redirection vers un autre domaine."
        );
        return make("redirect", &msg, &action, raw);
    }
    if has(&[
        "connexion impossible",
        "connection failed",
        "injoignable",
        "unreachable",
        "erreur réseau",
        "network error",
        "failed to lookup",
        "name or service not known",
        "connection refused",
    ]) || word(&lower, "dns")
    {
        let msg = tr!(
            "Cannot reach the server {of}.",
            "Impossible de joindre le serveur {of}."
        );
        let action = tr!(
            "Check the server's internet connection (network, DNS, Tailscale) and {link}.",
            "Vérifie la connexion internet du serveur (réseau, DNS, Tailscale) et {link}."
        );
        return make("unreachable", &msg, &action, raw);
    }
    if has(&[
        "begin:vcalendar",
        "not a valid ics",
        "ics invalide",
        "invalid ics",
        "flux rss invalide",
        "invalid rss",
        "réponse du dossier webdav illisible",
        "réponse du serveur caldav illisible",
        "réponse du serveur github illisible",
        "réponse du serveur gitlab illisible",
        "unreadable webdav",
        "unreadable caldav",
        "unreadable github",
        "unreadable gitlab",
        "lecture du ",
        "cannot read ",
    ]) {
        let message = tr!(
            "What the address returns cannot be read as {a}.",
            "Ce que l’adresse renvoie n’est pas {a} lisible."
        );
        let action = match kind {
            "ics" => tr(
                "Check that the link ends with an .ics file, or copy it again from the service it comes from.",
                "Vérifie que le lien se termine bien par un fichier .ics, ou recopie-le depuis le service d’origine.",
            )
            .to_string(),
            _ => tr!(
                "Check {link}; if needed, copy it again from the service it comes from.",
                "Vérifie {link} ; si besoin, copie de nouveau depuis le service d’origine."
            ),
        };
        return make(
            if kind == "ics" {
                "bad_ics"
            } else {
                "bad_answer"
            },
            &message,
            &action,
            raw,
        );
    }
    if has(&[
        "pas dans les dossiers autorisés",
        "aucun dossier autorisé",
        "no allowed folders",
        "not inside the allowed",
        "local_roots",
        "outside the allowed",
    ]) {
        return make(
            "folder_outside",
            tr(
                "This folder is outside the allowed locations.",
                "Ce dossier est en dehors des emplacements autorisés.",
            ),
            tr(
                "Add its parent folder under [sources] local_roots in config.toml, then restart Helvyx.",
                "Ajoute son dossier parent dans [sources] local_roots de config.toml, puis redémarre Helvyx.",
            ),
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
            tr(
                "Helvyx does not have permission to read this folder.",
                "Helvyx n’a pas le droit de lire ce dossier.",
            ),
            tr(
                "Give the “helvyx” user read access to the folder.",
                "Donne à l’utilisateur « helvyx » un accès en lecture au dossier.",
            ),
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
            tr(
                "This source's folder no longer exists.",
                "Le dossier de cette source n’existe plus.",
            ),
            tr(
                "Put the folder back in place (is the disk mounted?), or remove the source.",
                "Remets le dossier à sa place (disque monté ?), ou retire la source.",
            ),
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
            tr(
                "The server disk is full.",
                "Le disque du serveur est plein.",
            ),
            tr(
                "Free up space on the server (see Hub status), then sync again.",
                "Libère de la place sur le serveur (voir État du hub), puis relance la synchro.",
            ),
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
            tr(
                "Another sync is already running.",
                "Une autre synchronisation est déjà en cours.",
            ),
            tr(
                "Wait for it to finish, then try again.",
                "Attends qu’elle se termine, puis relance.",
            ),
            raw,
        );
    }
    make(
        "unknown",
        tr(
            "Unexpected error during sync.",
            "Erreur inattendue pendant la synchro.",
        ),
        tr(
            "Run the sync again; if it goes on, read the technical detail.",
            "Relance la synchro ; si ça continue, regarde le détail technique.",
        ),
        raw,
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::lang::{Lang, with_lang};

    fn code(raw: &str) -> &'static str {
        explain("ics", raw).code
    }

    #[test]
    fn every_known_case_has_its_code() {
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
    fn a_message_has_a_next_step_and_unknown_keeps_its_detail() {
        // A French text stored before the change of language is still understood.
        let raw = "le flux ICS a répondu 404 Not Found";
        let f = explain("ics", raw);
        assert_eq!(f.message, "The calendar was not found (HTTP 404).");
        assert!(f.action.contains("the ICS link"));
        assert_eq!(f.detail, raw);
        let f = with_lang(Lang::Fr, || explain("ics", raw));
        assert_eq!(f.message, "Le calendrier est introuvable (HTTP 404).");
        assert!(f.action.contains("le lien ICS"));
        let u = explain("ics", "boum interne");
        assert_eq!(u.message, "Unexpected error during sync.");
        assert_eq!(u.detail, "boum interne");
    }

    /// The texts the fetchers really write, for each kind and in each language.
    #[test]
    fn only_a_calendar_link_is_called_a_calendar() {
        for lang in [Lang::En, Lang::Fr] {
            with_lang(lang, every_kind_is_named);
        }
        let raw = "flux RSS trop volumineux (max 4 Mo)";
        assert_eq!(
            with_lang(Lang::Fr, || explain("rss", raw)).message,
            "Le flux RSS est trop gros pour être lu (plus de 4 Mo)."
        );
        assert_eq!(
            explain("rss", "RSS feed too large (max 4 MB)").message,
            "The RSS feed is too large to read (over 4 MB)."
        );
    }

    fn every_kind_is_named() {
        for (kind, label, name) in [
            ("rss", tr("RSS feed", "flux RSS"), tr("RSS", "flux RSS")),
            (
                "caldav",
                tr("CalDAV server", "serveur CalDAV"),
                tr("CalDAV calendar", "agenda CalDAV"),
            ),
            (
                "webdav",
                tr("WebDAV folder", "dossier WebDAV"),
                tr("WebDAV folder", "dossier WebDAV"),
            ),
            ("local", tr("folder", "dossier"), tr("folder", "dossier")),
            ("graph", "service", "service"),
        ] {
            for (raw, code) in [
                (
                    tr!(
                        "invalid address of the {label}",
                        "adresse du {label} invalide"
                    ),
                    "bad_url",
                ),
                (
                    tr(
                        "local or private address refused",
                        "adresse locale ou privée refusée",
                    )
                    .into(),
                    "private_address",
                ),
                (
                    tr!(
                        "the {label} responded 401 Unauthorized",
                        "le {label} a répondu 401 Unauthorized"
                    ),
                    "http_auth",
                ),
                (
                    tr!(
                        "the {label} responded 404 Not Found",
                        "le {label} a répondu 404 Not Found"
                    ),
                    "http_not_found",
                ),
                (
                    tr!(
                        "the {label} responded 429 Too Many",
                        "le {label} a répondu 429 Too Many"
                    ),
                    "http_busy",
                ),
                (
                    tr!(
                        "the {label} responded 502 Bad Gateway",
                        "le {label} a répondu 502 Bad Gateway"
                    ),
                    "http_server",
                ),
                (
                    tr!(
                        "the {label} responded 418 Teapot",
                        "le {label} a répondu 418 Teapot"
                    ),
                    "http_other",
                ),
                (
                    tr!(
                        "{label} too large (max 4 MB)",
                        "{label} trop volumineux (max 4 Mo)"
                    ),
                    "too_big",
                ),
                (
                    tr!(
                        "{label} unreachable: request timed out",
                        "{label} injoignable : délai dépassé"
                    ),
                    "timeout",
                ),
                (
                    tr!("{label}: redirect refused", "{label} : redirection refusée"),
                    "redirect",
                ),
                (
                    tr!(
                        "{label} unreachable: too many redirects",
                        "{label} injoignable : trop de redirections"
                    ),
                    "redirect",
                ),
                (
                    tr!(
                        "{label}: redirect to another site refused",
                        "{label} : adresse vers un autre site refusée"
                    ),
                    "redirect",
                ),
                (
                    tr!(
                        "{label} unreachable: connection failed",
                        "{label} injoignable : connexion impossible"
                    ),
                    "unreachable",
                ),
                (
                    tr!(
                        "{label} unreachable: network error",
                        "{label} injoignable : erreur réseau"
                    ),
                    "unreachable",
                ),
                (
                    tr!("cannot read {label}: error", "lecture du {label} : error"),
                    "bad_answer",
                ),
            ] {
                let f = explain(kind, &raw);
                assert_eq!(f.code, code, "{kind}: {raw}");
                let text = format!("{} {}", f.message, f.action);
                assert!(
                    !text.contains("calendrier")
                        && !text.contains("ICS")
                        && (kind == "caldav" || !text.contains("calendar")),
                    "{kind}: {text}"
                );
                if code != "private_address" && code != "http_auth" {
                    assert!(text.contains(name), "{kind}: {text}");
                }
            }
        }
    }

    #[test]
    fn a_broken_source_or_answer_has_the_same_code_in_both_languages() {
        for (kind, raw, code) in [
            ("rss", "parsing rss source config", "config"),
            ("webdav", "configuration WebDAV illisible", "config"),
            ("caldav", "configuration CalDAV illisible", "config"),
            ("webdav", "unreadable WebDAV configuration", "config"),
            ("caldav", "unreadable CalDAV configuration", "config"),
            ("github", "unreadable source configuration", "config"),
            ("caldav", "unreadable CalDAV server response", "bad_answer"),
            ("webdav", "unreadable WebDAV folder response", "bad_answer"),
            ("github", "unreadable GitHub server response", "bad_answer"),
            (
                "ics",
                "invalid ICS feed: the response is not a calendar",
                "bad_ics",
            ),
            (
                "rss",
                "invalid RSS feed: content is malformed",
                "bad_answer",
            ),
            (
                "webdav",
                "source password not found: remove the source",
                "no_password",
            ),
            (
                "local",
                "this folder is not inside the allowed folders",
                "folder_outside",
            ),
            ("ics", "sync lock unavailable", "busy"),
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
            assert_eq!(f.message.contains("password"), password, "{kind}");
            assert_eq!(
                f.action
                    .contains(if kind == "ics" { "link" } else { "address" }),
                !password,
                "{kind}"
            );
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
