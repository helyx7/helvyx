//! Readiness checklist: what works, what is missing, what to do next.
//!
//! Used by `helvyx doctor`, `helvyx connect` and `GET /api/readiness`.
//! Every check is cheap, read-only and safe to run on every page load.

use crate::config::Config;
use chrono::{DateTime, Utc};
use serde::Serialize;
use sqlx::PgPool;
use std::path::Path;
use std::process::{Command, Stdio};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Status {
    Ok,
    Warn,
    Missing,
}

#[derive(Debug, Clone, Serialize)]
pub struct Check {
    pub id: &'static str,
    pub label: &'static str,
    pub status: Status,
    /// Human-readable state, in French.
    pub detail: String,
    /// Concrete next step, when one is needed.
    pub action: Option<String>,
}

impl Check {
    fn new(
        id: &'static str,
        label: &'static str,
        status: Status,
        detail: impl Into<String>,
        action: Option<&str>,
    ) -> Self {
        Self {
            id,
            label,
            status,
            detail: detail.into(),
            action: action.map(str::to_string),
        }
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct Readiness {
    pub checks: Vec<Check>,
    pub missing: usize,
    pub warnings: usize,
    pub ok: usize,
    pub android_ready: bool,
}

pub async fn check(cfg: &Config, pool: &PgPool) -> Readiness {
    let mut checks = Vec::new();

    checks.push(Check::new(
        "config",
        "Configuration",
        Status::Ok,
        Config::config_path().display().to_string(),
        None,
    ));

    // Tokens belong in the secrets directory, not config.toml. Only judged
    // where that directory exists (the server); a desktop dev install keeps them in config.toml.
    if Config::secrets_dir().is_dir() {
        let legacy = cfg.secret_warnings();
        checks.push(Check::new(
            "secrets",
            "Jetons hors de config.toml",
            if legacy.is_empty() {
                Status::Ok
            } else {
                Status::Warn
            },
            if legacy.is_empty() {
                "oui".to_string()
            } else {
                format!("non : {}", legacy.join(" ; "))
            },
            if legacy.is_empty() {
                None
            } else {
                Some("voir docs/exploitation/SERVER.md, « Déplacer les jetons »")
            },
        ));
    }

    if Config::secrets_dir().is_dir() {
        checks.push(secret_files_check(&crate::config::broken_secret_files()));
    }

    checks.extend(secure_cookies_check(
        &cfg.server.base_url,
        cfg.server.secure_cookies,
    ));

    let free = free_gb(&cfg.paths.data_dir);
    let (disk_status, disk_detail) = match free {
        Some(gb) if gb >= 10 => (
            Status::Ok,
            format!("{gb} Go libres sur le disque des données"),
        ),
        Some(gb) if gb >= 2 => (
            Status::Warn,
            format!("{gb} Go libres — surveiller l'espace"),
        ),
        Some(gb) => (
            Status::Missing,
            format!("{gb} Go libres seulement — libérer de l'espace"),
        ),
        None => (Status::Warn, "espace disque inconnu".to_string()),
    };
    checks.push(Check::new(
        "disk",
        "Espace disque",
        disk_status,
        disk_detail,
        None,
    ));

    let items = count(pool, "SELECT count(*) FROM items").await;
    let docs = count(pool, "SELECT count(*) FROM documents").await;
    checks.push(Check::new(
        "database",
        "Base de données",
        Status::Ok,
        format!(
            "PostgreSQL {} ({items} éléments, {docs} documents)",
            crate::db::server_version(pool)
                .await
                .unwrap_or_else(|| "injoignable".into())
        ),
        None,
    ));

    let users = count(pool, "SELECT count(*) FROM users").await;
    if users == 0 {
        checks.push(Check::new(
            "account",
            "Compte",
            Status::Missing,
            "aucun compte : l'interface est inaccessible",
            Some("helvyx user add <nom>"),
        ));
    } else {
        checks.push(Check::new(
            "account",
            "Compte",
            Status::Ok,
            format!("{users} compte(s) local(aux)"),
            None,
        ));
    }

    let sources: Vec<(String, String, String)> =
        sqlx::query_as("SELECT kind, name, config FROM sources ORDER BY id")
            .fetch_all(pool)
            .await
            .unwrap_or_default();
    let kinds: Vec<&str> = sources.iter().map(|s| s.0.as_str()).collect();
    if sources.is_empty() {
        checks.push(Check::new(
            "sources",
            "Sources",
            Status::Missing,
            "aucune source configurée : le hub restera vide",
            Some("Réglages → Sources → « Ajouter une source », ou helvyx source add-ics …"),
        ));
    } else {
        checks.push(Check::new(
            "sources",
            "Sources",
            Status::Ok,
            format!("{} source(s) : {}", sources.len(), summarize(&kinds)),
            None,
        ));
    }

    // A feed with unreadable events, or a folder with a file too large, still syncs (status ok): a warning, not an error.
    let unreadable: Vec<(String, String)> = sqlx::query_as(
        "SELECT name, unreadable_note FROM sources WHERE enabled = true AND unreadable_note IS NOT NULL ORDER BY id",
    )
    .fetch_all(pool)
    .await
    .unwrap_or_default();
    if !unreadable.is_empty() {
        checks.push(Check::new(
            "sources_unreadable",
            "Éléments non importés",
            Status::Warn,
            unreadable
                .iter()
                .map(|(name, error)| format!("{name} : {error}"))
                .collect::<Vec<_>>()
                .join(" ; "),
            Some("Réglages → Sources : vérifie la source concernée"),
        ));
    }

    let last: Option<(crate::stamp::Stamp, String)> = sqlx::query_as(
        "SELECT finished_at, status FROM sync_runs
         WHERE finished_at IS NOT NULL ORDER BY id DESC LIMIT 1",
    )
    .fetch_optional(pool)
    .await
    .unwrap_or(None);
    match last {
        None => checks.push(Check::new(
            "sync",
            "Dernière synchro",
            Status::Warn,
            "aucune synchro terminée",
            Some("helvyx sync"),
        )),
        Some((finished, status)) => {
            let age = age_days(&finished);
            // Stale after twice the cadence, with a 1 h floor (the cadence is minutes).
            let due_minutes = (crate::schedule::load_settings(pool, &cfg.sync)
                .await
                .map(|s| s.interval_minutes)
                .unwrap_or(cfg.sync.interval_minutes)
                * 2)
            .max(60);
            let ok = age.is_some_and(|d| d <= due_minutes as f64 / 1440.0) && status == "ok";
            checks.push(Check::new(
                "sync",
                "Dernière synchro",
                if ok { Status::Ok } else { Status::Warn },
                format!(
                    "{} ({})",
                    age.map(human_age).unwrap_or_else(|| finished.to_string()),
                    status
                ),
                if ok { None } else { Some("helvyx sync") },
            ));
        }
    }

    // HTTPS, Tailscale, WireGuard and remote access all derive from the same
    // facts, so they cannot contradict each other. `base_url` is the source of
    // truth: Tailscale may run on the host of a container (`tailscale serve` -> container),
    // so the local binaries are only hints.
    let wg = on_path("wg");
    let ts_installed = on_path("tailscale");
    let ts_up = ts_installed && cmd_ok("tailscale", &["status"]);
    let remote = remote_checks(&cfg.server.base_url, wg, ts_installed, ts_up);
    let https = remote.https_ok;
    checks.push(remote.https);

    let ntfy = cfg.notifications.ntfy_enabled && !cfg.notifications.ntfy_topic.is_empty();
    let token = if cfg.notifications.ntfy_token.trim().is_empty() {
        "sans jeton"
    } else {
        "jeton configuré"
    };
    checks.push(Check::new(
        "ntfy",
        "Notifications ntfy",
        if ntfy { Status::Ok } else { Status::Missing },
        if ntfy {
            format!(
                "{} — sujet configuré, {token} (tester : helvyx notify test)",
                cfg.notifications.ntfy_url.trim_end_matches('/')
            )
        } else {
            "aucun sujet : pas de notification sur Android".to_string()
        },
        if ntfy {
            None
        } else {
            Some("choisir un sujet long et aléatoire dans config.toml, puis installer l'app ntfy")
        },
    ));

    // Action buttons carry single-use tokens through the ntfy server. On a
    // public server without an access token, anyone who knows the topic can
    // read them. Runtime settings (saved from the UI) override config.toml.
    let effective = crate::notifications::load_settings(pool, &cfg.notifications)
        .await
        .unwrap_or_else(|_| crate::config::NotificationSettings::from_config(&cfg.notifications));
    if ntfy_actions_exposed(
        effective.ntfy_enabled && ntfy,
        effective.ntfy_actions,
        &cfg.notifications.ntfy_token,
        &cfg.notifications.ntfy_url,
    ) {
        checks.push(Check::new(
            "ntfy_actions",
            "Boutons ntfy",
            Status::Warn,
            "boutons « Terminer / Reporter » actifs sur ntfy.sh public sans jeton : leurs jetons passent par ce serveur public",
            Some(
                "garder le sujet ntfy secret (long et aléatoire) et ne jamais exposer /api/notifications/action \
                 hors du tailnet Tailscale ; sinon ntfy_token ou ntfy_actions = false",
            ),
        ));
    }

    let pending = count(
        pool,
        "SELECT count(*) FROM notifications WHERE status = 'pending'",
    )
    .await;
    let failed = count(
        pool,
        "SELECT count(*) FROM notifications WHERE status = 'failed'
         AND created_at > now() - interval '7 days'",
    )
    .await;
    let settings = crate::notifications::load_settings(pool, &cfg.notifications)
        .await
        .unwrap_or_else(|_| crate::config::NotificationSettings::from_config(&cfg.notifications));
    let leads = settings
        .lead_days
        .iter()
        .map(|d| d.to_string())
        .collect::<Vec<_>>()
        .join("/");
    let digest = if settings.digest_enabled {
        format!("résumé à {}", settings.digest_time)
    } else {
        "pas de résumé quotidien".to_string()
    };
    checks.push(Check::new(
        "scheduler",
        "Rappels planifiés",
        if failed == 0 {
            Status::Ok
        } else {
            Status::Warn
        },
        {
            let base = format!("rappels {leads} jours, {digest}");
            match (pending, failed) {
                (0, 0) => format!("{base}, rien en attente"),
                (p, 0) => format!("{base} — {p} en attente"),
                (p, f) => format!("{base} — {p} en attente, {f} échec(s) cette semaine"),
            }
        },
        if failed == 0 {
            None
        } else {
            Some("voir : helvyx notify history")
        },
    ));

    checks.push(remote.wireguard);
    checks.push(remote.tailscale);
    checks.push(remote.remote);

    checks.push(Check::new(
        "vps",
        "VPS",
        Status::Ok,
        "aucun VPS nécessaire : IPv4 publique ISP, redirection UDP 51820 côté routeur. Un relais (~6 CHF/mois) seulement si le routeur refuse la redirection.",
        None,
    ));

    let has_moodle = sources
        .iter()
        .any(|s| s.0 == "ics" && s.2.to_lowercase().contains("moodle"));
    checks.push(Check::new(
        "moodle",
        "Moodle école",
        if has_moodle { Status::Ok } else { Status::Warn },
        if has_moodle {
            "flux ICS Moodle configuré".to_string()
        } else {
            "aucun flux Moodle : cours et échéances absents".to_string()
        },
        if has_moodle {
            None
        } else {
            Some("moodle.example.ch > Calendrier > Exporter > Obtenir l'URL, puis helvyx source add-ics")
        },
    ));

    let has_graph = sources.iter().any(|s| s.0 == "graph");
    let has_outlook_ics = sources
        .iter()
        .any(|s| s.0 == "ics" && s.2.to_lowercase().contains("outlook"));
    checks.push(Check::new(
        "microsoft",
        "Microsoft 365 / Teams",
        if has_graph || has_outlook_ics {
            Status::Ok
        } else {
            Status::Warn
        },
        if has_graph {
            "source Graph configurée (mails, calendrier, fichiers, Teams)".to_string()
        } else if has_outlook_ics {
            "calendriers Outlook via ICS ; mails, Teams et SharePoint restent hors périmètre"
                .to_string()
        } else {
            "pas encore branché : Outlook/Teams via Graph, plan B ICS".to_string()
        },
        if has_graph || has_outlook_ics {
            None
        } else {
            Some("docs/guides/OUTLOOK.md : ICS immédiat, ou Graph avec consentement Entra")
        },
    ));

    let has_local = sources.iter().any(|s| s.0 == "local");
    checks.push(Check::new(
        "obsidian",
        "Obsidian",
        if has_local { Status::Ok } else { Status::Warn },
        if has_local {
            "dossier local configuré (vault ou notes)".to_string()
        } else {
            "aucun vault branché".to_string()
        },
        if has_local {
            None
        } else {
            Some("helvyx source add-local \"Obsidian\" ~/chemin/du/vault")
        },
    ));

    let backup_age = newest_backup_age_days(&cfg.paths.data_dir.join("backups"));
    checks.push(Check::new(
        "backup",
        "Sauvegarde",
        match backup_age {
            Some(d) if d <= 7.0 => Status::Ok,
            Some(_) => Status::Warn,
            None => Status::Missing,
        },
        match backup_age {
            Some(d) => format!("dernière sauvegarde locale il y a {}", human_age(d)),
            None => "aucune sauvegarde locale".to_string(),
        },
        if backup_age.is_some_and(|d| d <= 7.0) {
            Some("copier la sauvegarde hors site (Borg/WebDAV/disque externe)")
        } else {
            Some("scripts/backup.sh, puis copie hors site")
        },
    ));

    let pg_dump = on_path("pg_dump");
    checks.push(Check::new(
        "pg_dump",
        "Outil de sauvegarde",
        if pg_dump { Status::Ok } else { Status::Warn },
        if pg_dump {
            "pg_dump installé"
        } else {
            "pg_dump absent : scripts/backup.sh ne peut pas copier la base"
        }
        .to_string(),
        (!pg_dump).then_some(
            "installer le client PostgreSQL (postgresql-client, même version que le serveur)",
        ),
    ));

    checks.push(offsite_backup_check(
        &backup_state_dir(),
        &restic_env_path(),
    ));

    checks.extend(restore_check(
        &backup_state_dir(),
        Path::new("/etc/systemd/system/helvyx-restore-check.timer"),
    ));

    let service = cmd_ok("systemctl", &["--user", "is-active", "--quiet", "helvyx"])
        || cmd_ok("systemctl", &["is-active", "--quiet", "helvyx"]);
    checks.push(Check::new(
        "service",
        "Service",
        if service { Status::Ok } else { Status::Warn },
        if service {
            "helvyx tourne comme service systemd".to_string()
        } else {
            "pas de service actif : le hub s'arrête à la fermeture du terminal".to_string()
        },
        if service {
            None
        } else {
            Some("scripts/install.sh (ou install.sh system sur le Pi)")
        },
    ));

    checks.push(Check::new(
        "android",
        "Téléphone Android",
        if https && ntfy {
            Status::Ok
        } else if https || ntfy {
            Status::Warn
        } else {
            Status::Missing
        },
        if https && ntfy {
            format!(
                "prêt : ouvrir {} dans Chrome puis « Installer l'application »",
                cfg.server.base_url
            )
        } else if !https && ntfy {
            "HTTPS manquant : la PWA ne peut pas s'installer (ntfy est prêt)".to_string()
        } else if https {
            "HTTPS prêt, mais pas de notifications (ntfy)".to_string()
        } else {
            "il manque HTTPS et un sujet ntfy".to_string()
        },
        if https && ntfy {
            None
        } else {
            Some("docs/guides/ANDROID.md — 5 minutes, une seule fois")
        },
    ));

    // Missing first, then warnings, then everything that works.
    let rank = |s: Status| match s {
        Status::Missing => 0,
        Status::Warn => 1,
        Status::Ok => 2,
    };
    checks.sort_by_key(|c| rank(c.status));

    let missing = checks
        .iter()
        .filter(|c| c.status == Status::Missing)
        .count();
    let warnings = checks.iter().filter(|c| c.status == Status::Warn).count();
    let ok = checks.iter().filter(|c| c.status == Status::Ok).count();

    Readiness {
        checks,
        missing,
        warnings,
        ok,
        android_ready: https && ntfy,
    }
}

/// Secret files that exist but cannot be used. Names only, never a value.
fn secret_files_check(broken: &[&str]) -> Check {
    if broken.is_empty() {
        Check::new(
            "secret_files",
            "Fichiers de secrets",
            Status::Ok,
            "lisibles",
            None,
        )
    } else {
        Check::new(
            "secret_files",
            "Fichiers de secrets",
            Status::Warn,
            format!("fichier de secrets illisible : {}", broken.join(", ")),
            Some(
                "corrige le contenu ou les droits (root:helvyx 640), voir docs/exploitation/SERVER.md",
            ),
        )
    }
}

/// True when ntfy action buttons are on, no ntfy token is set and the ntfy
/// server is the public `ntfy.sh`.
fn ntfy_actions_exposed(ntfy_on: bool, actions: bool, token: &str, url: &str) -> bool {
    let host = url
        .trim()
        .trim_start_matches("https://")
        .trim_start_matches("http://")
        .split(['/', ':'])
        .next()
        .unwrap_or("")
        .to_ascii_lowercase();
    let public = host == "ntfy.sh" || host.ends_with(".ntfy.sh");
    ntfy_on && actions && token.trim().is_empty() && public
}

fn summarize(kinds: &[&str]) -> String {
    let mut counts: Vec<(String, usize)> = Vec::new();
    for kind in kinds {
        match counts.iter_mut().find(|(k, _)| k == kind) {
            Some((_, n)) => *n += 1,
            None => counts.push((kind.to_string(), 1)),
        }
    }
    counts
        .into_iter()
        .map(|(k, n)| format!("{k}×{n}"))
        .collect::<Vec<_>>()
        .join(", ")
}

async fn count(pool: &PgPool, sql: &str) -> i64 {
    sqlx::query_as::<_, (i64,)>(sql)
        .fetch_one(pool)
        .await
        .map(|r| r.0)
        .unwrap_or(0)
}

fn age_days(rfc3339: &str) -> Option<f64> {
    let then = DateTime::parse_from_rfc3339(rfc3339)
        .ok()?
        .with_timezone(&Utc);
    Some((Utc::now() - then).num_minutes() as f64 / 1440.0)
}

fn human_age(days: f64) -> String {
    if days < 1.0 / 24.0 {
        "quelques minutes".into()
    } else if days < 1.0 {
        format!("{:.0} h", days * 24.0)
    } else {
        format!("{days:.0} j")
    }
}

/// The four access checks, computed together from `base_url` and the local
/// hints (is `wg` / `tailscale` installed and connected here).
struct RemoteChecks {
    https_ok: bool,
    https: Check,
    wireguard: Check,
    tailscale: Check,
    remote: Check,
}

/// Host part of a URL, lowercased, without scheme, port, path or userinfo.
fn url_host(url: &str) -> String {
    let rest = url
        .trim()
        .split_once("://")
        .map(|(_, r)| r)
        .unwrap_or(url.trim());
    let authority = rest.split(['/', '?', '#']).next().unwrap_or("");
    let authority = authority
        .rsplit_once('@')
        .map(|(_, h)| h)
        .unwrap_or(authority);
    let host = if let Some(v6) = authority.strip_prefix('[') {
        v6.split(']').next().unwrap_or("")
    } else {
        authority.split(':').next().unwrap_or("")
    };
    host.to_ascii_lowercase()
}

/// True for hosts only reachable on this machine or the local network:
/// loopback, private and link-local IPs, and local-only DNS suffixes.
fn is_local_host(host: &str) -> bool {
    use std::net::IpAddr;
    if let Ok(ip) = host.parse::<IpAddr>() {
        return match ip {
            IpAddr::V4(v4) => {
                v4.is_loopback() || v4.is_private() || v4.is_link_local() || v4.is_unspecified()
            }
            IpAddr::V6(v6) => {
                let first = v6.segments()[0];
                v6.is_loopback()
                    || v6.is_unspecified()
                    || (first & 0xfe00) == 0xfc00 // fc00::/7 unique local
                    || (first & 0xffc0) == 0xfe80 // fe80::/10 link-local
            }
        };
    }
    host == "localhost"
        || [".localhost", ".lan", ".local", ".internal", ".home.arpa"]
            .iter()
            .any(|suffix| host.ends_with(suffix))
}

/// Over HTTPS the session cookie should be marked `Secure`. `None` when there is nothing to say.
fn secure_cookies_check(base_url: &str, secure_cookies: bool) -> Option<Check> {
    let https = base_url.trim().to_ascii_lowercase().starts_with("https://");
    (https && !secure_cookies).then(|| {
        Check::new(
            "secure_cookies",
            "Cookie de connexion",
            Status::Warn,
            "l'adresse est en HTTPS, mais le cookie peut aussi partir en HTTP simple",
            Some("mettre secure_cookies = true sous [server] dans config.toml, puis redémarrer"),
        )
    })
}

fn remote_checks(base_url: &str, wg: bool, ts_installed: bool, ts_up: bool) -> RemoteChecks {
    let url = base_url.trim();
    let host = url_host(url);
    let is_https = url.to_ascii_lowercase().starts_with("https://") && !host.is_empty();
    let local_only = is_local_host(&host);
    let https_ok = is_https && !local_only;
    let ts_net = https_ok && host.ends_with(".ts.net");

    let https = if https_ok {
        Check::new(
            "https",
            "HTTPS / PWA",
            Status::Ok,
            if ts_net {
                format!("{url} — via Tailscale, installable sur Android et iOS")
            } else {
                format!("{url} — installable sur Android et iOS")
            },
            None,
        )
    } else if is_https {
        Check::new(
            "https",
            "HTTPS / PWA",
            Status::Warn,
            format!("{url} — adresse locale seulement : pas joignable hors du réseau local"),
            Some("mettre server.base_url sur l'adresse https publique ou *.ts.net"),
        )
    } else {
        Check::new(
            "https",
            "HTTPS / PWA",
            Status::Missing,
            "adresse en http:// : la PWA ne peut pas s'installer",
            Some(if ts_up {
                "tailscale serve --bg <port Helvyx>, puis server.base_url = \"https://<machine>.ts.net\""
            } else {
                "tailscale serve (gratuit) ou Caddy + domaine, puis server.base_url en https — docs/exploitation/REMOTE-ACCESS.md"
            }),
        )
    };

    let tailscale = if ts_net {
        Check::new(
            "tailscale",
            "Tailscale",
            Status::Ok,
            if ts_up {
                "connecté : HTTPS mobile via tailscale serve".to_string()
            } else {
                // Normal when tailscale runs on the host, not in the container.
                format!(
                    "HTTPS mobile via tailscale serve ({host}) ; tailscale absent ici, normal s'il tourne sur l'hôte"
                )
            },
            None,
        )
    } else if https_ok {
        Check::new(
            "tailscale",
            "Tailscale",
            Status::Ok,
            format!("optionnel : HTTPS déjà fourni par {host}"),
            None,
        )
    } else if ts_up {
        Check::new(
            "tailscale",
            "Tailscale",
            Status::Warn,
            "connecté, mais server.base_url n'est pas en https : pas encore de HTTPS mobile",
            Some(
                "tailscale serve --bg <port Helvyx>, puis server.base_url = \"https://<machine>.ts.net\"",
            ),
        )
    } else {
        Check::new(
            "tailscale",
            "Tailscale",
            Status::Warn,
            if ts_installed {
                "installé mais non connecté ici, et server.base_url n'est pas en https"
            } else {
                "non installé ici et server.base_url n'est pas en https : pas de solution HTTPS immédiate"
            },
            Some(
                "tailscale up && tailscale serve --bg <port Helvyx> (ici ou sur la machine hôte), \
                 puis server.base_url = \"https://<machine>.ts.net\"",
            ),
        )
    };

    let mut paths = Vec::new();
    if ts_net {
        paths.push(format!("Tailscale ({host})"));
    } else if https_ok {
        paths.push(format!("HTTPS ({host})"));
    }
    if ts_up && !ts_net {
        paths.push("Tailscale (connecté ici)".to_string());
    }
    if wg {
        paths.push("WireGuard".to_string());
    }
    let remote_ok = !paths.is_empty();
    let remote = if remote_ok {
        Check::new(
            "remote",
            "Accès distant",
            Status::Ok,
            format!("via {}", paths.join(", ")),
            None,
        )
    } else {
        Check::new(
            "remote",
            "Accès distant",
            Status::Missing,
            "aucun chemin : le hub n'est joignable que sur ce réseau",
            Some(
                "WireGuard + redirection UDP 51820 si IPv4 publique ; sinon Tailscale ; VPS relais (~6 CHF/mois) en dernier recours",
            ),
        )
    };

    // WireGuard is one remote path among others: optional when another exists.
    let other_path = https_ok || ts_up;
    let wireguard = if wg {
        Check::new(
            "wireguard",
            "WireGuard",
            Status::Ok,
            "wireguard-tools installé",
            None,
        )
    } else if other_path {
        Check::new(
            "wireguard",
            "WireGuard",
            Status::Ok,
            "optionnel : non installé, l'accès distant passe déjà par un autre chemin",
            None,
        )
    } else {
        Check::new(
            "wireguard",
            "WireGuard",
            Status::Warn,
            "non installé : accès distant auto-hébergé indisponible",
            Some("sudo apt install wireguard-tools, puis deploy/wg0.conf.example"),
        )
    };

    RemoteChecks {
        https_ok,
        https,
        wireguard,
        tailscale,
        remote,
    }
}

fn on_path(bin: &str) -> bool {
    std::env::var_os("PATH")
        .map(|paths| std::env::split_paths(&paths).any(|p| p.join(bin).is_file()))
        .unwrap_or(false)
}

fn cmd_ok(program: &str, args: &[&str]) -> bool {
    Command::new(program)
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .map(|s| s.success())
        .unwrap_or(false)
}

pub(crate) fn free_gb(path: &Path) -> Option<u64> {
    let out = Command::new("df")
        .arg("-Pk")
        .arg(path)
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .output()
        .ok()?;
    let text = String::from_utf8_lossy(&out.stdout);
    let line = text.lines().nth(1)?;
    let kb: u64 = line.split_whitespace().nth(3)?.parse().ok()?;
    Some(kb / 1024 / 1024)
}

/// Where scripts/backup-status.sh writes its results (root-owned, outside the data dir).
fn backup_state_dir() -> std::path::PathBuf {
    std::env::var_os("HELVYX_BACKUP_STATE")
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|| std::path::PathBuf::from("/var/lib/helvyx-backup"))
}

/// Where the restic credentials file is expected (root-owned, see scripts/restic-env.sh).
fn restic_env_path() -> std::path::PathBuf {
    std::env::var_os("HELVYX_RESTIC_ENV")
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|| std::path::PathBuf::from("/etc/helvyx/restic.env"))
}

/// Off-site copy health, from `offsite.json` written by helvyx-offsite.service.
fn offsite_backup_check(state_dir: &Path, env_file: &Path) -> Check {
    let status = std::fs::read_to_string(state_dir.join("offsite.json"))
        .ok()
        .and_then(|raw| serde_json::from_str::<serde_json::Value>(&raw).ok());
    offsite_check_from(status.as_ref(), env_file.exists())
}

/// A copy older than this many days is a warning: the timer runs every day.
const OFFSITE_MAX_AGE_DAYS: f64 = 8.0;
const OFFSITE_SETUP: &str =
    "sudo nano /etc/helvyx/restic.env (voir docs/exploitation/SERVER.md, « Sauvegarde hors site »)";
const OFFSITE_LOGS: &str = "journalctl -u helvyx-offsite -n 40 --no-pager";

/// `env_file_present`: the credentials file exists. With no status yet, that means the
/// copy is set up but has not run, not that it was never configured.
fn offsite_check_from(status: Option<&serde_json::Value>, env_file_present: bool) -> Check {
    let not_configured = || {
        Check::new(
            "offsite",
            "Copie hors site",
            Status::Warn,
            "sauvegarde hors site non configurée",
            Some(OFFSITE_SETUP),
        )
    };
    let Some(status) = status else {
        return if env_file_present {
            Check::new(
                "offsite",
                "Copie hors site",
                Status::Warn,
                "copie hors site configurée, pas encore lancée",
                Some("systemctl start helvyx-offsite.service"),
            )
        } else {
            not_configured()
        };
    };
    if status["offsite_configured"].as_bool() != Some(true) {
        return not_configured();
    }
    let result = status["result"].as_str().unwrap_or("inconnu");
    if result != "success" {
        return Check::new(
            "offsite",
            "Copie hors site",
            Status::Warn,
            format!("dernière copie hors site en échec ({result})"),
            Some(OFFSITE_LOGS),
        );
    }
    let age = status["at"].as_str().and_then(age_days);
    match age {
        Some(d) if d <= OFFSITE_MAX_AGE_DAYS => Check::new(
            "offsite",
            "Copie hors site",
            Status::Ok,
            format!("copie hors site il y a {}", human_age(d)),
            None,
        ),
        Some(d) => Check::new(
            "offsite",
            "Copie hors site",
            Status::Warn,
            format!("dernière copie hors site il y a {}", human_age(d)),
            Some(OFFSITE_LOGS),
        ),
        None => Check::new(
            "offsite",
            "Copie hors site",
            Status::Warn,
            "date de la dernière copie hors site illisible",
            Some(OFFSITE_LOGS),
        ),
    }
}

/// Weekly restore test, from `restore.json` (scripts/restore-check.sh). `None` where its timer is
/// not installed (desktop, Docker) and it never ran.
fn restore_check(state_dir: &Path, timer: &Path) -> Option<Check> {
    let status = std::fs::read_to_string(state_dir.join("restore.json"))
        .ok()
        .and_then(|raw| serde_json::from_str::<serde_json::Value>(&raw).ok());
    let installed_days = timer
        .metadata()
        .and_then(|m| m.modified())
        .ok()
        .map(|at| at.elapsed().map_or(0.0, |e| e.as_secs_f64() / 86400.0));
    restore_check_from(status.as_ref(), installed_days)
}

/// The timer is weekly.
const RESTORE_MAX_AGE_DAYS: f64 = 8.0;

fn restore_check_from(
    status: Option<&serde_json::Value>,
    installed_days: Option<f64>,
) -> Option<Check> {
    const LOGS: &str = "journalctl -u helvyx-restore-check -n 40 --no-pager";
    let check = |state: Status, detail: String| {
        let action = (state != Status::Ok).then_some(LOGS);
        Some(Check::new(
            "restore",
            "Essai de restauration",
            state,
            detail,
            action,
        ))
    };
    let Some(status) = status else {
        // The first run is the Sunday after the installation.
        return if installed_days? > RESTORE_MAX_AGE_DAYS {
            check(Status::Warn, "essai jamais lancé".into())
        } else {
            check(Status::Ok, "premier essai dimanche".into())
        };
    };
    if status["covered"].as_bool() == Some(false) {
        return check(
            Status::Ok,
            "base sur une autre machine : non vérifiée".into(),
        );
    }
    let age = status["at"].as_str().and_then(age_days);
    let result = status["result"].as_str().unwrap_or("inconnu");
    match age {
        _ if result != "success" => {
            check(Status::Warn, format!("dernier essai en échec ({result})"))
        }
        _ if status["exit_status"].as_str() == Some("3") => check(
            Status::Warn,
            "la dernière copie se charge, mais son contenu ou sa date est à vérifier".into(),
        ),
        Some(d) if d <= RESTORE_MAX_AGE_DAYS => check(
            Status::Ok,
            format!("dernière copie vérifiée il y a {}", human_age(d)),
        ),
        Some(d) => check(
            Status::Warn,
            format!("dernier essai il y a {}", human_age(d)),
        ),
        None => check(Status::Warn, "date du dernier essai illisible".into()),
    }
}

/// Age of the newest database dump (`helvyx-<date>.dump`, scripts/backup.sh). The other files of the
/// folder do not count: blobs without the database are not a backup.
pub(crate) fn newest_backup_age_days(dir: &Path) -> Option<f64> {
    let entries = std::fs::read_dir(dir).ok()?;
    let mut newest: Option<std::time::SystemTime> = None;
    for entry in entries.flatten() {
        let name = entry.file_name();
        let name = name.to_string_lossy();
        if name.starts_with("helvyx-")
            && name.ends_with(".dump")
            && let Ok(meta) = entry.metadata()
            && meta.is_file()
        {
            let modified = meta.modified().ok()?;
            newest = Some(match newest {
                Some(current) if current > modified => current,
                _ => modified,
            });
        }
    }
    let modified = newest?;
    let age = std::time::SystemTime::now().duration_since(modified).ok()?;
    Some(age.as_secs_f64() / 86400.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn statuses(r: &RemoteChecks) -> [Status; 4] {
        [
            r.https.status,
            r.tailscale.status,
            r.wireguard.status,
            r.remote.status,
        ]
    }

    fn offsite_status(configured: bool, result: &str, days_ago: i64) -> serde_json::Value {
        let at = (Utc::now() - chrono::Duration::days(days_ago))
            .format("%Y-%m-%dT%H:%M:%SZ")
            .to_string();
        serde_json::json!({
            "at": at,
            "result": result,
            "exit_status": "0",
            "offsite_configured": configured,
        })
    }

    #[test]
    fn https_without_secure_cookies_is_a_warning_only() {
        for (url, secure, warns) in [
            ("https://hub.example.ch", false, true),
            (" HTTPS://hub.example.ch", false, true),
            ("https://hub.example.ch", true, false),
            ("http://127.0.0.1:8787", false, false),
            ("", false, false),
        ] {
            let check = secure_cookies_check(url, secure);
            assert_eq!(check.is_some(), warns, "{url} {secure}");
            if let Some(check) = check {
                assert_eq!(check.status, Status::Warn);
                assert!(check.action.unwrap().contains("secure_cookies = true"));
            }
        }
    }

    #[test]
    fn secret_files_check_names_the_file_only() {
        let ok = secret_files_check(&[]);
        assert_eq!(ok.status, Status::Ok);
        let bad = secret_files_check(&["calendar.env"]);
        assert_eq!(bad.status, Status::Warn);
        assert!(bad.detail.contains("calendar.env"));
        assert!(bad.action.is_some());
    }

    #[test]
    fn offsite_missing_status_warns_not_configured() {
        let c = offsite_check_from(None, false);
        assert_eq!(c.status, Status::Warn);
        assert!(c.detail.contains("non configurée"));
        assert!(c.action.is_some());
    }

    #[test]
    fn offsite_missing_status_with_env_file_is_not_run_yet() {
        let c = offsite_check_from(None, true);
        assert_eq!(c.status, Status::Warn);
        assert!(c.detail.contains("pas encore lancée"));
        assert!(!c.detail.contains("non configurée"));
        assert_eq!(
            c.action.as_deref(),
            Some("systemctl start helvyx-offsite.service")
        );
    }

    #[test]
    fn offsite_not_configured_warns() {
        let c = offsite_check_from(Some(&offsite_status(false, "success", 0)), false);
        assert_eq!(c.status, Status::Warn);
        assert!(c.detail.contains("non configurée"));
    }

    #[test]
    fn offsite_recent_success_is_ok() {
        let c = offsite_check_from(Some(&offsite_status(true, "success", 1)), false);
        assert_eq!(c.status, Status::Ok);
        assert!(c.action.is_none());
    }

    #[test]
    fn offsite_failed_run_warns_with_result() {
        let c = offsite_check_from(Some(&offsite_status(true, "exit-code", 0)), false);
        assert_eq!(c.status, Status::Warn);
        assert!(c.detail.contains("exit-code"));
    }

    #[test]
    fn offsite_older_than_eight_days_warns() {
        let c = offsite_check_from(Some(&offsite_status(true, "success", 9)), false);
        assert_eq!(c.status, Status::Warn);
        assert!(c.detail.contains("il y a"));
    }

    #[test]
    fn offsite_unreadable_date_warns() {
        let v = serde_json::json!({"at": "pas une date", "result": "success", "offsite_configured": true});
        let c = offsite_check_from(Some(&v), false);
        assert_eq!(c.status, Status::Warn);
    }

    #[test]
    fn offsite_check_reads_file_in_state_dir() {
        let dir = std::env::temp_dir().join(format!("helvyx-offsite-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(
            dir.join("offsite.json"),
            offsite_status(true, "success", 0).to_string(),
        )
        .unwrap();
        let env = dir.join("restic.env");
        assert_eq!(offsite_backup_check(&dir, &env).status, Status::Ok);
        std::fs::remove_dir_all(&dir).unwrap();
        // Directory with no file at all: not configured.
        assert_eq!(offsite_backup_check(&dir, &env).status, Status::Warn);
    }

    #[test]
    fn restore_check_states() {
        let at = |days: i64| (chrono::Utc::now() - chrono::Duration::days(days)).to_rfc3339();
        let run = |days, result: &str, exit: &str, covered| serde_json::json!({"at": at(days), "result": result, "exit_status": exit, "covered": covered});
        let status = |v: serde_json::Value| restore_check_from(Some(&v), None).unwrap().status;
        assert_eq!(status(run(1, "success", "0", true)), Status::Ok);
        assert_eq!(status(run(9, "success", "0", true)), Status::Warn);
        assert_eq!(status(run(1, "success", "3", true)), Status::Warn);
        assert_eq!(status(run(1, "exit-code", "1", true)), Status::Warn);
        assert_eq!(status(run(30, "success", "0", false)), Status::Ok);
        // Never ran: nothing without the timer, a warning once a Sunday has passed.
        assert!(restore_check_from(None, None).is_none());
        let waiting = |days| restore_check_from(None, Some(days)).unwrap().status;
        assert_eq!((waiting(1.0), waiting(9.0)), (Status::Ok, Status::Warn));
    }

    #[test]
    fn url_host_strips_scheme_port_path() {
        assert_eq!(
            url_host("https://Helvyx-Host.tail1234.ts.net/"),
            "helvyx-host.tail1234.ts.net"
        );
        assert_eq!(url_host("http://127.0.0.1:8787"), "127.0.0.1");
        assert_eq!(
            url_host("https://u@helvyx.example.ch:8443/x"),
            "helvyx.example.ch"
        );
        assert_eq!(url_host("https://[::1]:8443"), "::1");
    }

    #[test]
    fn ts_net_base_url_is_ready_even_without_local_tailscale() {
        // Helvyx in a container: tailscale serve runs on its host.
        let r = remote_checks("https://helvyx.tail1234.ts.net", false, false, false);
        assert!(r.https_ok);
        assert_eq!(statuses(&r), [Status::Ok; 4]);
        assert!(r.tailscale.detail.contains("hôte"));
        assert!(r.wireguard.detail.starts_with("optionnel"));
        assert!(
            r.remote
                .detail
                .contains("Tailscale (helvyx.tail1234.ts.net)")
        );
    }

    #[test]
    fn local_tailscale_with_http_base_url_is_not_https() {
        let r = remote_checks("http://127.0.0.1:8787", false, true, true);
        assert!(!r.https_ok);
        assert_eq!(r.https.status, Status::Missing);
        assert!(r.https.action.as_deref().unwrap().contains("ts.net"));
        // No more "HTTPS mobile disponible" next to a red HTTPS check.
        assert_eq!(r.tailscale.status, Status::Warn);
        assert!(!r.tailscale.detail.contains("disponible"));
        assert_eq!(r.remote.status, Status::Ok);
        assert_eq!(r.wireguard.status, Status::Ok);
    }

    #[test]
    fn other_https_host_makes_tailscale_and_wireguard_optional() {
        let r = remote_checks("https://helvyx.example.ch", false, false, false);
        assert_eq!(statuses(&r), [Status::Ok; 4]);
        assert!(r.tailscale.detail.starts_with("optionnel"));
        assert!(r.remote.detail.contains("HTTPS (helvyx.example.ch)"));
    }

    #[test]
    fn nothing_configured_is_missing_and_warned() {
        let r = remote_checks("http://127.0.0.1:8787", false, false, false);
        assert_eq!(
            statuses(&r),
            [Status::Missing, Status::Warn, Status::Warn, Status::Missing]
        );
    }

    #[test]
    fn wireguard_alone_is_a_remote_path_but_not_https() {
        let r = remote_checks("http://10.0.0.51:8787", true, false, false);
        assert_eq!(
            statuses(&r),
            [Status::Missing, Status::Warn, Status::Ok, Status::Ok]
        );
        assert_eq!(r.remote.detail, "via WireGuard");
    }

    #[test]
    fn https_on_localhost_is_not_reachable_from_the_phone() {
        let r = remote_checks("https://localhost:8443", false, false, false);
        assert!(!r.https_ok);
        assert_eq!(r.https.status, Status::Warn);
        assert_eq!(r.remote.status, Status::Missing);
    }

    #[test]
    fn private_lan_addresses_are_local_only() {
        for url in [
            "https://10.0.0.51",
            "https://helvyx.home.lan",
            "https://10.0.0.5:8443",
            "https://[fd00::5]",
        ] {
            let r = remote_checks(url, false, false, false);
            assert!(!r.https_ok, "{url}");
            assert_eq!(r.https.status, Status::Warn, "{url}");
            assert_eq!(r.remote.status, Status::Missing, "{url}");
        }
        for host in [
            "172.16.0.1",
            "172.31.255.1",
            "169.254.1.1",
            "fe80::1",
            "srv.local",
            "x.internal",
            "h.home.arpa",
        ] {
            assert!(is_local_host(host), "{host}");
        }
        for host in [
            "172.32.0.1",
            "8.8.8.8",
            "helvyx.example.ch",
            "helvyx.tail1234.ts.net",
            "2001:db8::1",
        ] {
            assert!(!is_local_host(host), "{host}");
        }
    }

    #[test]
    fn human_age_units() {
        assert_eq!(human_age(0.01), "quelques minutes");
        assert_eq!(human_age(0.5), "12 h");
        assert_eq!(human_age(3.2), "3 j");
    }

    #[test]
    fn ntfy_actions_warning_only_for_public_server_without_token() {
        assert!(ntfy_actions_exposed(true, true, "", "https://ntfy.sh"));
        assert!(ntfy_actions_exposed(true, true, " ", "https://NTFY.sh/"));
        assert!(!ntfy_actions_exposed(true, true, "tk_x", "https://ntfy.sh"));
        assert!(!ntfy_actions_exposed(true, false, "", "https://ntfy.sh"));
        assert!(!ntfy_actions_exposed(false, true, "", "https://ntfy.sh"));
        assert!(!ntfy_actions_exposed(
            true,
            true,
            "",
            "https://ntfy.example.org"
        ));
        assert!(!ntfy_actions_exposed(
            true,
            true,
            "",
            "http://pi.tailnet.ts.net:8080"
        ));
    }

    #[test]
    fn summarize_counts() {
        assert_eq!(summarize(&["ics", "ics", "local"]), "ics×2, local×1");
    }

    #[test]
    fn age_parses_rfc3339() {
        assert!(age_days("2026-11-25T12:00:00Z").is_some());
        assert!(age_days("nope").is_none());
    }
}
