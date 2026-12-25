//! A change made by another process (the CLI) refreshes the open pages (#133).

use helvyx_core::{config::Config, db};
use helvyx_server::{build_state, listen_for_refresh};
use sqlx::PgPool;
use std::time::Duration;
use tokio::sync::broadcast::Receiver;
use tokio::time::timeout;

/// Removed at the end of the test, also when it panics.
struct TempDir(std::path::PathBuf);

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

async fn refreshed(rx: &mut Receiver<String>, limit: u64, why: &str) {
    let message = timeout(Duration::from_secs(limit), rx.recv()).await;
    assert_eq!(message.expect(why).unwrap(), "refresh", "{why}");
}

#[tokio::test]
async fn a_notification_from_another_process_refreshes_the_pages() {
    let dir =
        TempDir(std::env::temp_dir().join(format!("helvyx-pg-listen-{}", std::process::id())));
    let mut cfg = Config::default();
    cfg.paths.data_dir = dir.0.clone();
    cfg.database.url = helvyx_core::testdb::url().await;
    cfg.notifications.desktop = false;
    cfg.notifications.ntfy_topic.clear();
    let cli = PgPool::connect(&cfg.database.url).await.unwrap();
    let state = build_state(cfg).await.unwrap();
    let mut rx = state.tx.subscribe();
    let task = tokio::spawn(listen_for_refresh(state.clone()));

    refreshed(&mut rx, 10, "sent once the listener is ready").await;
    // Nothing more comes by itself: the next refresh is the notification.
    let quiet = timeout(Duration::from_millis(300), rx.recv()).await;
    assert!(quiet.is_err(), "refresh without a notification");
    db::notify_refresh(&cli).await;
    refreshed(&mut rx, 2, "notification").await;

    // A lost connection: what was missed is unknown, so the pages refresh, then it listens again.
    let killed: Vec<bool> = sqlx::query_scalar(
        "SELECT pg_terminate_backend(pid) FROM pg_stat_activity
         WHERE datname = current_database() AND query LIKE 'LISTEN %'",
    )
    .fetch_all(&cli)
    .await
    .unwrap();
    assert_eq!(killed, [true]);
    refreshed(&mut rx, 10, "reconnection").await;
    db::notify_refresh(&cli).await;
    refreshed(&mut rx, 2, "notification after the reconnection").await;

    state.begin_shutdown();
    timeout(Duration::from_secs(2), task)
        .await
        .expect("the listener did not stop")
        .unwrap();
}
