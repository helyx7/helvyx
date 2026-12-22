//! `/healthz` answers for the database too: the update script and the page rely on it (#91).

use axum::body::{Body, to_bytes};
use axum::http::{Request, StatusCode};
use helvyx_core::config::Config;
use helvyx_server::{build_state, router};
use std::time::{Duration, Instant};
use tower::ServiceExt;

async fn healthz(router: &axum::Router) -> (StatusCode, String) {
    let request = Request::get("/healthz").body(Body::empty()).unwrap();
    let answer = router.clone().oneshot(request).await.unwrap();
    let status = answer.status();
    let body = to_bytes(answer.into_body(), 1000).await.unwrap();
    (status, String::from_utf8(body.to_vec()).unwrap())
}

#[tokio::test]
async fn healthz_is_503_while_the_database_cannot_answer() {
    let dir = std::env::temp_dir().join(format!("helvyx-healthz-{}", std::process::id()));
    let mut cfg = Config::default();
    cfg.paths.data_dir = dir.clone();
    cfg.database.url = helvyx_core::testdb::url().await;
    cfg.notifications.desktop = false;
    cfg.notifications.ntfy_topic.clear();
    let state = build_state(cfg).await.unwrap();
    let router = router(state.clone());
    let up = (
        StatusCode::OK,
        r#"{"ok":true,"service":"helvyx"}"#.to_string(),
    );
    let down = (
        StatusCode::SERVICE_UNAVAILABLE,
        r#"{"ok":false,"service":"helvyx"}"#.to_string(),
    );
    assert_eq!(healthz(&router).await, up);

    // Every connection busy: the limit covers the wait for a free one.
    let mut busy = Vec::new();
    for _ in 0..state.pool.options().get_max_connections() {
        busy.push(state.pool.acquire().await.unwrap());
    }
    assert_eq!(busy.len(), 8);
    let start = Instant::now();
    assert_eq!(healthz(&router).await, down);
    assert!(
        start.elapsed() < Duration::from_secs(1),
        "{:?}",
        start.elapsed()
    );
    drop(busy);
    assert_eq!(healthz(&router).await, up);

    state.pool.close().await;
    assert_eq!(healthz(&router).await, down);
    let _ = std::fs::remove_dir_all(dir);
}
