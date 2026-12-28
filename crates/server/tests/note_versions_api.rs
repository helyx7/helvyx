//! History of the notes (#181): migration 0015, its trigger, the routes and the cleanup.

use axum::body::{Body, to_bytes};
use axum::http::{Request, StatusCode, header};
use helvyx_core::{auth, config::Config, db::MIGRATOR, testdb, trash};
use helvyx_server::{AppState, build_state, router};
use serde_json::{Value, json};
use sqlx::migrate::Migrator;
use sqlx::{AssertSqlSafe, PgPool};
use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};
use tower::ServiceExt;

static NEXT: AtomicUsize = AtomicUsize::new(0);

struct App {
    router: axum::Router,
    state: AppState,
    /// `Cookie` of the user.
    session: (header::HeaderName, String),
    dir: PathBuf,
}

impl Drop for App {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

impl App {
    async fn new() -> Self {
        let n = NEXT.fetch_add(1, Ordering::Relaxed);
        let dir =
            std::env::temp_dir().join(format!("helvyx-note-versions-{}-{n}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let mut cfg = Config::default();
        cfg.paths.data_dir = dir.join("data");
        cfg.database.url = testdb::url().await;
        cfg.notifications.desktop = false;
        cfg.notifications.ntfy_topic.clear();
        cfg.calendar.token = "test-calendar-token".into();
        let state = build_state(cfg).await.unwrap();
        let user = auth::create_user(&state.pool, "u", "test-password-123")
            .await
            .unwrap();
        let token = auth::create_session(&state.pool, user.id, 1).await.unwrap();
        Self {
            router: router(state.clone()),
            state,
            session: (header::COOKIE, format!("helvyx_session={token}")),
            dir,
        }
    }

    fn pool(&self) -> &PgPool {
        &self.state.pool
    }

    async fn send_as(
        &self,
        who: &(header::HeaderName, String),
        method: &str,
        uri: &str,
        body: Value,
    ) -> (StatusCode, Value) {
        let request = Request::builder()
            .method(method)
            .uri(uri)
            .header(header::CONTENT_TYPE, "application/json")
            .header(&who.0, &who.1)
            .body(Body::from(body.to_string()))
            .unwrap();
        let response = self.router.clone().oneshot(request).await.unwrap();
        let status = response.status();
        let bytes = to_bytes(response.into_body(), usize::MAX).await.unwrap();
        (
            status,
            serde_json::from_slice(&bytes).unwrap_or(Value::Null),
        )
    }

    async fn send(&self, method: &str, uri: &str, body: Value) -> (StatusCode, Value) {
        self.send_as(&self.session, method, uri, body).await
    }

    /// Same, for a request that must succeed.
    async fn ok(&self, method: &str, uri: &str, body: Value) -> Value {
        let (status, answer) = self.send(method, uri, body).await;
        assert_eq!(status, StatusCode::OK, "{method} {uri}: {answer}");
        answer
    }

    async fn note(&self, body: Value) -> (i64, Value) {
        let note = self.ok("POST", "/api/notes", body).await;
        (note["id"].as_i64().unwrap(), note)
    }

    async fn write(&self, id: i64, text: &str) -> Value {
        self.ok(
            "PATCH",
            &format!("/api/notes/{id}"),
            json!({ "body_md": text }),
        )
        .await
    }

    async fn delete(&self, id: i64) {
        self.ok("DELETE", &format!("/api/notes/{id}"), json!(null))
            .await;
    }

    async fn versions(&self, id: i64) -> Vec<Value> {
        let uri = format!("/api/notes/{id}/versions");
        let found = self.ok("GET", &uri, json!(null)).await;
        found.as_array().unwrap().clone()
    }

    async fn deleted(&self) -> Vec<Value> {
        let found = self.ok("GET", "/api/notes/deleted", json!(null)).await;
        found.as_array().unwrap().clone()
    }

    async fn restore(&self, version: &Value) -> (StatusCode, Value) {
        let uri = format!("/api/notes/versions/{}/restore", version["id"]);
        self.send("POST", &uri, json!(null)).await
    }

    /// Texts kept for this note, newest first.
    async fn texts(&self, id: i64) -> Vec<String> {
        sqlx::query_scalar("SELECT body_md FROM note_versions WHERE note_id = $1 ORDER BY id DESC")
            .bind(id)
            .fetch_all(self.pool())
            .await
            .unwrap()
    }

    /// Makes every version older, as if time had passed.
    async fn wait(&self, interval: &str) {
        sqlx::query("UPDATE note_versions SET saved_at = saved_at - $1::interval")
            .bind(interval)
            .execute(self.pool())
            .await
            .unwrap();
    }

    async fn scalar(&self, sql: &str) -> i64 {
        sqlx::query_scalar(AssertSqlSafe(sql))
            .fetch_one(self.pool())
            .await
            .unwrap()
    }
}

#[tokio::test]
async fn quick_saves_make_one_version_with_the_text_before_them() {
    let app = App::new().await;
    let (id, _) = app
        .note(
            json!({"title": "Physics", "body_md": "avant", "tags": ["lab"], "category": "School"}),
        )
        .await;
    for i in 1..=20 {
        app.write(id, &format!("save {i}")).await;
    }
    let versions = app.versions(id).await;
    assert_eq!(versions.len(), 1, "{versions:?}");
    let line = &versions[0];
    assert!(line["saved_at"].as_str().unwrap().ends_with('Z'), "{line}");
    let expected = json!({"id": line["id"], "note_id": id, "title": "Physics",
        "saved_at": line["saved_at"], "deleted": false, "chars": 5});
    assert_eq!(*line, expected);

    let uri = format!("/api/notes/versions/{}", line["id"]);
    let mut full = expected;
    full["body_md"] = json!("avant");
    full["tags"] = json!(r#"["lab"]"#);
    full["category"] = json!("School");
    assert_eq!(app.ok("GET", &uri, json!(null)).await, full);

    // The next writing session makes the next one, newest first.
    app.wait("11 minutes").await;
    app.write(id, "later").await;
    assert_eq!(app.texts(id).await, ["save 20", "avant"]);
    let ids: Vec<i64> = app
        .versions(id)
        .await
        .iter()
        .map(|v| v["id"].as_i64().unwrap())
        .collect();
    assert!(ids[0] > ids[1], "{ids:?}");
}

#[tokio::test]
async fn only_a_change_of_the_content_makes_a_version() {
    let app = App::new().await;
    let event = app.scalar("INSERT INTO events (uid, title, start_at, manual) VALUES ('e', 'E', now(), true) RETURNING id").await;
    let (id, _) = app.note(json!({"title": "A", "body_md": "text"})).await;
    let uri = format!("/api/notes/{id}");
    for patch in [
        json!({"pinned": true}),
        json!({"event_id": event}),
        json!({"title": "A", "body_md": "text", "tags": []}),
    ] {
        app.ok("PATCH", &uri, patch).await;
    }
    assert!(app.versions(id).await.is_empty());
    for (count, patch) in [
        json!({"title": "B"}),
        json!({"body_md": "other"}),
        json!({"tags": ["x"]}),
        json!({"category": "School"}),
    ]
    .into_iter()
    .enumerate()
    {
        app.wait("11 minutes").await;
        app.ok("PATCH", &uri, patch.clone()).await;
        assert_eq!(app.versions(id).await.len(), count + 1, "{patch}");
    }
}

#[tokio::test]
async fn a_deleted_note_comes_back_the_same() {
    let app = App::new().await;
    let event = app.scalar("INSERT INTO events (uid, title, start_at, manual) VALUES ('e', 'E', now(), true) RETURNING id").await;
    let document = app
        .scalar("INSERT INTO documents (title, path, sha256) VALUES ('D', 'p', 's') RETURNING id")
        .await;
    let (id, before) = app
        .note(
            json!({"title": "Chemistry", "body_md": "first", "tags": ["lab", "exam"],
            "category": "School", "pinned": true, "event_id": event, "document_id": document}),
        )
        .await;
    // An edit just before: the deletion still keeps the last text.
    app.write(id, "last").await;
    app.delete(id).await;
    let (other, _) = app.note(json!({"title": "Other", "body_md": "o"})).await;
    app.delete(other).await;

    let deleted = app.deleted().await;
    let titles: Vec<&str> = deleted
        .iter()
        .map(|v| v["title"].as_str().unwrap())
        .collect();
    assert_eq!(titles, ["Other", "Chemistry"]);
    assert_eq!(deleted[1]["deleted"], true);

    let (status, note) = app.restore(&deleted[1]).await;
    assert_eq!(status, StatusCode::OK, "{note}");
    let mut expected = before;
    expected["body_md"] = json!("last");
    // Only these two may differ from before the deletion.
    expected["updated_at"] = note["updated_at"].clone();
    expected["version"] = note["version"].clone();
    assert_eq!(note, expected);
    assert_eq!(app.deleted().await.len(), 1);
    // A new note never takes an id that came back.
    let (new, _) = app.note(json!({"title": "New"})).await;
    assert!(new > other);
}

#[tokio::test]
async fn an_older_version_brings_back_the_pin_and_links_from_the_deletion() {
    let app = App::new().await;
    let event = app.scalar("INSERT INTO events (uid, title, start_at, manual) VALUES ('e', 'E', now(), true) RETURNING id").await;
    let document = app
        .scalar("INSERT INTO documents (title, path, sha256) VALUES ('D', 'p', 's') RETURNING id")
        .await;
    let item = app
        .scalar("INSERT INTO items (external_id, title) VALUES ('i', 'I') RETURNING id")
        .await;
    let linked = (json!(true), json!(event), json!(document), json!(item));
    let bare = (json!(false), json!(null), json!(null), json!(null));
    // Linked after the edit, then the reverse: unlinked after the edit.
    for (before, at_deletion) in [(&bare, &linked), (&linked, &bare)] {
        let (id, _) = app
            .note(json!({"title": "T", "body_md": "one", "tags": ["old"], "category": "School",
                "pinned": before.0, "event_id": before.1, "document_id": before.2, "item_id": before.3}))
            .await;
        let uri = format!("/api/notes/{id}");
        let edit = json!({"title": "U", "body_md": "two", "tags": [], "category": null});
        app.ok("PATCH", &uri, edit).await;
        let links = json!({"pinned": at_deletion.0, "event_id": at_deletion.1, "document_id": at_deletion.2});
        app.ok("PATCH", &uri, links).await;
        // No route changes the item of a note.
        sqlx::query("UPDATE notes SET item_id = $1 WHERE id = $2")
            .bind(at_deletion.3.as_i64())
            .bind(id)
            .execute(app.pool())
            .await
            .unwrap();
        app.delete(id).await;

        let edited = app.versions(id).await.pop().unwrap();
        let (status, note) = app.restore(&edited).await;
        assert_eq!(status, StatusCode::OK, "{note}");
        let got = json!([
            note["pinned"],
            note["event_id"],
            note["document_id"],
            note["item_id"]
        ]);
        assert_eq!(
            got,
            json!([at_deletion.0, at_deletion.1, at_deletion.2, at_deletion.3])
        );
        let text = json!([
            note["title"],
            note["body_md"],
            note["tags"],
            note["category"]
        ]);
        assert_eq!(text, json!(["T", "one", r#"["old"]"#, "School"]));
    }
}

#[tokio::test]
async fn links_to_something_removed_are_dropped() {
    let app = App::new().await;
    let event = "INSERT INTO events (uid, title, start_at, manual) VALUES ('e' || (SELECT count(*) FROM events), 'E', now(), true) RETURNING id";
    let (gone, tombstone) = (app.scalar(event).await, app.scalar(event).await);
    let document = app
        .scalar("INSERT INTO documents (title, path, sha256) VALUES ('D', 'p', 's') RETURNING id")
        .await;
    for linked in [gone, tombstone] {
        let (id, _) = app
            .note(json!({"title": linked.to_string(), "body_md": "text", "event_id": linked, "document_id": document}))
            .await;
        app.delete(id).await;
    }
    sqlx::raw_sql(AssertSqlSafe(format!(
        "DELETE FROM events WHERE id = {gone}; UPDATE events SET purged = true WHERE id = {tombstone};
         DELETE FROM documents"
    )))
    .execute(app.pool())
    .await
    .unwrap();
    for version in app.deleted().await {
        let (status, note) = app.restore(&version).await;
        assert_eq!(status, StatusCode::OK, "{note}");
        assert_eq!(note["body_md"], "text");
        assert_eq!(note["event_id"], json!(null));
        assert_eq!(note["document_id"], json!(null));
    }
}

#[tokio::test]
async fn restoring_a_living_note_keeps_the_text_it_replaces() {
    let app = App::new().await;
    let (id, _) = app
        .note(json!({"title": "T", "body_md": "one", "tags": ["old"], "category": "School"}))
        .await;
    let uri = format!("/api/notes/{id}");
    let open_page = app
        .ok(
            "PATCH",
            &uri,
            json!({"title": "U", "body_md": "two", "tags": ["new"], "category": null, "pinned": true}),
        )
        .await;
    // The version « one » is seconds old: the restore still keeps « two ».
    let version = app.versions(id).await.remove(0);
    let (status, note) = app.restore(&version).await;
    assert_eq!(status, StatusCode::OK, "{note}");
    for (field, value) in [
        ("id", json!(id)),
        ("title", json!("T")),
        ("body_md", json!("one")),
        ("tags", json!(r#"["old"]"#)),
        ("category", json!("School")),
        ("pinned", json!(true)),
    ] {
        assert_eq!(note[field], value, "{field}");
    }
    assert_eq!(app.texts(id).await, ["two", "one"]);

    // A page open on the replaced text cannot write over the restored one.
    let stale = json!({"body_md": "typed", "base_version": open_page["version"]});
    let (status, conflict) = app.send("PATCH", &uri, stale).await;
    assert_eq!(status, StatusCode::CONFLICT);
    assert_eq!(conflict["note"], note);
    let fresh = json!({"body_md": "typed", "base_version": note["version"]});
    app.ok("PATCH", &uri, fresh).await;

    // Restoring what is already there adds nothing.
    let newest = app.versions(id).await.remove(0);
    app.restore(&newest).await;
    let kept = app.texts(id).await;
    app.restore(&newest).await;
    assert_eq!(app.texts(id).await, kept);
}

#[tokio::test]
async fn restores_at_the_same_time_lose_nothing() {
    let app = App::new().await;
    for round in 0..10 {
        let (id, _) = app.note(json!({"title": "T", "body_md": "one"})).await;
        app.write(id, "two").await;
        app.wait("11 minutes").await;
        app.write(id, "three").await;
        if round % 2 == 0 {
            app.delete(id).await;
        }
        let versions = app.versions(id).await;
        let (two, one) = (&versions[versions.len() - 2], &versions[versions.len() - 1]);
        let (a, b) = tokio::join!(app.restore(one), app.restore(two));
        assert_eq!((a.0, b.0), (StatusCode::OK, StatusCode::OK), "{a:?} {b:?}");
        let mut texts = app.texts(id).await;
        texts.sort();
        texts.dedup();
        assert_eq!(texts, ["one", "three", "two"]);
        let now: String = sqlx::query_scalar("SELECT body_md FROM notes WHERE id = $1")
            .bind(id)
            .fetch_one(app.pool())
            .await
            .unwrap();
        assert!(["one", "two"].contains(&now.as_str()), "{now}");
    }
}

#[tokio::test]
async fn a_text_saved_during_a_restore_is_kept() {
    let app = App::new().await;
    let (id, _) = app.note(json!({"title": "T", "body_md": "one"})).await;
    app.write(id, "two").await;
    let version = app.versions(id).await.remove(0);
    let save = format!("UPDATE notes SET body_md = 'typed meanwhile' WHERE id = {id}");
    let (status, note) = testdb::save_during(app.pool(), &save, app.restore(&version)).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(note["body_md"], "one");
    assert_eq!(app.texts(id).await, ["typed meanwhile", "one"]);
}

/// Restores a version that the next cleanup removes, edits at once, then cleans up.
/// `drop_newest`: the user also deletes the version that the restore made; an older one must not hold back the next.
async fn restored_text_survives(fill: &str, was_deleted: bool, drop_newest: bool) -> bool {
    let app = App::new().await;
    let (id, _) = app.note(json!({"title": "T", "body_md": "precious"})).await;
    app.write(id, "two").await;
    sqlx::raw_sql(AssertSqlSafe(fill))
        .execute(app.pool())
        .await
        .unwrap();
    let oldest = app.versions(id).await.pop().unwrap();
    if was_deleted {
        app.delete(id).await;
    }
    let (status, note) = app.restore(&oldest).await;
    assert_eq!(
        (status, &note["body_md"]),
        (StatusCode::OK, &json!("precious"))
    );
    if drop_newest {
        let newest = app.versions(id).await.remove(0);
        let uri = format!("/api/notes/versions/{}", newest["id"]);
        app.ok("DELETE", &uri, json!(null)).await;
    }
    for text in ["edited", "edited again"] {
        app.write(id, text).await;
    }
    sqlx::query("UPDATE note_versions SET saved_at = saved_at - interval '2 days' WHERE id = $1")
        .bind(oldest["id"].as_i64())
        .execute(app.pool())
        .await
        .unwrap();
    helvyx_ingest::scheduler::cleanup_pass(&app.state.engine).await;
    let left = format!(
        "SELECT count(*) FROM note_versions WHERE id = {}",
        oldest["id"]
    );
    assert_eq!(app.scalar(&left).await, 0, "the restored version is gone");
    let texts = app.texts(id).await;
    // The rule of 10 minutes holds again after the first edit.
    assert!(!texts.contains(&"edited".to_string()), "{texts:?}");
    texts[0] == "precious"
}

async fn assert_restored_text_survives(fill: &str) {
    let mut lost = Vec::new();
    for case in [(false, false), (false, true), (true, false), (true, true)] {
        if !restored_text_survives(fill, case.0, case.1).await {
            lost.push(case);
        }
    }
    assert!(lost.is_empty(), "lost (was_deleted, drop_newest): {lost:?}");
}

#[tokio::test]
async fn a_restored_text_survives_the_limit_of_versions() {
    let fill = "INSERT INTO note_versions (note_id, title, body_md, tags, category, pinned, created_at)
                SELECT id, title, i::text, tags, category, pinned, created_at FROM notes, generate_series(1, 51) i";
    assert_restored_text_survives(fill).await;
}

#[tokio::test]
async fn a_restored_text_survives_the_limit_of_days() {
    let fill = "UPDATE note_versions SET saved_at = now() - interval '179 days';
                INSERT INTO note_versions (note_id, title, body_md, tags, category, pinned, created_at)
                SELECT id, title, 'recent', tags, category, pinned, created_at FROM notes";
    assert_restored_text_survives(fill).await;
}

#[tokio::test]
async fn delete_for_ever_leaves_no_row_with_the_text() {
    let app = App::new().await;
    // Every column of both tables, as text.
    let left = "SELECT count(*) FROM (SELECT to_jsonb(n)::text AS line FROM notes n
                UNION ALL SELECT to_jsonb(v)::text FROM note_versions v) t WHERE line LIKE '%secret%'";
    let (kept, _) = app.note(json!({"title": "Kept", "body_md": "a"})).await;
    app.write(kept, "b").await;

    // A deleted note.
    let (id, _) = app
        .note(json!({"title": "secret", "body_md": "secret 1"}))
        .await;
    app.write(id, "secret 2").await;
    app.delete(id).await;
    let version = app.deleted().await.remove(0);
    assert_eq!(app.scalar(left).await, 2);
    let all = format!("/api/notes/{id}/versions");
    app.ok("DELETE", &all, json!(null)).await;
    assert_eq!(app.scalar(left).await, 0);
    assert!(app.deleted().await.is_empty());
    assert_eq!(app.restore(&version).await.0, StatusCode::NOT_FOUND);

    // A living note, with an edit not committed yet: its version goes too.
    let (id, _) = app.note(json!({"title": "T", "body_md": "secret 3"})).await;
    let all = format!("/api/notes/{id}/versions");
    let edit = format!("UPDATE notes SET body_md = 'clean' WHERE id = {id}");
    testdb::save_during(app.pool(), &edit, app.ok("DELETE", &all, json!(null))).await;
    assert_eq!(app.scalar(left).await, 0);

    // One version only.
    app.wait("11 minutes").await;
    app.write(kept, "c").await;
    let newest = app.versions(kept).await.remove(0);
    let one = format!("/api/notes/versions/{}", newest["id"]);
    app.ok("DELETE", &one, json!(null)).await;
    assert_eq!(app.texts(kept).await, ["a"]);
    for method in ["GET", "DELETE"] {
        let (status, _) = app.send(method, &one, json!(null)).await;
        assert_eq!(status, StatusCode::NOT_FOUND, "{method}");
    }
}

#[tokio::test]
async fn the_cleanup_pass_applies_both_limits() {
    let app = App::new().await;
    let insert = "INSERT INTO note_versions (note_id, title, body_md, tags, category, pinned, created_at, saved_at)
                  SELECT $1, 'T', i::text, '[]', '', false, now(), now() - $2::interval FROM generate_series(1, $3) i";
    // Note 1: too many. Note 2: one too old, one a day younger than the limit.
    let day = trash::NOTE_VERSION_DAYS;
    let max = trash::NOTE_VERSIONS_MAX;
    assert_eq!((day, max), (180, 50), "docs/domain/trash.md says so");
    for (note, age, count) in [
        (1_i64, "1 day".to_string(), max + 5),
        (2, format!("{} days", day + 1), 1),
        (2, format!("{} days", day - 1), 1),
    ] {
        sqlx::query(insert)
            .bind(note)
            .bind(age)
            .bind(count)
            .execute(app.pool())
            .await
            .unwrap();
    }
    helvyx_ingest::scheduler::cleanup_pass(&app.state.engine).await;
    let texts = app.texts(1).await;
    assert_eq!(texts.len(), 50);
    assert_eq!((texts[0].as_str(), texts[49].as_str()), ("55", "6"));
    assert_eq!(app.texts(2).await.len(), 1);
    let left = "SELECT count(*) FROM note_versions WHERE saved_at < now() - interval '180 days'";
    assert_eq!(app.scalar(left).await, 0);
}

#[tokio::test]
async fn the_agent_token_reads_the_history_but_never_changes_it() {
    let app = App::new().await;
    let (id, _) = app.note(json!({"title": "T", "body_md": "one"})).await;
    app.write(id, "two").await;
    let version = app.versions(id).await[0]["id"].clone();
    let token = auth::create_agent_token(app.pool()).await.unwrap();
    let agent = (header::AUTHORIZATION, format!("Bearer {token}"));
    let nobody = (header::AUTHORIZATION, "Bearer wrong".to_string());
    let (all, one) = (
        format!("/api/notes/{id}/versions"),
        format!("/api/notes/versions/{version}"),
    );
    for (method, uri, expected) in [
        ("GET", all.clone(), StatusCode::OK),
        ("GET", one.clone(), StatusCode::OK),
        ("GET", "/api/notes/deleted".into(), StatusCode::OK),
        ("POST", format!("{one}/restore"), StatusCode::FORBIDDEN),
        ("DELETE", one, StatusCode::FORBIDDEN),
        ("DELETE", all, StatusCode::FORBIDDEN),
    ] {
        let (status, _) = app.send_as(&agent, method, &uri, json!(null)).await;
        assert_eq!(status, expected, "{method} {uri}");
        let (status, _) = app.send_as(&nobody, method, &uri, json!(null)).await;
        assert_eq!(status, StatusCode::UNAUTHORIZED, "{method} {uri}");
    }
    assert_eq!(app.texts(id).await, ["one"]);
}

#[tokio::test]
async fn the_migration_keeps_the_notes_identical() {
    let pool = PgPool::connect(&testdb::url().await).await.unwrap();
    let before_0015 = Migrator {
        migrations: MIGRATOR
            .iter()
            .filter(|m| m.version < 15)
            .cloned()
            .collect(),
        ..Migrator::DEFAULT
    };
    before_0015.run(&pool).await.unwrap();
    sqlx::raw_sql(
        r#"INSERT INTO events (uid, title, start_at) VALUES ('e', 'E', now());
           INSERT INTO notes (title, body_md, tags, pinned, category, event_id) VALUES
               ('Étude', 'Texte **gras**', '["cours"]', true, 'École', (SELECT id FROM events)),
               ('Vide', '', '[]', false, '', NULL),
               ('Long', repeat('mot ', 5000), '["a", "b"]', false, '', NULL);"#,
    )
    .execute(&pool)
    .await
    .unwrap();
    let all = async || -> Vec<String> {
        sqlx::query_scalar("SELECT to_jsonb(n)::text FROM notes n ORDER BY id")
            .fetch_all(&pool)
            .await
            .unwrap()
    };
    let before = all().await;
    assert_eq!(before.len(), 3);
    MIGRATOR.run(&pool).await.unwrap();
    assert_eq!(all().await, before);
    let versions: i64 = sqlx::query_scalar("SELECT count(*) FROM note_versions")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(versions, 0);
}
