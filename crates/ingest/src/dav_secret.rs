//! CalDAV and WebDAV passwords: one private file per source, `<data_dir>/source-secrets/<id>`
//! (folder 700, file 600), never in `sources.config` (#34). `scripts/backup.sh` copies the folder.

use anyhow::{Context, Result};
use helvyx_core::models::Source;
use sqlx::SqlitePool;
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
            .context("dossier des mots de passe")?;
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
        .context("fichier du mot de passe")?;
    file.write_all(password.as_bytes())?;
    file.sync_all()?;
    std::fs::rename(&tmp, &path).context("fichier du mot de passe")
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
    let mut config: serde_json::Value =
        serde_json::from_str(&source.config).context("configuration de la source illisible")?;
    if config["password"].is_null() {
        let password = std::fs::read_to_string(path(data_dir, source.id)).map_err(|_| {
            anyhow::anyhow!(
                "mot de passe de la source introuvable : supprime la source puis ajoute-la de nouveau"
            )
        })?;
        config["password"] = password.into();
    }
    Ok(config.to_string())
}

/// Move the passwords older versions kept in `sources.config` to their files, then
/// rewrite the database so no old page or journal still holds them. Run at startup.
pub async fn move_out_of_database(pool: &SqlitePool, data_dir: &Path) -> Result<usize> {
    let rows: Vec<(i64, String)> = sqlx::query_as(
        "SELECT id, json_extract(config, '$.password') FROM sources
         WHERE kind IN ('caldav', 'webdav') AND json_extract(config, '$.password') IS NOT NULL",
    )
    .fetch_all(pool)
    .await?;
    for (id, password) in &rows {
        store(data_dir, *id, password)?;
        sqlx::query("UPDATE sources SET config = json_remove(config, '$.password') WHERE id = ?")
            .bind(id)
            .execute(pool)
            .await?;
    }
    if !rows.is_empty() {
        sqlx::query("VACUUM").execute(pool).await?;
        sqlx::query("PRAGMA wal_checkpoint(TRUNCATE)")
            .execute(pool)
            .await?;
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
        let pool = helvyx_core::db::connect(&cfg).await.unwrap();
        sqlx::query("INSERT INTO sources (id, kind, name, config) VALUES (1, 'caldav', 'A', ?)")
            .bind(r#"{"url":"https://c.ex.ch/","username":"alice","password":"OLDSECRET"}"#)
            .execute(&pool)
            .await
            .unwrap();
        assert_eq!(move_out_of_database(&pool, &dir).await.unwrap(), 1);
        assert_eq!(move_out_of_database(&pool, &dir).await.unwrap(), 0);

        let mut source: Source = sqlx::query_as("SELECT * FROM sources WHERE id = 1")
            .fetch_one(&pool)
            .await
            .unwrap();
        assert!(!source.config.contains("OLDSECRET"), "{}", source.config);
        assert!(full_config(&dir, &source).unwrap().contains("OLDSECRET"));
        for name in ["helvyx.db", "helvyx.db-wal"] {
            let bytes = std::fs::read(dir.join(name)).unwrap_or_default();
            assert!(!bytes.windows(9).any(|w| w == b"OLDSECRET"), "{name}");
        }
        let mode = |p: &Path| std::fs::metadata(p).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode(&path(&dir, 1)), 0o600);
        assert_eq!(mode(&dir.join("source-secrets")), 0o700);

        // No file: a clear error, not an empty password sent to the server.
        source.id = 2;
        let error = full_config(&dir, &source).unwrap_err().to_string();
        assert!(error.contains("introuvable"), "{error}");
        pool.close().await;
        let _ = std::fs::remove_dir_all(&dir);
    }
}
