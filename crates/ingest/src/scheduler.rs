//! Automatic sync loop. Reads the schedule from the database every tick, so
//! a change made in the UI applies within [`TICK`] without a restart.

use crate::Engine;
use chrono::Utc;
use chrono_tz::Tz;
use helvyx_core::lang::tr;
use helvyx_core::schedule;
use std::sync::Arc;

const TICK: std::time::Duration = std::time::Duration::from_secs(30);
/// How often the health report is checked for problems that last (#28).
const HEALTH_EVERY: std::time::Duration = std::time::Duration::from_secs(5 * 60);
/// How often the retention rules run.
const CLEANUP_EVERY: std::time::Duration = std::time::Duration::from_secs(5 * 60);

/// Run forever. `run_on_start` syncs once shortly after boot.
pub async fn run(engine: Arc<Engine>, run_on_start: bool) {
    let tz: Tz = engine
        .cfg
        .calendar
        .timezone
        .parse()
        .unwrap_or(chrono_tz::Europe::Zurich);
    if run_on_start {
        tokio::time::sleep(std::time::Duration::from_secs(10)).await;
        full_sync(&engine).await;
    }
    let mut tick = tokio::time::interval(TICK);
    tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
    let mut last_health: Option<std::time::Instant> = None;
    let mut last_cleanup: Option<std::time::Instant> = None;
    loop {
        tick.tick().await;
        match schedule::status(&engine.pool, &engine.cfg.sync, tz).await {
            Ok((_, _, next)) if Utc::now() >= next => full_sync(&engine).await,
            Ok(_) => {}
            Err(e) => tracing::warn!("sync schedule: {e}"),
        }
        if last_health.is_none_or(|at| at.elapsed() >= HEALTH_EVERY) {
            last_health = Some(std::time::Instant::now());
            health_alerts(&engine).await;
        }
        if last_cleanup.is_none_or(|at| at.elapsed() >= CLEANUP_EVERY) {
            last_cleanup = Some(std::time::Instant::now());
            cleanup_pass(&engine).await;
        }
    }
}

/// Queue the ntfy alert for error problems that last; the notification worker sends it.
async fn health_alerts(engine: &Engine) {
    let now = Utc::now();
    let report = engine.health_report().await;
    if let Err(e) = crate::reminders::enqueue_health_alerts(
        &engine.pool,
        &engine.cfg.server.base_url,
        &report.problems,
        now,
    )
    .await
    {
        tracing::warn!("health alerts: {e}");
    }
}

/// Retention rules (#22, #23, #54): trash past its days is deleted for good,
/// undecided past events are archived. Both use the saved cleanup settings.
/// Sessions past their date and old versions of the notes are deleted too.
pub async fn cleanup_pass(engine: &Engine) {
    let now = Utc::now();
    if let Err(e) = helvyx_core::auth::purge_expired_sessions(&engine.pool).await {
        tracing::warn!("expired sessions purge failed: {e}");
    }
    if let Err(e) = helvyx_core::trash::purge_note_versions(&engine.pool).await {
        tracing::warn!("note versions purge failed: {e}");
    }
    let settings = match helvyx_core::cleanup::load(&engine.pool, &engine.cfg.cleanup).await {
        Ok(s) => s,
        Err(e) => {
            tracing::warn!("cleanup settings: {e}");
            return;
        }
    };
    if let Err(e) = helvyx_core::trash::purge_expired_after(&engine.pool, settings.trash_days).await
    {
        tracing::warn!("trash purge failed: {e}");
    }
    match helvyx_core::trash::archive_past_events(&engine.pool, now, settings.past_event_days).await
    {
        Ok(0) => {}
        Ok(n) => tracing::info!(
            "{}",
            tr!(
                "past events archived: {n}",
                "{n} événement(s) passé(s) archivé(s)"
            )
        ),
        Err(e) => tracing::warn!("archive past events failed: {e}"),
    }
    match helvyx_core::inbox::archive_read(&engine.pool, now, settings.read_item_days).await {
        Ok(0) => {}
        Ok(n) => tracing::info!(
            "{}",
            tr!(
                "read items archived: {n}",
                "{n} élément(s) lu(s) archivé(s)"
            )
        ),
        Err(e) => tracing::warn!("archive read items failed: {e}"),
    }
}

/// Sync every enabled source and remember when it started (a slow or failing
/// run is not retried in a tight loop).
pub async fn full_sync(engine: &Engine) {
    let started = Utc::now();
    if let Err(e) = schedule::mark_full_sync(&engine.pool, started).await {
        tracing::warn!("cannot record sync time: {e}");
    }
    let results = engine.sync_all().await;
    let errors = results.iter().filter(|(_, o)| o.error.is_some()).count();
    tracing::info!(
        "scheduled sync: {} source(s), {errors} error(s)",
        results.len()
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn cleanup_deletes_expired_sessions_and_keeps_the_others() {
        let pool = helvyx_core::testdb::pool().await;
        let user = helvyx_core::auth::create_user(&pool, "ana", "test-password")
            .await
            .unwrap();
        helvyx_core::auth::create_session(&pool, user.id, 1)
            .await
            .unwrap();
        sqlx::query("UPDATE sessions SET expires_at = now()")
            .execute(&pool)
            .await
            .unwrap();
        let open = helvyx_core::auth::create_session(&pool, user.id, 1)
            .await
            .unwrap();
        let cfg = helvyx_core::config::Config::default();
        let notifier = helvyx_notify::Notifier::new(cfg.notifications.clone());
        let (tx, _) = tokio::sync::broadcast::channel(4);
        cleanup_pass(&Engine::new(cfg.into(), pool.clone(), notifier, tx)).await;
        let left: i64 = sqlx::query_scalar("SELECT count(*) FROM sessions")
            .fetch_one(&pool)
            .await
            .unwrap();
        assert_eq!(left, 1);
        assert!(
            helvyx_core::auth::user_for_session(&pool, &open)
                .await
                .unwrap()
                .is_some()
        );
    }
}
