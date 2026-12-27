//! État du hub : ce qui ne marche pas, calculé à partir des faits (#28).
//!
//! `gather` lit la base et le disque, `assess` transforme les faits en
//! problèmes (pure fonction, testable sans horloge ni disque). `GET /api/health`
//! et `helvyx doctor` affichent le même résultat.

use crate::config::Config;
use crate::lang::{plural, tr};
use crate::readiness::{self, Check, Status};
use crate::stamp::Stamp;
use chrono::{DateTime, Duration, Utc};
use serde::{Deserialize, Serialize};
use sqlx::PgPool;

/// A source with no successful sync for this long is "muette".
pub const SILENT_HOURS: i64 = 24;
/// Failed ntfy sends counted over this window.
pub const FAILED_WINDOW_HOURS: i64 = 24;
/// Below this free space on the data disk, it is an error.
pub const DISK_MIN_GB: u64 = 2;
/// A local backup older than this is a warning.
pub const BACKUP_MAX_DAYS: f64 = 7.0;
/// The automatic update must have checked for a new tag within this many days.
pub const UPDATE_MAX_DAYS: f64 = 3.0;

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct SourceFact {
    pub name: String,
    pub kind: String,
    pub enabled: bool,
    pub last_sync_at: Option<String>,
    /// Finish time of the last successful run (`sync_runs`), if any.
    pub last_success_at: Option<String>,
    pub last_status: Option<String>,
    pub last_error: Option<String>,
}

/// Last run of the automatic update (`scripts/self-update.sh`).
/// `result`: ok, uptodate, no_tag, refused or failed.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct UpdateStatus {
    pub at: String,
    pub result: String,
    pub version: String,
    pub message: String,
}

/// Raw facts, read from the database and the disk.
#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct Facts {
    pub sources: Vec<SourceFact>,
    pub failed_sends: i64,
    pub last_sent_at: Option<String>,
    pub pending: i64,
    /// `None`: not known, the server runs without checksums.
    pub integrity_ok: Option<bool>,
    /// `None` when the server does not answer.
    pub data_checksums: Option<bool>,
    /// Indexes PostgreSQL does not use, left by an interrupted build.
    pub invalid_indexes: i64,
    /// Optional extension: faster search inside words.
    pub pg_trgm: bool,
    pub disk_free_gb: Option<u64>,
    pub backup_age_days: Option<f64>,
    pub db_bytes: Option<u64>,
    pub update: Option<UpdateStatus>,
    /// Migrations recorded as applied in `_sqlx_migrations`.
    pub migrations_applied: i64,
    /// Highest applied migration version.
    pub migrations_latest: Option<i64>,
    /// Migrations embedded in this build.
    pub migrations_expected: i64,
    /// Version of the running binary (`VERSION`).
    pub running_version: String,
}

#[derive(Debug, Clone, Copy, Serialize, PartialEq, Eq, PartialOrd, Ord)]
#[serde(rename_all = "lowercase")]
pub enum Level {
    Error,
    Warning,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct Problem {
    pub id: String,
    pub area: &'static str,
    pub level: Level,
    /// Short French title, shown in the summary.
    pub title: String,
    /// What is wrong, in French.
    pub detail: String,
    /// Concrete next step, in French.
    pub action: String,
    /// Raw error text (masked), shown collapsed as « Détail technique ».
    #[serde(skip_serializing_if = "Option::is_none")]
    pub technical: Option<String>,
}

/// A configuration check that passes: shown collapsed, never as a problem.
#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct PassingCheck {
    pub label: String,
    pub detail: String,
    /// An optional service left unset (shown as « non configurée », not as a pass).
    pub unset: bool,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct Health {
    /// "ok" or "problems".
    pub status: &'static str,
    /// "Tout va bien" or "N problème(s)".
    pub summary: String,
    pub problems: Vec<Problem>,
    /// Readiness checks that pass ("Configuration : N vérifications réussies").
    pub passing: Vec<PassingCheck>,
    pub facts: Facts,
}

/// Readiness checks whose state is already a problem above: not repeated.
const COVERED_BY_FACTS: &[&str] = &["disk", "backup", "sync", "sources", "scheduler"];

/// Optional services: a warning here means « not configured », shown as info, never a problem.
const OPTIONAL: &[&str] = &["moodle", "microsoft", "obsidian"];

/// Pure: the problems implied by the facts at `now`, errors first.
pub fn assess(facts: &Facts, now: DateTime<Utc>) -> Vec<Problem> {
    let mut out = Vec::new();
    let silent_before = now - Duration::hours(SILENT_HOURS);
    for source in facts.sources.iter().filter(|s| s.enabled) {
        let id = format!("source:{}", source.name);
        if source.last_status.as_deref() == Some("error") {
            let friendly = source
                .last_error
                .as_deref()
                .map(|e| crate::syncerr::explain(&source.kind, e));
            out.push(Problem {
                id,
                area: "sources",
                technical: friendly
                    .as_ref()
                    .map(|f| f.detail.clone())
                    .filter(|d| !d.trim().is_empty()),
                level: Level::Error,
                title: source.name.clone(),
                detail: friendly
                    .as_ref()
                    .map(|f| f.message.clone())
                    .unwrap_or_else(|| {
                        tr("The last sync failed.", "La dernière synchro a échoué.").into()
                    }),
                action: friendly.map(|f| f.action).unwrap_or_else(|| {
                    tr(
                        "Settings → Sources: check the source, then “Sync”.",
                        "Réglages → Sources : vérifie la source, puis « Synchroniser ».",
                    )
                    .into()
                }),
            });
            continue;
        }
        let last = source
            .last_sync_at
            .as_deref()
            .and_then(|t| DateTime::parse_from_rfc3339(t).ok())
            .map(|t| t.with_timezone(&Utc));
        match last {
            None => out.push(Problem {
                id,
                area: "sources",
                technical: None,
                level: Level::Warning,
                title: tr!(
                    "Source never synced: {}",
                    "Source jamais synchronisée : {}",
                    source.name
                ),
                detail: tr(
                    "no successful sync for this source",
                    "aucune synchro réussie pour cette source",
                )
                .into(),
                action: tr(
                    "Settings → Sources: “Sync”",
                    "Réglages → Sources : « Synchroniser »",
                )
                .into(),
            }),
            Some(at) if at < silent_before => out.push(Problem {
                id,
                area: "sources",
                technical: None,
                level: Level::Warning,
                title: tr!("Silent source: {}", "Source muette : {}", source.name),
                detail: tr!(
                    "no sync for {} h",
                    "aucune synchro depuis {} h",
                    (now - at).num_hours()
                ),
                action: tr(
                    "Settings → Sources: “Sync”; if this persists, check the link",
                    "Réglages → Sources : « Synchroniser » ; si ça persiste, vérifie le lien",
                )
                .into(),
            }),
            Some(_) => {}
        }
    }
    if facts.failed_sends > 0 {
        out.push(Problem {
            id: "notifications:failed".into(),
            area: "notifications",
            technical: None,
            level: Level::Warning,
            title: tr("Notifications not sent", "Notifications en échec").into(),
            detail: tr!(
                "{} in {FAILED_WINDOW_HOURS} h",
                "{} en {FAILED_WINDOW_HOURS} h",
                plural(
                    facts.failed_sends,
                    "failed ntfy message",
                    "failed ntfy messages",
                    "envoi ntfy échoué",
                    "envois ntfy échoués"
                )
            ),
            action: tr(
                "helvyx notify history, then helvyx notify test",
                "helvyx notify history, puis helvyx notify test",
            )
            .into(),
        });
    }
    if facts.integrity_ok == Some(false) {
        out.push(Problem {
            id: "database:integrity".into(),
            area: "base",
            technical: None,
            level: Level::Error,
            title: tr("Database damaged", "Base de données abîmée").into(),
            detail: tr(
                "PostgreSQL is not responding or reports damaged pages",
                "PostgreSQL ne répond pas ou signale des pages abîmées",
            )
            .into(),
            action: tr(
                "Stop writing: back up the data folder, then check with helvyx doctor",
                "Ne pas continuer à écrire : sauvegarder le dossier de données, puis vérifier avec helvyx doctor",
            )
            .into(),
        });
    }
    if facts.data_checksums == Some(false) {
        out.push(Problem {
            id: "database:checksums".into(),
            area: "base",
            technical: None,
            level: Level::Warning,
            title: tr(
                "Database integrity not checked",
                "Intégrité de la base non vérifiée",
            )
            .into(),
            detail: tr(
                "PostgreSQL data checksums are disabled: a damaged page would not be reported",
                "les sommes de contrôle de PostgreSQL sont désactivées : une page abîmée ne serait pas signalée",
            )
            .into(),
            action: tr(
                "Stop PostgreSQL, then run pg_checksums --enable on its data directory (PostgreSQL 18 enables them by default in initdb)",
                "Arrêter PostgreSQL, puis lancer pg_checksums --enable sur son dossier de données (PostgreSQL 18 les active par défaut à la création, avec initdb)",
            )
            .into(),
        });
    }
    if facts.invalid_indexes > 0 {
        out.push(Problem {
            id: "database:indexes".into(),
            area: "base",
            technical: None,
            level: Level::Warning,
            title: tr("Invalid database indexes", "Index de la base invalides").into(),
            detail: plural(
                facts.invalid_indexes,
                "index that PostgreSQL does not use",
                "indexes that PostgreSQL does not use",
                "index que PostgreSQL n'utilise pas",
                "index que PostgreSQL n'utilise pas",
            ),
            action: tr(
                "Run REINDEX DATABASE in psql on the helvyx database",
                "Lancer REINDEX DATABASE dans psql, sur la base de helvyx",
            )
            .into(),
        });
    }
    if let Some(gb) = facts.disk_free_gb.filter(|gb| *gb < DISK_MIN_GB) {
        out.push(Problem {
            id: "server:disk".into(),
            area: "serveur",
            technical: None,
            level: Level::Error,
            title: tr("Disk almost full", "Disque presque plein").into(),
            detail: tr!(
                "{gb} GB free on the data disk",
                "{gb} Go libres sur le disque des données"
            ),
            action: tr(
                "Free up space on the data disk",
                "Libérer de l'espace sur le disque des données",
            )
            .into(),
        });
    }
    match facts.backup_age_days {
        None => out.push(Problem {
            id: "server:backup".into(),
            area: "serveur",
            technical: None,
            level: Level::Warning,
            title: tr("No backup", "Aucune sauvegarde").into(),
            detail: tr("no local backup found", "aucune sauvegarde locale trouvée").into(),
            action: tr(
                "scripts/backup.sh, then off-site copy",
                "scripts/backup.sh, puis copie hors site",
            )
            .into(),
        }),
        Some(days) if days > BACKUP_MAX_DAYS => out.push(Problem {
            id: "server:backup".into(),
            area: "serveur",
            technical: None,
            level: Level::Warning,
            title: tr("Old backup", "Sauvegarde ancienne").into(),
            detail: tr!(
                "last backup {} ago",
                "dernière sauvegarde il y a {}",
                plural(days.floor() as i64, "day", "days", "jour", "jours")
            ),
            action: tr(
                "scripts/backup.sh, then off-site copy",
                "scripts/backup.sh, puis copie hors site",
            )
            .into(),
        }),
        Some(_) => {}
    }
    if facts.migrations_applied > facts.migrations_expected {
        out.push(Problem {
            id: "database:migrations-newer".into(),
            area: "base",
            technical: None,
            level: Level::Error,
            title: tr(
                "Database newer than the program",
                "Base plus récente que le programme",
            )
            .into(),
            detail: tr!("{} migrations applied, this program only knows {}", "{} migrations appliquées, ce programme n'en connaît que {}", facts.migrations_applied, facts.migrations_expected),
            action: tr(
                "Install the latest version of helvyx with scripts/update.sh; do not downgrade on this database",
                "Installer la version la plus récente de helvyx avec scripts/update.sh ; ne pas revenir à une version plus ancienne sur cette base",
            )
            .into(),
        });
    } else if facts.migrations_applied < facts.migrations_expected {
        let (applied, expected) = (facts.migrations_applied, facts.migrations_expected);
        let words = plural(
            applied,
            "migration applied",
            "migrations applied",
            "migration appliquée",
            "migrations appliquées",
        );
        out.push(Problem {
            id: "database:migrations".into(),
            area: "base",
            technical: None,
            level: Level::Warning,
            title: tr(
                "Pending database migrations",
                "Migrations de base en attente",
            )
            .into(),
            detail: tr!(
                "{applied} of {expected} migrations applied",
                "{words} sur {expected}"
            ),
            action: tr(
                "Restart helvyx: migrations run at startup",
                "Redémarrer helvyx : les migrations s'appliquent au démarrage",
            )
            .into(),
        });
    }
    out.extend(update_problem(facts.update.as_ref(), now));
    out.sort_by_key(|p| p.level);
    out
}

/// Automatic update: a failed or refused run, or no check for several days.
fn update_problem(update: Option<&UpdateStatus>, now: DateTime<Utc>) -> Option<Problem> {
    let problem = |title: String, detail: String| Problem {
        id: "update".into(),
        area: "serveur",
        technical: None,
        level: Level::Warning,
        title,
        detail,
        action: tr(
            "journalctl -u helvyx-update, then scripts/self-update.sh if needed",
            "journalctl -u helvyx-update, puis scripts/self-update.sh si besoin",
        )
        .into(),
    };
    let Some(update) = update else {
        return Some(problem(
            tr(
                "Automatic update: no record",
                "Mise à jour automatique : aucune trace",
            )
            .into(),
            tr(
                "the helvyx-update service has never written a result",
                "le service helvyx-update n'a jamais écrit de résultat",
            )
            .into(),
        ));
    };
    if update.result == "failed" || update.result == "refused" {
        return Some(problem(
            tr(
                "Last automatic update failed",
                "Dernière mise à jour automatique échouée",
            )
            .into(),
            update.message.clone(),
        ));
    }
    let checked = DateTime::parse_from_rfc3339(&update.at)
        .ok()?
        .with_timezone(&Utc);
    let age = (now - checked).num_hours() as f64 / 24.0;
    (age > UPDATE_MAX_DAYS).then(|| {
        problem(
            tr(
                "Automatic update: no recent check",
                "Mise à jour automatique : pas de contrôle récent",
            )
            .into(),
            tr!(
                "last check {} ago",
                "dernier contrôle il y a {}",
                plural(age.floor() as i64, "day", "days", "jour", "jours")
            ),
        )
    })
}

/// Readiness checks that are not ok become problems (action from the check);
/// the passing ones are returned for the collapsed list.
pub fn readiness_split(checks: &[Check]) -> (Vec<Problem>, Vec<PassingCheck>) {
    let mut problems = Vec::new();
    let mut passing = Vec::new();
    for check in checks {
        let optional_unset = check.status == Status::Warn && OPTIONAL.contains(&check.id);
        if check.status == Status::Ok || optional_unset {
            passing.push(PassingCheck {
                label: check.label.into(),
                detail: if optional_unset {
                    tr("not configured", "non configuré").into()
                } else {
                    check.detail.clone()
                },
                unset: optional_unset,
            });
            continue;
        }
        if COVERED_BY_FACTS.contains(&check.id) {
            continue;
        }
        problems.push(Problem {
            id: format!("readiness:{}", check.id),
            area: "configuration",
            technical: None,
            level: if check.status == Status::Missing {
                Level::Error
            } else {
                Level::Warning
            },
            title: check.label.into(),
            detail: check.detail.clone(),
            action: check.action.clone().unwrap_or_else(|| {
                tr("See Settings → Hub status", "Voir Réglages → État du hub").into()
            }),
        });
    }
    (problems, passing)
}

/// Database checks that pass, and the optional extension.
fn database_passing(facts: &Facts) -> Vec<PassingCheck> {
    let check = |label: &str, detail: &str, unset| PassingCheck {
        label: label.into(),
        detail: detail.into(),
        unset,
    };
    let mut out = Vec::new();
    if facts.data_checksums == Some(true) && facts.integrity_ok == Some(true) {
        out.push(check(
            tr("Database integrity", "Intégrité de la base"),
            tr(
                "checksums enabled, no damaged pages reported",
                "sommes de contrôle actives, aucune page abîmée signalée",
            ),
            false,
        ));
    }
    // No answer from the server: nothing is known about the extension.
    if facts.data_checksums.is_some() {
        out.push(if facts.pg_trgm {
            check(
                tr("pg_trgm extension", "Extension pg_trgm"),
                tr("installed", "installée"),
                false,
            )
        } else {
            check(
                tr("pg_trgm extension", "Extension pg_trgm"),
                tr(
                    "missing: search works without its indexes (docs/exploitation/SERVER.md)",
                    "absente : la recherche marche, sans ses index (docs/exploitation/SERVER.md)",
                ),
                true,
            )
        });
    }
    out
}

/// Assemble the report: facts, readiness, problems and the one-line summary.
pub fn assemble(facts: Facts, checks: &[Check], now: DateTime<Utc>) -> Health {
    let (readiness_problems, mut passing) = readiness_split(checks);
    passing.extend(database_passing(&facts));
    let mut problems = assess(&facts, now);
    problems.extend(readiness_problems);
    problems.sort_by_key(|p| p.level);
    let (status, summary) = match problems.len() {
        0 => ("ok", tr("All good", "Tout va bien").to_string()),
        1 => ("problems", tr("1 problem", "1 problème").to_string()),
        n => ("problems", tr!("{n} problems", "{n} problèmes")),
    };
    Health {
        status,
        summary,
        problems,
        passing,
        facts,
    }
}

/// Facts and problems only, without the readiness checks.
pub fn build(facts: Facts, now: DateTime<Utc>) -> Health {
    assemble(facts, &[], now)
}

/// One `sources` row: id, name, kind, enabled, last sync time, last success, status, last error.
type SourceRow = (
    i64,
    String,
    String,
    bool,
    Option<Stamp>,
    Option<Stamp>,
    Option<String>,
    Option<String>,
);

/// Read the facts from the database and the data directory.
pub async fn gather(cfg: &Config, pool: &PgPool, now: DateTime<Utc>) -> Facts {
    let rows: Vec<SourceRow> = sqlx::query_as(
        "SELECT s.id, s.name, s.kind, s.enabled, s.last_sync_at,
                (SELECT max(r.finished_at) FROM sync_runs r WHERE r.source_id = s.id AND r.status = 'ok'),
                s.last_status, s.last_error
             FROM sources s ORDER BY s.id",
    )
    .fetch_all(pool)
    .await
    .unwrap_or_default();
    let sources = rows
        .into_iter()
        .map(
            |(_id, name, kind, enabled, last_sync_at, last_success_at, last_status, last_error)| {
                SourceFact {
                    name,
                    kind,
                    enabled,
                    last_sync_at: last_sync_at.map(Into::into),
                    last_success_at: last_success_at.map(Into::into),
                    last_status,
                    last_error,
                }
            },
        )
        .collect();
    let (failed_sends,): (i64,) = sqlx::query_as(
        "SELECT count(*) FROM notifications WHERE status = 'failed'
         AND created_at > $1",
    )
    .bind(now - chrono::Duration::hours(FAILED_WINDOW_HOURS))
    .fetch_one(pool)
    .await
    .unwrap_or((0,));
    let (last_sent_at,): (Option<Stamp>,) =
        sqlx::query_as("SELECT max(sent_at) FROM notifications WHERE status = 'sent'")
            .fetch_one(pool)
            .await
            .unwrap_or((None,));
    let (pending,): (i64,) =
        sqlx::query_as("SELECT count(*) FROM notifications WHERE status = 'pending'")
            .fetch_one(pool)
            .await
            .unwrap_or((0,));
    let data_checksums: Option<bool> =
        sqlx::query_scalar("SELECT current_setting('data_checksums') = 'on'")
            .fetch_one(pool)
            .await
            .ok();
    // Damaged pages PostgreSQL has met so far: it only looks for them with checksums.
    // No answer at all is a problem too.
    let integrity_ok = if data_checksums == Some(false) {
        None
    } else {
        Some(
            sqlx::query_scalar::<_, bool>(
                "SELECT coalesce(checksum_failures, 0) = 0 FROM pg_stat_database
                 WHERE datname = current_database()",
            )
            .fetch_one(pool)
            .await
            .unwrap_or(false),
        )
    };
    let invalid_indexes: i64 =
        sqlx::query_scalar("SELECT count(*) FROM pg_index WHERE NOT indisvalid")
            .fetch_one(pool)
            .await
            .unwrap_or(0);
    let pg_trgm: bool =
        sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM pg_extension WHERE extname = 'pg_trgm')")
            .fetch_one(pool)
            .await
            .unwrap_or(false);
    let db_bytes: Option<i64> = sqlx::query_scalar("SELECT pg_database_size(current_database())")
        .fetch_one(pool)
        .await
        .ok();
    let (migrations_applied, migrations_latest): (i64, Option<i64>) =
        sqlx::query_as("SELECT count(*), max(version) FROM _sqlx_migrations WHERE success")
            .fetch_one(pool)
            .await
            .unwrap_or((0, None));
    let data_dir = &cfg.paths.data_dir;
    Facts {
        sources,
        failed_sends,
        last_sent_at: last_sent_at.map(Into::into),
        pending,
        integrity_ok,
        data_checksums,
        invalid_indexes,
        pg_trgm,
        disk_free_gb: crate::readiness::free_gb(data_dir),
        backup_age_days: crate::readiness::newest_backup_age_days(&data_dir.join("backups")),
        db_bytes: db_bytes.map(|b| b as u64),
        update: read_update_status(&cfg.update.status_file),
        migrations_applied,
        migrations_latest,
        migrations_expected: crate::db::MIGRATOR.migrations.len() as i64,
        running_version: crate::app_version().to_string(),
    }
}

/// The status file written by the update script; `None` if missing or unreadable.
pub fn read_update_status(path: &std::path::Path) -> Option<UpdateStatus> {
    serde_json::from_str(&std::fs::read_to_string(path).ok()?).ok()
}

/// Gather the facts and the readiness checks, then build the report.
pub async fn report(cfg: &Config, pool: &PgPool, now: DateTime<Utc>) -> Health {
    let facts = gather(cfg, pool, now).await;
    let checks = readiness::check(cfg, pool).await.checks;
    assemble(facts, &checks, now)
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::TimeZone;

    fn now() -> DateTime<Utc> {
        Utc.with_ymd_and_hms(2026, 12, 10, 12, 0, 0).unwrap()
    }

    fn healthy() -> Facts {
        Facts {
            sources: vec![SourceFact {
                name: "Cours".into(),
                kind: "local".into(),
                enabled: true,
                last_sync_at: Some((now() - Duration::hours(1)).to_rfc3339()),
                last_success_at: Some((now() - Duration::hours(1)).to_rfc3339()),
                last_status: Some("ok".into()),
                last_error: None,
            }],
            failed_sends: 0,
            last_sent_at: None,
            pending: 0,
            integrity_ok: Some(true),
            data_checksums: Some(true),
            invalid_indexes: 0,
            pg_trgm: true,
            disk_free_gb: Some(40),
            backup_age_days: Some(1.0),
            db_bytes: Some(1024),
            update: Some(update_at(now() - Duration::hours(2), "uptodate")),
            migrations_applied: 18,
            migrations_latest: Some(18),
            migrations_expected: 18,
            running_version: "0.1.0".into(),
        }
    }

    fn update_at(at: DateTime<Utc>, result: &str) -> UpdateStatus {
        UpdateStatus {
            at: at.to_rfc3339(),
            result: result.into(),
            version: "v0.3.0".into(),
            message: "déjà à jour".into(),
        }
    }

    #[test]
    fn update_missing_or_failed_or_stale_is_a_warning() {
        let mut f = healthy();
        f.update = None;
        let problems = assess(&f, now());
        assert_eq!(problems[0].title, "Automatic update: no record");

        let mut f = healthy();
        f.update = Some(UpdateStatus {
            message: "v0.3.0 en échec, retour à la version précédente".into(),
            ..update_at(now(), "failed")
        });
        let problems = assess(&f, now());
        assert_eq!(problems[0].title, "Last automatic update failed");
        assert_eq!(
            problems[0].detail,
            "v0.3.0 en échec, retour à la version précédente"
        );

        let mut f = healthy();
        f.update = Some(update_at(now() - Duration::hours(24 * 4 + 3), "uptodate"));
        let problems = assess(&f, now());
        assert_eq!(problems[0].detail, "last check 4 days ago");
    }

    #[test]
    fn recent_successful_update_check_is_fine() {
        let mut f = healthy();
        f.update = Some(update_at(now() - Duration::days(2), "ok"));
        assert!(assess(&f, now()).is_empty());
    }

    #[test]
    fn update_status_file_is_read() {
        let dir = std::env::temp_dir().join(format!("helvyx-health-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let line = r#"{"at":"2026-12-10T11:00:00Z","result":"ok","version":"v0.4.0","message":"mise à jour installée"}"#;
        std::fs::write(dir.join("status.json"), line).unwrap();
        let got = read_update_status(&dir.join("status.json")).unwrap();
        assert_eq!(
            (got.result.as_str(), got.version.as_str()),
            ("ok", "v0.4.0")
        );
        assert!(read_update_status(&dir.join("absent.json")).is_none());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn healthy_hub_says_all_is_well() {
        let report = build(healthy(), now());
        assert_eq!(report.status, "ok");
        assert_eq!(report.summary, "All good");
        assert!(report.problems.is_empty());
    }

    #[test]
    fn failing_and_silent_sources_are_reported_errors_first() {
        let mut f = healthy();
        f.sources[0].last_status = Some("error".into());
        f.sources[0].kind = "ics".into();
        f.sources[0].last_error = Some("the ICS feed responded 404 Not Found".into());
        f.sources.push(SourceFact {
            name: "Moodle".into(),
            kind: "ics".into(),
            enabled: true,
            last_sync_at: Some((now() - Duration::hours(30)).to_rfc3339()),
            last_success_at: Some((now() - Duration::hours(30)).to_rfc3339()),
            last_status: Some("ok".into()),
            last_error: None,
        });
        f.sources.push(SourceFact {
            name: "Jamais".into(),
            kind: "ics".into(),
            enabled: true,
            last_sync_at: None,
            last_success_at: None,
            last_status: None,
            last_error: None,
        });
        f.sources.push(SourceFact {
            name: "Coupée".into(),
            kind: "ics".into(),
            enabled: false,
            last_sync_at: None,
            last_success_at: None,
            last_status: Some("error".into()),
            last_error: Some("x".into()),
        });
        let report = build(f, now());
        let titles: Vec<&str> = report.problems.iter().map(|p| p.title.as_str()).collect();
        assert_eq!(
            titles,
            [
                "Cours",
                "Silent source: Moodle",
                "Source never synced: Jamais",
            ]
        );
        assert_eq!(
            report.problems[0].detail,
            "The calendar was not found (HTTP 404)."
        );
        assert_eq!(
            report.problems[0].technical.as_deref(),
            Some("the ICS feed responded 404 Not Found")
        );
        assert_eq!(report.problems[1].detail, "no sync for 30 h");
        assert_eq!(report.summary, "3 problems");
        assert_eq!(report.status, "problems");
    }

    #[test]
    fn notifications_database_disk_and_backup_problems() {
        let mut f = healthy();
        f.failed_sends = 2;
        f.integrity_ok = Some(false);
        f.disk_free_gb = Some(1);
        f.backup_age_days = Some(10.9);
        let problems = assess(&f, now());
        let ids: Vec<&str> = problems.iter().map(|p| p.id.as_str()).collect();
        assert_eq!(
            ids,
            [
                "database:integrity",
                "server:disk",
                "notifications:failed",
                "server:backup",
            ]
        );
        assert_eq!(problems[2].detail, "2 failed ntfy messages in 24 h");
        assert_eq!(problems[3].detail, "last backup 10 days ago");
        f.failed_sends = 1;
        assert_eq!(assess(&f, now())[2].detail, "1 failed ntfy message in 24 h");
    }

    #[test]
    fn integrity_is_ok_only_with_checksums() {
        let labels = |f: &Facts| -> Vec<String> {
            let passing = build(f.clone(), now()).passing;
            passing.into_iter().map(|c| c.label).collect()
        };
        let mut f = healthy();
        assert_eq!(labels(&f), ["Database integrity", "pg_trgm extension"]);
        f.data_checksums = Some(false);
        f.integrity_ok = None;
        f.invalid_indexes = 2;
        let problems = assess(&f, now());
        let ids: Vec<&str> = problems.iter().map(|p| p.id.as_str()).collect();
        assert_eq!(ids, ["database:checksums", "database:indexes"]);
        assert!(problems.iter().all(|p| p.level == Level::Warning));
        assert_eq!(labels(&f), ["pg_trgm extension"]);
    }

    #[test]
    fn missing_backup_is_a_warning() {
        let mut f = healthy();
        f.backup_age_days = None;
        let problems = assess(&f, now());
        assert_eq!(problems.len(), 1);
        assert_eq!(problems[0].level, Level::Warning);
        assert_eq!(problems[0].title, "No backup");
    }

    #[tokio::test]
    async fn gather_counts_only_recent_failed_sends() {
        let pool = crate::testdb::pool().await;
        let recent = now() - Duration::hours(2);
        let old = now() - Duration::days(3);
        for (status, created) in [("failed", recent), ("failed", old), ("sent", recent)] {
            sqlx::query(
                "INSERT INTO notifications (title, status, created_at, sent_at) VALUES ('t', $1, $2, $3)",
            )
            .bind(status)
            .bind(created)
            .bind(created)
            .execute(&pool)
            .await
            .unwrap();
        }
        let cfg = Config::default();
        let facts = gather(&cfg, &pool, now()).await;
        assert_eq!(facts.failed_sends, 1);
        assert_eq!(facts.last_sent_at.as_deref(), Some(&*Stamp::from(recent)));
        assert_ne!(facts.integrity_ok, Some(false));
    }

    #[test]
    fn pending_migrations_are_a_warning() {
        let mut f = healthy();
        f.migrations_applied = 17;
        let problems = assess(&f, now());
        assert_eq!(problems.len(), 1);
        assert_eq!(problems[0].id, "database:migrations");
        f.migrations_applied = 19;
        let problems = assess(&f, now());
        assert_eq!(problems[0].level, Level::Error);
        assert_eq!(problems[0].id, "database:migrations-newer");
        f.migrations_applied = 17;
        assert_eq!(assess(&f, now())[0].detail, "17 of 18 migrations applied");
    }

    #[tokio::test]
    async fn gather_reports_last_success_and_migrations() {
        let pool = crate::testdb::pool().await;
        let ok_at = now() - Duration::hours(3);
        let source_id: i64 = sqlx::query_scalar(
            "INSERT INTO sources (kind, name) VALUES ('ics', 'Moodle') RETURNING id",
        )
        .fetch_one(&pool)
        .await
        .unwrap();
        sqlx::query("INSERT INTO sync_runs (source_id, started_at, finished_at, status) VALUES ($1, $2, $3, 'ok')")
            .bind(source_id)
            .bind(ok_at)
            .bind(ok_at)
            .execute(&pool)
            .await
            .unwrap();
        sqlx::query("INSERT INTO sync_runs (source_id, started_at, finished_at, status) VALUES ($1, $2, $3, 'error')")
            .bind(source_id)
            .bind(now() - Duration::hours(1))
            .bind(now() - Duration::hours(1))
            .execute(&pool)
            .await
            .unwrap();
        let facts = gather(&Config::default(), &pool, now()).await;
        assert_eq!(
            facts.sources[0].last_success_at.as_deref(),
            Some(&*Stamp::from(ok_at))
        );
        assert_eq!(facts.migrations_applied, facts.migrations_expected);
        assert!(facts.migrations_latest.is_some());
        assert_eq!(facts.running_version, crate::app_version());
    }
}

#[cfg(test)]
mod readiness_tests {
    use super::*;

    fn check(id: &'static str, status: Status) -> Check {
        Check {
            id,
            label: "Sauvegarde hors site",
            status,
            detail: "détail".into(),
            action: Some("copier".into()),
        }
    }

    #[test]
    fn non_ok_checks_become_problems_and_ok_ones_pass() {
        let checks = [
            check("offsite", Status::Warn),
            check("ntfy", Status::Missing),
            check("disk", Status::Missing),
            check("account", Status::Ok),
        ];
        let (problems, passing) = readiness_split(&checks);
        let ids: Vec<&str> = problems.iter().map(|p| p.id.as_str()).collect();
        assert_eq!(ids, ["readiness:offsite", "readiness:ntfy"]);
        assert_eq!(problems[0].level, Level::Warning);
        assert_eq!(problems[1].level, Level::Error);
        assert_eq!(problems[0].action, "copier");
        assert_eq!(passing.len(), 1);
    }

    #[test]
    fn optional_services_left_unset_are_info_not_problems() {
        let checks = [
            check("moodle", Status::Warn),
            check("microsoft", Status::Warn),
            check("obsidian", Status::Warn),
        ];
        let (problems, passing) = readiness_split(&checks);
        assert!(problems.is_empty(), "{problems:?}");
        assert_eq!(passing.len(), 3);
        assert!(
            passing
                .iter()
                .all(|c| c.unset && c.detail == "not configured")
        );
    }

    #[test]
    fn scheduler_failure_is_not_repeated_from_readiness() {
        let checks = [check("scheduler", Status::Missing)];
        let (problems, _) = readiness_split(&checks);
        assert!(problems.is_empty(), "{problems:?}");
    }

    #[test]
    fn assembled_report_counts_readiness_problems() {
        let facts = Facts {
            sources: vec![],
            failed_sends: 0,
            last_sent_at: None,
            pending: 0,
            integrity_ok: Some(true),
            data_checksums: Some(true),
            invalid_indexes: 0,
            pg_trgm: true,
            disk_free_gb: Some(40),
            backup_age_days: Some(1.0),
            db_bytes: None,
            update: Some(UpdateStatus {
                at: Utc::now().to_rfc3339(),
                result: "uptodate".into(),
                version: "v0.1.0".into(),
                message: String::new(),
            }),
            migrations_applied: 1,
            migrations_latest: Some(1),
            migrations_expected: 1,
            running_version: "x".into(),
        };
        let now = Utc::now();
        let report = assemble(facts, &[check("offsite", Status::Warn)], now);
        assert_eq!(report.status, "problems");
        assert_eq!(report.summary, "1 problem");
    }
}
