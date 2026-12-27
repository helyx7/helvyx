use axum::body::{Body, to_bytes};
use axum::http::{Request, Response, header};
use helvyx_core::config::Config;
use helvyx_server::{build_state, router};
use serde_json::{Value, json};
use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};
use tower::ServiceExt;

static NEXT: AtomicUsize = AtomicUsize::new(0);

struct TestDir(PathBuf);

impl TestDir {
    fn new() -> Self {
        let n = NEXT.fetch_add(1, Ordering::Relaxed);
        let path =
            std::env::temp_dir().join(format!("helvyx-assetlinks-{}-{n}", std::process::id()));
        std::fs::create_dir_all(&path).unwrap();
        Self(path)
    }
}

impl Drop for TestDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

const FINGERPRINT: &str = "AA:BB:AA:BB:AA:BB:AA:BB:AA:BB:AA:BB:AA:BB:AA:BB:AA:BB:AA:BB:AA:BB:AA:BB:AA:BB:AA:BB:AA:BB:AA:BB";

async fn get_public(cfg: Config, uri: &str) -> Response<Body> {
    let temp = TestDir::new();
    let mut cfg = cfg;
    cfg.paths.data_dir = temp.0.join("data");
    cfg.database.url = helvyx_core::testdb::url().await;
    cfg.notifications.desktop = false;
    cfg.notifications.ntfy_topic.clear();
    let state = build_state(cfg).await.unwrap();
    let app = router(state);
    app.oneshot(Request::builder().uri(uri).body(Body::empty()).unwrap())
        .await
        .unwrap()
}

async fn body_json(r: Response<Body>) -> Value {
    serde_json::from_slice(&to_bytes(r.into_body(), usize::MAX).await.unwrap()).unwrap()
}

#[tokio::test]
async fn assetlinks_is_empty_array_when_unset() {
    let r = get_public(Config::default(), "/.well-known/assetlinks.json").await;
    assert_eq!(r.status(), 200);
    assert_eq!(r.headers()[header::CONTENT_TYPE], "application/json");
    assert_eq!(body_json(r).await, json!([]));
}

#[tokio::test]
async fn assetlinks_lists_package_and_fingerprint_when_set() {
    let mut cfg = Config::default();
    cfg.android.package_name = "ch.helvyx.app".into();
    cfg.android.sha256_cert_fingerprints = vec![FINGERPRINT.into()];
    let r = get_public(cfg, "/.well-known/assetlinks.json").await;
    assert_eq!(r.status(), 200);
    assert_eq!(
        body_json(r).await,
        json!([{
            "relation": ["delegate_permission/common.handle_all_urls"],
            "target": {
                "namespace": "android_app",
                "package_name": "ch.helvyx.app",
                "sha256_cert_fingerprints": [FINGERPRINT],
            }
        }])
    );
}

#[tokio::test]
async fn assetlinks_drops_malformed_fingerprints() {
    let mut cfg = Config::default();
    cfg.android.package_name = "ch.helvyx.app".into();
    cfg.android.sha256_cert_fingerprints = vec!["AA:BB:CC".into(), "not a fingerprint".into()];
    let r = get_public(cfg, "/.well-known/assetlinks.json").await;
    assert_eq!(body_json(r).await, json!([]));
}

#[tokio::test]
async fn assetlinks_needs_a_package_name() {
    let mut cfg = Config::default();
    cfg.android.sha256_cert_fingerprints = vec![FINGERPRINT.into()];
    let r = get_public(cfg, "/.well-known/assetlinks.json").await;
    assert_eq!(body_json(r).await, json!([]));
}

#[tokio::test]
async fn manifest_declares_a_stable_id() {
    let r = get_public(Config::default(), "/manifest.webmanifest").await;
    let english = body_json(r).await;
    let r = get_public(Config::default(), "/manifest.webmanifest?lang=fr").await;
    let french = body_json(r).await;
    assert_eq!(
        (&english["lang"], &french["lang"]),
        (&json!("en"), &json!("fr"))
    );
    // One installed app, whatever the language.
    for key in ["id", "name", "start_url", "scope", "icons"] {
        assert_eq!(english[key], french[key], "{key}");
    }
    assert_eq!(english["id"], "/");
}
