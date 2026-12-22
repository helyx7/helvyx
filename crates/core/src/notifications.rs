//! Notification persistence shared by the worker, the API and the CLI:
//! runtime settings stored in the `settings` table and the single-use tokens
//! behind ntfy action buttons.

use crate::config::{NotificationSettings, NotificationsConfig};
use crate::db;
use anyhow::Result;
use chrono::{Duration, Utc};
use sha2::{Digest, Sha256};
use sqlx::PgPool;

/// Effective settings: `config.toml` defaults overlaid by the saved runtime
/// settings. A corrupt or invalid saved value is ignored (and logged).
pub async fn load_settings(
    pool: &PgPool,
    cfg: &NotificationsConfig,
) -> Result<NotificationSettings> {
    let defaults = NotificationSettings::from_config(cfg);
    let Some(raw) = db::get_setting(pool, NotificationSettings::KEY).await? else {
        return Ok(defaults);
    };
    match serde_json::from_str::<NotificationSettings>(&raw) {
        Ok(saved) if saved.validate().is_ok() => Ok(saved),
        _ => {
            tracing::warn!("ignoring invalid saved notification settings");
            Ok(defaults)
        }
    }
}

pub async fn save_settings(pool: &PgPool, settings: &NotificationSettings) -> Result<()> {
    db::set_setting(
        pool,
        NotificationSettings::KEY,
        &serde_json::to_string(settings)?,
    )
    .await
}

/// Actions a push button may perform on a task.
pub const ACTION_COMPLETE: &str = "complete";
/// Legacy "Reporter d'un jour" (tokens already sent stay valid 7 days).
pub const ACTION_POSTPONE: &str = "postpone_day";
pub const ACTION_SNOOZE_HOUR: &str = "snooze_1h";
pub const ACTION_SNOOZE_TOMORROW: &str = "snooze_tomorrow";

/// How long an action button stays usable.
pub const ACTION_TTL_DAYS: i64 = 7;

fn hash_token(token: &str) -> String {
    hex::encode(Sha256::digest(token.as_bytes()))
}

/// Create a single-use action token for `task_id`. Only its hash is stored.
pub async fn create_action_token(pool: &PgPool, task_id: i64, action: &str) -> Result<String> {
    let token = crate::config::random_hex(24);
    let expires = Utc::now() + Duration::days(ACTION_TTL_DAYS);
    sqlx::query(
        "INSERT INTO notification_actions (token_hash, task_id, action, expires_at)
         VALUES ($1, $2, $3, $4)",
    )
    .bind(hash_token(&token))
    .bind(task_id)
    .bind(action)
    .bind(expires)
    .execute(pool)
    .await?;
    Ok(token)
}

/// Consume a token: returns `(task_id, action)` once, then never again.
///
/// Using any button of a task also burns the task's other buttons, so
/// "Terminer" then "Reporter" from an older push cannot undo each other.
pub async fn redeem_action_token(pool: &PgPool, token: &str) -> Result<Option<(i64, String)>> {
    let token = token.trim();
    if token.len() != 48 || !token.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Ok(None);
    }
    let now = Utc::now();
    // One transaction holding the task's row: two buttons of the same task pressed at
    // once cannot both succeed (the second waits here, then finds its token burned).
    let mut tx = pool.begin().await?;
    sqlx::query(
        "SELECT 1 FROM tasks
         WHERE id = (SELECT task_id FROM notification_actions WHERE token_hash = $1) FOR UPDATE",
    )
    .bind(hash_token(token))
    .execute(&mut *tx)
    .await?;
    let row: Option<(i64, String)> = sqlx::query_as(
        "UPDATE notification_actions SET used_at = $1
         WHERE token_hash = $2 AND used_at IS NULL AND expires_at > $3
         RETURNING task_id, action",
    )
    .bind(now)
    .bind(hash_token(token))
    .bind(now)
    .fetch_optional(&mut *tx)
    .await?;
    if let Some((task_id, _)) = &row {
        sqlx::query(
            "UPDATE notification_actions SET used_at = $1 WHERE task_id = $2 AND used_at IS NULL",
        )
        .bind(now)
        .bind(task_id)
        .execute(&mut *tx)
        .await?;
    }
    tx.commit().await?;
    Ok(row)
}

/// Crash recovery, run once at startup: a row left in `sending` without
/// `sent_at` was claimed but the process stopped before the result was saved.
/// It may or may not have reached the phone, so it is marked `failed` and
/// never re-sent automatically (no double push).
pub async fn fail_interrupted_sends(pool: &PgPool) -> Result<u64> {
    let done = sqlx::query(
        "UPDATE notifications SET status = 'failed', error = 'interrompu avant envoi'
         WHERE status = 'sending' AND sent_at IS NULL",
    )
    .execute(pool)
    .await?;
    Ok(done.rows_affected())
}

/// Drop expired or used tokens older than the TTL.
pub async fn prune_action_tokens(pool: &PgPool) -> Result<u64> {
    let cutoff = Utc::now() - Duration::days(ACTION_TTL_DAYS);
    let done = sqlx::query(
        "DELETE FROM notification_actions
         WHERE expires_at < $1 OR (used_at IS NOT NULL AND used_at < $2)",
    )
    .bind(Utc::now())
    .bind(cutoff)
    .execute(pool)
    .await?;
    Ok(done.rows_affected())
}

#[cfg(test)]
mod tests {
    use super::*;

    async fn pool() -> PgPool {
        let pool = crate::testdb::pool().await;
        sqlx::query("INSERT INTO tasks (id, title) VALUES (1, 'T')")
            .execute(&pool)
            .await
            .unwrap();
        pool
    }

    #[tokio::test]
    async fn action_token_is_single_use_and_burns_siblings() {
        let pool = pool().await;
        let done = create_action_token(&pool, 1, ACTION_COMPLETE)
            .await
            .unwrap();
        let later = create_action_token(&pool, 1, ACTION_POSTPONE)
            .await
            .unwrap();
        assert_eq!(
            redeem_action_token(&pool, &done).await.unwrap(),
            Some((1, ACTION_COMPLETE.to_string()))
        );
        assert_eq!(redeem_action_token(&pool, &done).await.unwrap(), None);
        assert_eq!(redeem_action_token(&pool, &later).await.unwrap(), None);
        assert_eq!(redeem_action_token(&pool, "nope").await.unwrap(), None);
    }

    #[tokio::test]
    async fn concurrent_buttons_of_one_task_redeem_only_once() {
        let pool = pool().await;
        for _ in 0..20 {
            let done = create_action_token(&pool, 1, ACTION_COMPLETE)
                .await
                .unwrap();
            let later = create_action_token(&pool, 1, ACTION_POSTPONE)
                .await
                .unwrap();
            let (a, b) = tokio::join!(
                redeem_action_token(&pool, &done),
                redeem_action_token(&pool, &later)
            );
            let wins = [a.unwrap(), b.unwrap()]
                .iter()
                .filter(|r| r.is_some())
                .count();
            assert_eq!(wins, 1);
        }
    }

    #[tokio::test]
    async fn interrupted_sends_are_marked_failed_not_resent() {
        let pool = pool().await;
        sqlx::query(
            "INSERT INTO notifications (title, status, dedupe_key) VALUES
             ('claimed', 'sending', 'k1'), ('waiting', 'pending', 'k2'), ('done', 'sent', 'k3')",
        )
        .execute(&pool)
        .await
        .unwrap();
        assert_eq!(fail_interrupted_sends(&pool).await.unwrap(), 1);
        let rows: Vec<(String, String, Option<String>)> =
            sqlx::query_as("SELECT title, status, error FROM notifications ORDER BY id")
                .fetch_all(&pool)
                .await
                .unwrap();
        assert_eq!(
            rows[0],
            (
                "claimed".into(),
                "failed".into(),
                Some("interrompu avant envoi".into())
            )
        );
        assert_eq!(rows[1].1, "pending");
        assert_eq!(rows[2].1, "sent");
        assert_eq!(fail_interrupted_sends(&pool).await.unwrap(), 0);
    }

    #[tokio::test]
    async fn expired_token_is_refused() {
        let pool = pool().await;
        let token = create_action_token(&pool, 1, ACTION_COMPLETE)
            .await
            .unwrap();
        sqlx::query("UPDATE notification_actions SET expires_at = '2000-01-01T00:00:00Z'")
            .execute(&pool)
            .await
            .unwrap();
        assert_eq!(redeem_action_token(&pool, &token).await.unwrap(), None);
        assert_eq!(prune_action_tokens(&pool).await.unwrap(), 1);
    }

    #[tokio::test]
    async fn saved_settings_override_config() {
        let pool = pool().await;
        let cfg = NotificationsConfig::default();
        let mut s = load_settings(&pool, &cfg).await.unwrap();
        assert_eq!(s.digest_time, "07:30");
        s.digest_time = "06:00".into();
        save_settings(&pool, &s).await.unwrap();
        assert_eq!(
            load_settings(&pool, &cfg).await.unwrap().digest_time,
            "06:00"
        );
    }
}
