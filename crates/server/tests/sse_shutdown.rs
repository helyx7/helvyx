//! Graceful shutdown must not wait for open SSE (`/api/stream`) connections.

use axum::body::{Body, to_bytes};
use axum::http::{Request, header};
use helvyx_core::{auth, config::Config};
use helvyx_server::{build_state, router};
use serde_json::json;
use std::io::{Read, Write};
use std::time::{Duration, Instant};
use tower::ServiceExt;

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn shutdown_closes_open_sse_streams_quickly() {
    let dir = std::env::temp_dir().join(format!("helvyx-sse-shutdown-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let mut cfg = Config::default();
    cfg.paths.data_dir = dir.join("data");
    cfg.database.url = helvyx_core::testdb::url().await;
    cfg.notifications.desktop = false;
    let state = build_state(cfg).await.unwrap();
    auth::create_user(&state.pool, "u", "test-password-123")
        .await
        .unwrap();
    let app = router(state.clone());

    let login = app
        .clone()
        .oneshot(
            Request::post("/api/login")
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(
                    json!({"username":"u","password":"test-password-123"}).to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    let cookie = login.headers()[header::SET_COOKIE]
        .to_str()
        .unwrap()
        .split(';')
        .next()
        .unwrap()
        .to_string();
    let _ = to_bytes(login.into_body(), usize::MAX).await;

    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let (stop_tx, stop_rx) = tokio::sync::oneshot::channel::<()>();
    let stopper = state.clone();
    let server = tokio::spawn(async move {
        axum::serve(listener, app)
            .with_graceful_shutdown(async move {
                let _ = stop_rx.await;
                stopper.begin_shutdown();
            })
            .await
            .unwrap();
    });

    // Open an SSE stream like a dashboard tab and wait for its headers.
    let client = tokio::task::spawn_blocking(move || {
        let mut s = std::net::TcpStream::connect(addr).unwrap();
        s.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
        write!(s, "GET /api/stream HTTP/1.1\r\nHost: t\r\nCookie: {cookie}\r\nAccept: text/event-stream\r\n\r\n").unwrap();
        let mut head = [0u8; 12];
        s.read_exact(&mut head).unwrap();
        assert_eq!(&head, b"HTTP/1.1 200");
        s
    })
    .await
    .unwrap();

    let started = Instant::now();
    stop_tx.send(()).unwrap();
    tokio::time::timeout(Duration::from_secs(5), server)
        .await
        .expect("graceful shutdown waited for the SSE stream")
        .unwrap();
    assert!(
        started.elapsed() < Duration::from_secs(2),
        "shutdown took {:?}",
        started.elapsed()
    );

    // The client sees the stream end (EOF), not a hang.
    let eof = tokio::task::spawn_blocking(move || {
        let mut client = client;
        let mut rest = Vec::new();
        client.read_to_end(&mut rest).is_ok()
    })
    .await
    .unwrap();
    assert!(eof);
    let _ = std::fs::remove_dir_all(&dir);
}
