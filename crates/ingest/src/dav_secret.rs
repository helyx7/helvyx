//! CalDAV and WebDAV passwords: one private file per source, `<data_dir>/source-secrets/<id>`
//! (folder 700, file 600), never in `sources.config`. `scripts/backup.sh` copies the folder.

use anyhow::{Context, Result};
use helvyx_core::lang::tr;
use helvyx_core::models::Source;
use sqlx::PgPool;
use std::io::Write;
use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt};
use std::path::{Path, PathBuf};

fn path(data_dir: &Path, id: i64) -> PathBuf {
    data_dir.join("source-secrets").join(id.to_string())
}

pub(crate) fn store(data_dir: &Path, id: i64, password: &str) -> Result<()> {
    let path = path(data_dir, id);
    if let Some(dir) = path.parent() {
        std::fs::DirBuilder::new()
            .recursive(true)
            .mode(0o700)
            .create(dir)
            .context(tr("password folder", "dossier des mots de passe"))?;
    }
    // Written aside then renamed: a crash never leaves half a password. An old
    // temporary file would keep its own mode, so it is removed first.
    let tmp = path.with_extension("tmp");
    let _ = std::fs::remove_file(&tmp);
    let mut file = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(&tmp)
        .context(tr("password file", "fichier du mot de passe"))?;
    file.write_all(password.as_bytes())?;
    file.sync_all()?;
    std::fs::rename(&tmp, &path).context(tr("password file", "fichier du mot de passe"))
}

pub(crate) fn remove(data_dir: &Path, id: i64) {
    match std::fs::remove_file(path(data_dir, id)) {
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => {
            tracing::warn!("password file of source #{id} not removed: {e}");
        }
        _ => {}
    }
}

/// The stored settings with the password put back, for the fetcher only. A config that
/// still holds one (source test, row not moved yet) is used as it is.
pub(crate) fn full_config(data_dir: &Path, source: &Source) -> Result<String> {
    let mut config: serde_json::Value = serde_json::from_str(&source.config).context(tr(
        "unreadable source configuration",
        "configuration de la source illisible",
    ))?;
    if config["password"].is_null() {
        let password = std::fs::read_to_string(path(data_dir, source.id)).map_err(|_| {
            anyhow::anyhow!(tr(
                "source password not found: remove the source and add it again",
                "mot de passe de la source introuvable : supprime la source puis ajoute-la de nouveau"
            ))
        })?;
        config["password"] = password.into();
    }
    Ok(config.to_string())
}

/// Move the passwords older versions kept in `sources.config` to their files, then
/// rewrite the table so no dead row still holds them (the server's WAL drops them in time). Run at startup.
/// Limit: the table is rewritten once, so a write transaction open at that moment, in any database of the
/// same PostgreSQL server, can leave an old password in a dead row until `sources` is rewritten again.
pub async fn move_out_of_database(pool: &PgPool, data_dir: &Path) -> Result<usize> {
    let rows: Vec<(i64, String)> = sqlx::query_as(
        "SELECT id, config FROM sources
         WHERE kind IN ('caldav', 'webdav') AND json_field(config, 'password') IS NOT NULL",
    )
    .fetch_all(pool)
    .await?;
    for (id, config) in &rows {
        let mut config: serde_json::Value = serde_json::from_str(config)?;
        let password = config
            .as_object_mut()
            .and_then(|c| c.remove("password"))
            .unwrap_or_default();
        store(data_dir, *id, password.as_str().unwrap_or_default())?;
        sqlx::query("UPDATE sources SET config = $1 WHERE id = $2")
            .bind(config.to_string())
            .bind(id)
            .execute(pool)
            .await?;
    }
    if !rows.is_empty() {
        // A plain UPDATE leaves the old row in the table's file.
        // shortcut: one try, see the limit above; retry at the next start if servers are shared.
        // Run without the runtime pool's 8 s statement timeout so a concurrent dump does not cancel it.
        let mut conn = pool.acquire().await?;
        sqlx::query("SET statement_timeout = 0")
            .execute(&mut *conn)
            .await?;
        let vacuum = sqlx::query("VACUUM FULL sources").execute(&mut *conn).await;
        let _ = sqlx::query("RESET statement_timeout")
            .execute(&mut *conn)
            .await;
        vacuum?;
    }
    Ok(rows.len())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::PermissionsExt;

    #[tokio::test]
    async fn an_old_password_leaves_the_database_and_the_source_still_logs_in() {
        let dir = std::env::temp_dir().join(format!("helvyx-dav-secret-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let mut cfg = helvyx_core::config::Config::default();
        cfg.paths.data_dir = dir.clone();
        cfg.database.url = helvyx_core::testdb::url().await;
        let pool = helvyx_core::db::connect(&cfg).await.unwrap();
        let file = || async {
            sqlx::query_scalar::<_, Vec<u8>>(
                "SELECT pg_read_binary_file(pg_relation_filepath('sources'))",
            )
            .fetch_one(&pool)
            .await
            .unwrap()
        };
        let holds = |bytes: &[u8]| bytes.windows(9).any(|w| w == b"OLDSECRET");
        sqlx::query("INSERT INTO sources (id, kind, name, config) VALUES (1, 'caldav', 'A', $1)")
            .bind(r#"{"url":"https://c.ex.ch/","username":"alice","password":"OLDSECRET"}"#)
            .execute(&pool)
            .await
            .unwrap();
        sqlx::query("CHECKPOINT").execute(&pool).await.unwrap();
        assert!(holds(&file().await), "the check below can see it");
        assert_eq!(move_out_of_database(&pool, &dir).await.unwrap(), 1);
        // Other tests open sessions all the time: vacuum again until none protects the old row.
        // A write transaction of any database of this server does, so the wait is long.
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(60);
        loop {
            sqlx::query("CHECKPOINT").execute(&pool).await.unwrap();
            if !holds(&file().await) {
                break;
            }
            assert!(
                std::time::Instant::now() < deadline,
                "a dead row keeps the password"
            );
            tokio::time::sleep(std::time::Duration::from_millis(50)).await;
            sqlx::query("VACUUM FULL sources")
                .execute(&pool)
                .await
                .unwrap();
        }
        assert_eq!(move_out_of_database(&pool, &dir).await.unwrap(), 0);

        let mut source: Source = sqlx::query_as("SELECT * FROM sources WHERE id = 1")
            .fetch_one(&pool)
            .await
            .unwrap();
        assert!(!source.config.contains("OLDSECRET"), "{}", source.config);
        assert!(full_config(&dir, &source).unwrap().contains("OLDSECRET"));
        let mode = |p: &Path| std::fs::metadata(p).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode(&path(&dir, 1)), 0o600);
        assert_eq!(mode(&dir.join("source-secrets")), 0o700);

        // No file: a clear error, not an empty password sent to the server.
        source.id = 2;
        let error = full_config(&dir, &source).unwrap_err().to_string();
        assert!(error.contains("not found"), "{error}");
        pool.close().await;
        let _ = std::fs::remove_dir_all(&dir);
    }
}
