mod app_js;
mod documents_view;
mod enrichment;
mod events;
mod highlight;
mod inbox;
mod notes;
mod quick_add;
mod search;
mod setup;
mod style_files;
mod tasks;
mod trash;

use axum::body::Body;
use axum::extract::{Extension, FromRequestParts, Path, Query, Request, State};
use axum::http::request::Parts;
use axum::http::{HeaderMap, StatusCode, header};
use axum::middleware::{self, Next};
use axum::response::sse::{Event as SseEvent, KeepAlive, Sse};
use axum::response::{IntoResponse, Response};
use axum::routing::{delete, get, patch, post, put};
use axum::{Json, Router};
use chrono::{DateTime, Duration, SubsecRound, Utc};
use futures::StreamExt;
use helvyx_core::auth;
use helvyx_core::config::Config;
use helvyx_core::config::NotificationSettingsPatch;
use helvyx_core::db;
use helvyx_core::lang::tr;
use helvyx_core::models::{
    Annotation, Category, CountRow, Dashboard, DayRow, Document, Event, Item, Note, Notification,
    Source, SyncRun, Task, Totals, User,
};
use helvyx_core::notifications;
use helvyx_core::schedule;
use helvyx_core::stamp::Stamp;
use helvyx_core::task::{
    Snooze, TaskAction, TaskRefusal, TaskStatus, UnknownSnooze, postponed_due, transition,
};
use helvyx_ingest::Engine;
use helvyx_ingest::manage::{self, SourceError, SourceInput, SourceView};
use helvyx_ingest::sources::caldav_discovery::Calendar;
use helvyx_notify::Notifier;
use serde::Deserialize;
use serde_json::{Value, json};
use sqlx::postgres::{PgListener, PgPoolOptions};
use sqlx::{AssertSqlSafe, PgPool};
use std::collections::HashMap;
use std::convert::Infallible;
use std::sync::{Arc, Mutex};
use tokio::sync::{broadcast, watch};
use tokio_stream::wrappers::BroadcastStream;
use tower_http::trace::TraceLayer;

#[derive(Clone)]
pub struct AppState {
    pub cfg: Arc<Config>,
    pub pool: PgPool,
    pub tx: broadcast::Sender<String>,
    pub notifier: Notifier,
    pub engine: Arc<Engine>,
    /// Limits the public `POST /api/notifications/action` route.
    pub action_limiter: Arc<RateLimiter>,
    /// Limits the failed attempts on `POST /api/login`.
    pub login_limiter: Arc<RateLimiter>,
    /// Set to true on shutdown. SSE streams end on it, so graceful shutdown
    /// does not wait for open `/api/stream` connections (they never end).
    pub shutdown: Arc<watch::Sender<bool>>,
    pub enrichment: Arc<enrichment::Enrichment>,
}

impl AppState {
    /// End every open SSE stream. Call it when the shutdown signal arrives,
    /// before (or while) axum's graceful shutdown waits for connections.
    pub fn begin_shutdown(&self) {
        self.shutdown.send_replace(true);
    }
}

/// Small in-memory fixed-window limiter (no extra dependency). It is global,
/// not per IP: behind `tailscale serve` or Caddy every request comes from
/// 127.0.0.1, so a per-IP limit would need trusted proxy headers.
pub struct RateLimiter {
    max: u32,
    window: std::time::Duration,
    state: Mutex<(std::time::Instant, u32)>,
}

impl RateLimiter {
    pub fn new(max: u32, window: std::time::Duration) -> Self {
        Self {
            max,
            window,
            state: Mutex::new((std::time::Instant::now(), 0)),
        }
    }

    /// Count one request; false once `max` requests were seen in the window.
    pub fn allow(&self) -> bool {
        let Ok(mut s) = self.state.lock() else {
            return false;
        };
        let now = std::time::Instant::now();
        if now.duration_since(s.0) >= self.window {
            *s = (now, 0);
        }
        if s.1 >= self.max {
            return false;
        }
        s.1 += 1;
        true
    }

    /// Take back one counted request: it was not one to limit.
    pub fn give_back(&self) {
        if let Ok(mut s) = self.state.lock() {
            s.1 = s.1.saturating_sub(1);
        }
    }
}

/// Requests per minute accepted on the public action route.
const ACTION_RATE_PER_MINUTE: u32 = 30;
/// Failed logins per minute, all callers together (see [`RateLimiter`]). Open sessions are not touched.
const LOGIN_FAILURES_PER_MINUTE: u32 = 10;

#[derive(Debug)]
pub struct AppError {
    status: StatusCode,
    message: String,
}

impl AppError {
    pub fn bad(msg: impl Into<String>) -> Self {
        Self {
            status: StatusCode::BAD_REQUEST,
            message: msg.into(),
        }
    }
    pub fn unauthorized() -> Self {
        Self {
            status: StatusCode::UNAUTHORIZED,
            message: tr("authentication required", "authentification requise").into(),
        }
    }
    pub fn forbidden(msg: impl Into<String>) -> Self {
        Self {
            status: StatusCode::FORBIDDEN,
            message: msg.into(),
        }
    }
    pub fn not_found() -> Self {
        Self {
            status: StatusCode::NOT_FOUND,
            message: tr("not found", "introuvable").into(),
        }
    }
    pub fn too_many(msg: impl Into<String>) -> Self {
        Self {
            status: StatusCode::TOO_MANY_REQUESTS,
            message: msg.into(),
        }
    }
    pub fn unavailable(msg: impl Into<String>) -> Self {
        Self {
            status: StatusCode::SERVICE_UNAVAILABLE,
            message: msg.into(),
        }
    }
    pub fn bad_gateway(msg: impl Into<String>) -> Self {
        Self {
            status: StatusCode::BAD_GATEWAY,
            message: msg.into(),
        }
    }
    pub fn internal(e: impl std::fmt::Display) -> Self {
        tracing::error!("internal error: {e}");
        Self {
            status: StatusCode::INTERNAL_SERVER_ERROR,
            message: tr("internal error", "erreur interne").into(),
        }
    }
}

impl IntoResponse for AppError {
    fn into_response(self) -> Response {
        (self.status, Json(json!({ "error": self.message }))).into_response()
    }
}

impl From<sqlx::Error> for AppError {
    fn from(e: sqlx::Error) -> Self {
        // PostgreSQL text cannot hold a NUL character: the request is wrong, not the hub.
        if e.as_database_error()
            .and_then(|d| d.code())
            .is_some_and(|code| code == "22021")
        {
            return Self::bad(tr(
                "the text contains a forbidden character",
                "le texte contient un caractère interdit",
            ));
        }
        Self::internal(e)
    }
}
impl From<anyhow::Error> for AppError {
    fn from(e: anyhow::Error) -> Self {
        Self::internal(e)
    }
}
impl From<TaskRefusal> for AppError {
    fn from(refusal: TaskRefusal) -> Self {
        Self::bad(refusal.to_string())
    }
}
impl From<UnknownSnooze> for AppError {
    fn from(e: UnknownSnooze) -> Self {
        Self::bad(e.to_string())
    }
}

#[derive(Clone, Debug)]
pub struct CurrentUser(pub User);

/// Set on a request authenticated by the agent token (#6). Such a request never
/// gets secrets, such as the calendar feed URL, which carries the feed token.
#[derive(Clone, Copy, Debug)]
pub struct AgentRequest;

impl FromRequestParts<AppState> for CurrentUser {
    type Rejection = AppError;

    async fn from_request_parts(
        parts: &mut Parts,
        _state: &AppState,
    ) -> Result<Self, Self::Rejection> {
        parts
            .extensions
            .get::<CurrentUser>()
            .cloned()
            .ok_or_else(AppError::unauthorized)
    }
}

fn cookie(headers: &HeaderMap, name: &str) -> Option<String> {
    let raw = headers.get(header::COOKIE)?.to_str().ok()?;
    raw.split(';')
        .filter_map(|part| part.trim().split_once('='))
        .find(|(k, _)| *k == name)
        .map(|(_, v)| v.to_string())
}

fn session_cookie(cfg: &Config, token: &str) -> String {
    let max_age = cfg.server.session_hours * 3600;
    let secure = if cfg.server.secure_cookies {
        "; Secure"
    } else {
        ""
    };
    format!("helvyx_session={token}; HttpOnly; SameSite=Lax; Path=/; Max-Age={max_age}{secure}")
}

fn clear_cookie() -> String {
    "helvyx_session=; HttpOnly; SameSite=Lax; Path=/; Max-Age=0".into()
}

/// Request path as it may appear in logs: the calendar token of `/cal/<token>/…`
/// is replaced, so a log line never reveals the feed URL.
fn log_path(path: &str) -> String {
    match path.strip_prefix("/cal/") {
        Some(rest) => match rest.split_once('/') {
            Some((_, tail)) => format!("/cal/***/{tail}"),
            None => "/cal/***".into(),
        },
        None => path.to_string(),
    }
}

pub fn router(state: AppState) -> Router {
    let public = Router::new()
        .route("/", get(index))
        .route("/healthz", get(healthz))
        .route("/manifest.webmanifest", get(manifest))
        .route("/.well-known/assetlinks.json", get(assetlinks))
        .route("/sw.js", get(service_worker))
        .route("/app.css", get(app_css))
        .route("/app.js", get(app_js))
        .route("/fonts/{name}", get(style_files::font))
        .route("/art/{name}", get(style_files::art))
        .route("/icon-192.png", get(icon_192))
        .route("/icon-512.png", get(icon_512))
        .route("/icon-maskable-512.png", get(icon_maskable))
        .route("/apple-touch-180.png", get(apple_touch_icon))
        .route("/favicon.svg", get(favicon_svg))
        .route("/favicon.ico", get(favicon_ico))
        .route("/favicon-16.png", get(favicon_16))
        .route("/favicon-32.png", get(favicon_32))
        .route("/api/login", post(login))
        .route("/setup", get(setup::page))
        .route("/api/setup/status", get(setup::status))
        .route("/api/setup", post(setup::create))
        // Token-authenticated like the ICS feed: single-use ntfy buttons.
        .route("/api/notifications/action", post(notification_action))
        .route("/cal/{token}/helvyx.ics", get(calendar_feed));

    let protected = Router::new()
        .route("/api/me", get(me))
        .route("/api/logout", post(logout))
        .route("/api/config", get(config_info))
        .route("/api/config/ntfy", post(save_ntfy_topic))
        .route("/api/readiness", get(readiness_report))
        .route("/api/health", get(health_report))
        .route("/api/dashboard", get(dashboard))
        .route("/api/stats", get(stats))
        .route("/api/search", get(search::search))
        .route("/api/inbox", get(inbox::list))
        .route("/api/inbox/action", post(inbox::action))
        .route("/api/items", get(list_items))
        .route("/api/items/{id}", get(get_item).patch(patch_item))
        .route("/api/events", get(events::list).post(events::create))
        .route("/api/quick-add", post(quick_add::create))
        .route("/api/quick-add/preview", post(quick_add::preview))
        .route("/api/events/past", get(events::past))
        .route("/api/events/past/decide-all", post(events::decide_all))
        .route("/api/events/{id}/decide", post(events::decide))
        .route(
            "/api/events/{id}",
            get(events::get)
                .patch(events::update)
                .delete(events::delete),
        )
        .route("/api/events/{id}/tasks", get(events::linked_tasks))
        .route("/api/events/{id}/documents", post(events::link_document))
        .route(
            "/api/events/{id}/documents/{doc_id}",
            delete(events::unlink_document),
        )
        .route("/api/tasks", get(tasks::list).post(tasks::create))
        .route("/api/tasks/tags", get(tasks::tags))
        .route(
            "/api/tasks/{id}",
            get(tasks::get).patch(tasks::update).delete(tasks::delete),
        )
        .route("/api/tasks/{id}/action", post(task_action))
        .route("/api/tasks/{id}/checklist", post(tasks::check_add))
        .route("/api/tasks/{id}/checklist/order", put(tasks::check_order))
        .route(
            "/api/tasks/{id}/checklist/{item_id}",
            patch(tasks::check_update).delete(tasks::check_delete),
        )
        .route("/api/trash", get(trash::list).delete(trash::empty))
        .route("/api/trash/{kind}/{id}/restore", post(trash::restore))
        .route("/api/trash/{kind}/{id}", delete(trash::delete_one))
        .route(
            "/api/sync/settings",
            get(get_sync_settings).put(put_sync_settings),
        )
        .route("/api/documents", get(list_documents))
        .route("/api/documents/{id}/file", get(document_file))
        .route("/api/documents/{id}/view", get(document_view))
        .route("/api/notes", get(notes::list).post(notes::create))
        .route("/api/notes/render", post(notes::render))
        .route("/api/notes/{id}/backlinks", get(notes::backlinks))
        .route(
            "/api/notes/{id}/versions",
            get(notes::versions).delete(notes::delete_versions),
        )
        .route("/api/notes/deleted", get(notes::deleted))
        .route(
            "/api/notes/versions/{version_id}",
            get(notes::version).delete(notes::delete_version),
        )
        .route(
            "/api/notes/versions/{version_id}/restore",
            post(notes::restore),
        )
        .route("/api/links/resolve", get(notes::resolve))
        .route(
            "/api/notes/settings",
            get(notes::get_settings).put(notes::put_settings),
        )
        .route(
            "/api/notes/{id}",
            patch(notes::update).delete(notes::delete),
        )
        .route("/api/sources", get(list_sources).post(create_source))
        .route("/api/sources/folders", get(source_folders))
        .route("/api/sources/test", post(test_source))
        .route("/api/sources/discover", post(discover_calendars))
        .route(
            "/api/sources/{id}",
            patch(update_source).delete(delete_source),
        )
        .route("/api/sources/{id}/sync", post(sync_source))
        .route("/api/sources/{id}/replace", post(replace_source))
        .route("/api/sync", post(sync_all_sources))
        .route("/api/categories", get(list_categories))
        .route("/api/notifications", get(list_notifications))
        .route("/api/notifications/test", post(test_notification))
        .route(
            "/api/notifications/settings",
            get(get_notification_settings).put(put_notification_settings),
        )
        .route("/api/settings", get(get_settings).put(put_settings))
        .route("/api/defaults", get(get_defaults).put(put_defaults))
        .route("/api/stream", get(stream))
        .layer(middleware::from_fn_with_state(state.clone(), auth_mw));

    public
        .merge(protected)
        .with_state(state)
        .layer(
            TraceLayer::new_for_http().make_span_with(|req: &Request<Body>| {
                tracing::debug_span!(
                    "request",
                    method = %req.method(),
                    path = %log_path(req.uri().path()),
                    version = ?req.version(),
                )
            }),
        )
}

async fn auth_mw(
    State(state): State<AppState>,
    mut req: Request,
    next: Next,
) -> Result<Response, AppError> {
    let session = match cookie(req.headers(), "helvyx_session") {
        Some(t) => auth::user_for_session(&state.pool, &t).await?,
        None => None,
    };
    if let Some(user) = session {
        req.extensions_mut().insert(CurrentUser(user));
        return Ok(next.run(req).await);
    }
    // Agent token (#6): `Authorization: Bearer …`, read-only. Never logged.
    let bearer = req
        .headers()
        .get(header::AUTHORIZATION)
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.split_once(' '))
        .filter(|(scheme, _)| scheme.eq_ignore_ascii_case("bearer"))
        .map(|(_, token)| token.trim())
        .filter(|t| !t.is_empty())
        .map(str::to_owned);
    let Some(bearer) = bearer else {
        return Err(AppError::unauthorized());
    };
    if !auth::agent_token_valid(&state.pool, &bearer).await? {
        return Err(AppError::unauthorized());
    }
    let m = req.method();
    if m != axum::http::Method::GET && m != axum::http::Method::HEAD {
        return Err(AppError::forbidden(tr(
            "read-only for agents",
            "lecture seule pour les agents",
        )));
    }
    let Some(user) = auth::sole_user(&state.pool).await? else {
        return Err(AppError::unauthorized());
    };
    req.extensions_mut().insert(CurrentUser(user));
    req.extensions_mut().insert(AgentRequest);
    Ok(next.run(req).await)
}

/// Public: says whether the hub is usable, never why it is not.
async fn healthz(State(state): State<AppState>) -> (StatusCode, Json<Value>) {
    // Shorter than the shortest client limit (1 s). It covers the wait for a free connection too.
    let limit = std::time::Duration::from_millis(800);
    let ok = match tokio::time::timeout(limit, sqlx::query("SELECT 1").execute(&state.pool)).await {
        Ok(Ok(_)) => true,
        // The error is not logged: it can quote the server's address.
        Ok(Err(_)) => {
            tracing::warn!(
                "{}",
                tr!(
                    "/healthz: the database refuses the connection or the query",
                    "/healthz : la base de données refuse la connexion ou la requête"
                )
            );
            false
        }
        Err(_) => {
            tracing::warn!(
                "{}",
                tr!(
                    "/healthz: no answer from the database in 800 ms",
                    "/healthz : pas de réponse de la base de données en 800 ms"
                )
            );
            false
        }
    };
    let status = if ok {
        StatusCode::OK
    } else {
        StatusCode::SERVICE_UNAVAILABLE
    };
    (status, Json(json!({ "ok": ok, "service": "helvyx" })))
}

async fn index(State(state): State<AppState>) -> Result<Response, AppError> {
    // Fresh install: no account yet, so the first page is « Créer un compte ».
    if setup::needed(&state).await? {
        return Ok(axum::response::Redirect::to("/setup").into_response());
    }
    Ok((
        [(header::CONTENT_TYPE, "text/html; charset=utf-8")],
        include_str!("dashboard.html"),
    )
        .into_response())
}

/// English, or French with `?lang=fr`: the page asks for the language of the device.
async fn manifest(Query(q): Query<HashMap<String, String>>) -> Response {
    let french = q.get("lang").is_some_and(|lang| lang == "fr");
    (
        [
            (header::CONTENT_TYPE, "application/manifest+json"),
            (header::CACHE_CONTROL, "public, max-age=3600"),
        ],
        if french {
            include_str!("../assets/manifest.fr.webmanifest")
        } else {
            include_str!("../assets/manifest.webmanifest")
        },
    )
        .into_response()
}

/// Digital Asset Links for the Android wrapper. Public on purpose: Android fetches it
/// without a session. Empty or unset config answers `[]`.
async fn assetlinks(State(state): State<AppState>) -> Response {
    (
        [
            (header::CONTENT_TYPE, "application/json"),
            (header::CACHE_CONTROL, "public, max-age=3600"),
        ],
        assetlinks_json(&state.cfg.android).to_string(),
    )
        .into_response()
}

/// Builds the assetlinks document. Fingerprints that are not 32 hex pairs are dropped
/// (logged, never echoed); if none is left the answer is `[]`, so a typo cannot publish
/// a wrong certificate.
fn assetlinks_json(android: &helvyx_core::config::AndroidConfig) -> Value {
    let package = android.package_name.trim();
    let fingerprints: Vec<String> = android
        .sha256_cert_fingerprints
        .iter()
        .map(|f| f.trim().to_ascii_uppercase())
        .filter(|f| {
            let parts: Vec<&str> = f.split(':').collect();
            let valid = parts.len() == 32
                && parts
                    .iter()
                    .all(|p| p.len() == 2 && p.chars().all(|c| c.is_ascii_hexdigit()));
            if !valid {
                tracing::warn!(
                    "{}",
                    tr!(
                        "[android] SHA-256 fingerprint ignored: invalid format",
                        "[android] empreinte SHA-256 ignorée : format invalide"
                    )
                );
            }
            valid
        })
        .collect();
    if package.is_empty() || fingerprints.is_empty() {
        return json!([]);
    }
    json!([{
        "relation": ["delegate_permission/common.handle_all_urls"],
        "target": {
            "namespace": "android_app",
            "package_name": package,
            "sha256_cert_fingerprints": fingerprints,
        }
    }])
}

async fn service_worker() -> Response {
    (
        [
            (header::CONTENT_TYPE, "text/javascript; charset=utf-8"),
            (header::CACHE_CONTROL, "no-cache"),
        ],
        include_str!("../assets/sw.js"),
    )
        .into_response()
}

async fn app_css() -> Response {
    (
        [
            (header::CONTENT_TYPE, "text/css; charset=utf-8"),
            (header::CACHE_CONTROL, "no-cache"),
        ],
        include_str!("../assets/dashboard.css"),
    )
        .into_response()
}

async fn app_js() -> Response {
    (
        [
            (header::CONTENT_TYPE, "text/javascript; charset=utf-8"),
            (header::CACHE_CONTROL, "no-cache"),
        ],
        app_js::APP_JS,
    )
        .into_response()
}

fn png(bytes: &'static [u8]) -> Response {
    (
        [
            (header::CONTENT_TYPE, "image/png"),
            (header::CACHE_CONTROL, "public, max-age=604800"),
        ],
        bytes,
    )
        .into_response()
}

async fn icon_192() -> Response {
    png(include_bytes!("../assets/icon-192.png"))
}

async fn icon_512() -> Response {
    png(include_bytes!("../assets/icon-512.png"))
}

async fn icon_maskable() -> Response {
    png(include_bytes!("../assets/icon-maskable-512.png"))
}

async fn apple_touch_icon() -> Response {
    png(include_bytes!("../assets/apple-touch-180.png"))
}

async fn favicon_svg() -> Response {
    (
        [
            (header::CONTENT_TYPE, "image/svg+xml"),
            (header::CACHE_CONTROL, "no-cache"),
        ],
        include_str!("../assets/favicon.svg"),
    )
        .into_response()
}

async fn favicon_ico() -> Response {
    (
        [
            (header::CONTENT_TYPE, "image/x-icon"),
            (header::CACHE_CONTROL, "no-cache"),
        ],
        include_bytes!("../assets/favicon.ico").as_slice(),
    )
        .into_response()
}

async fn favicon_16() -> Response {
    png(include_bytes!("../assets/favicon-16.png"))
}

async fn favicon_32() -> Response {
    png(include_bytes!("../assets/favicon-32.png"))
}

#[derive(Deserialize)]
struct LoginReq {
    username: String,
    password: String,
}

async fn login(
    State(state): State<AppState>,
    Json(req): Json<LoginReq>,
) -> Result<Response, AppError> {
    // Counted before the password work, so a burst cannot start more than the limit at once.
    if !state.login_limiter.allow() {
        return Err(AppError::too_many(tr(
            "too many attempts: try again in a minute",
            "trop d'essais : réessaie dans une minute",
        )));
    }
    let user = auth::find_user(&state.pool, &req.username).await?;
    let hash = user.as_ref().map(|u| u.password_hash.clone());
    // argon2 is slow on purpose: off the threads that serve the other requests.
    let valid =
        tokio::task::spawn_blocking(move || auth::check_login(hash.as_deref(), &req.password))
            .await
            .map_err(AppError::internal)?;
    let Some(user) = user.filter(|_| valid) else {
        return Err(AppError::bad(tr(
            "invalid credentials",
            "identifiants invalides",
        )));
    };
    state.login_limiter.give_back();
    let Some(token) =
        auth::open_session(&state.pool, &user, state.cfg.server.session_hours).await?
    else {
        return Err(AppError::bad(tr(
            "invalid credentials",
            "identifiants invalides",
        )));
    };
    Ok((
        [(header::SET_COOKIE, session_cookie(&state.cfg, &token))],
        Json(json!({ "user": user.username })),
    )
        .into_response())
}

async fn logout(State(state): State<AppState>, headers: HeaderMap) -> Response {
    if let Some(token) = cookie(&headers, "helvyx_session") {
        let _ = auth::delete_session(&state.pool, &token).await;
    }
    (
        [(header::SET_COOKIE, clear_cookie())],
        Json(json!({ "ok": true })),
    )
        .into_response()
}

async fn me(CurrentUser(user): CurrentUser) -> Json<Value> {
    Json(json!({ "id": user.id, "username": user.username }))
}

async fn config_info(
    State(state): State<AppState>,
    agent: Option<Extension<AgentRequest>>,
) -> Json<Value> {
    let mut config = json!({
        "base_url": state.cfg.server.base_url,
        "timezone": state.cfg.calendar.timezone,
        // « À propos » (#27): version of this binary and the last automatic update run.
        "version": helvyx_core::app_version(),
        "build": helvyx_core::BUILD_VERSION,
        "update": helvyx_core::health::read_update_status(&state.cfg.update.status_file),
        "ntfy_configured": state.notifier.ntfy_configured(),
        "sync_interval_minutes": helvyx_core::schedule::load_settings(&state.pool, &state.cfg.sync)
            .await
            .map(|s| s.interval_minutes)
            .unwrap_or(state.cfg.sync.interval_minutes),
    });
    // The feed URL carries the calendar token: the people's own dashboard only, never an agent.
    if agent.is_none() {
        config["calendar_url"] = json!(format!(
            "{}/cal/{}/helvyx.ics",
            state.cfg.server.base_url.trim_end_matches('/'),
            state.cfg.calendar.token
        ));
    }
    Json(config)
}

/// Auto-setup of ntfy: the Settings page calls this to generate a
/// `helvyx-<hex>` topic when none is configured, then saves it to the config
/// file so the server sends push notifications on the next start.
async fn save_ntfy_topic(
    State(_state): State<AppState>,
    Json(body): Json<Value>,
) -> Result<Json<Value>, AppError> {
    let requested = body
        .get("topic")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|topic| !topic.is_empty())
        .map(str::to_owned);

    let (topic, ntfy_url) = store_ntfy_topic(&Config::config_path(), requested)?;
    Ok(Json(json!({
        "topic": topic,
        "ntfy_url": ntfy_url,
        "url": format!("{}/{}", ntfy_url, topic),
        "configured": true,
    })))
}

/// Writes the topic to the config file; returns it with the ntfy address.
fn store_ntfy_topic(
    path: &std::path::Path,
    requested: Option<String>,
) -> Result<(String, String), AppError> {
    let mut file_cfg = Config::read(path)
        .map_err(|e| {
            // Not the cause: a TOML error quotes the line, which may hold a token.
            tracing::error!("ntfy topic not saved: {e}");
            AppError {
                status: StatusCode::INTERNAL_SERVER_ERROR,
                message: tr(
                    "config.toml cannot be read: fix it on the server. Nothing was saved",
                    "config.toml est illisible : corrige-le sur le serveur. Rien n'a été enregistré",
                )
                .into(),
            }
        })?
        .unwrap_or_default();
    // Keep the existing topic when there is one so re-runs are idempotent;
    // otherwise generate a long, unpredictable one (like `helvyx connect`).
    let ntfy = &mut file_cfg.notifications;
    let topic = requested.unwrap_or_else(|| match ntfy.ntfy_topic.trim() {
        "" => format!("helvyx-{}", helvyx_core::config::random_hex(12)),
        existing => existing.to_owned(),
    });
    ntfy.ntfy_topic = topic.clone();
    let mut ntfy_url = ntfy.ntfy_url.trim().trim_end_matches('/').to_string();
    if ntfy_url.is_empty() {
        ntfy_url = "https://ntfy.sh".into();
        ntfy.ntfy_url = ntfy_url.clone();
    }
    file_cfg.save(path).map_err(AppError::internal)?;
    Ok((topic, ntfy_url))
}

async fn readiness_report(
    State(state): State<AppState>,
) -> Result<Json<helvyx_core::readiness::Readiness>, AppError> {
    Ok(Json(
        helvyx_core::readiness::check(&state.cfg, &state.pool).await,
    ))
}

#[derive(Deserialize)]
struct HealthQuery {
    /// `refresh=1` skips the 60 s cache (the État du hub pane asks for it).
    refresh: Option<String>,
}

/// What is wrong right now (#28): problems first, with the next step.
async fn health_report(
    State(state): State<AppState>,
    Query(q): Query<HealthQuery>,
) -> Result<Json<helvyx_core::health::Health>, AppError> {
    let report = if q.refresh.as_deref() == Some("1") {
        state.engine.health_report_refresh().await
    } else {
        state.engine.health_report().await
    };
    Ok(Json(report))
}

async fn dashboard(State(state): State<AppState>) -> Result<Json<Value>, AppError> {
    let now = Utc::now();
    let mut totals: Totals = sqlx::query_as(
        "SELECT
           0::bigint AS items,
           (SELECT count(*) FROM items WHERE status = 'new') AS unread,
           (SELECT count(*) FROM documents) AS documents,
           (SELECT count(*) FROM notes) AS notes,
           (SELECT count(*) FROM events WHERE start_at >= $1 AND NOT hidden AND NOT archived
             AND trashed_at IS NULL AND NOT purged) AS events_upcoming,
           (SELECT count(*) FROM tasks WHERE status IN ('open', 'late')
             AND trashed_at IS NULL AND NOT purged) AS tasks_open,
           (SELECT count(*) FROM tasks WHERE status IN ('open', 'late')
             AND trashed_at IS NULL AND NOT purged
             AND due_at < $1
             AND (remind_at IS NULL OR remind_at <= $1)) AS tasks_overdue,
           0::bigint AS past_events, 0::bigint AS trash",
    )
    .bind(now)
    .fetch_one(&state.pool)
    .await?;
    // Same window as `GET /api/events/past`, so the badge and the list agree.
    let past_days = events::past_days(&state, None).await?;
    (totals.past_events, totals.trash) = helvyx_core::trash::counts(&state.pool, past_days)
        .await
        .map_err(AppError::internal)?;

    let by_kind: Vec<CountRow> = sqlx::query_as(
        "SELECT kind AS key, count(*) AS count FROM items WHERE status NOT IN ('trashed', 'purged') GROUP BY kind ORDER BY count DESC",
    )
    .fetch_all(&state.pool)
    .await?;
    // Every active item has exactly one kind.
    totals.items = by_kind.iter().map(|row| row.count).sum();

    let since = Utc::now() - Duration::days(30);
    let per_day: Vec<DayRow> = sqlx::query_as(
        "SELECT to_char(created_at, 'YYYY-MM-DD') AS day, count(*) AS count
         FROM items WHERE created_at >= $1 AND status NOT IN ('trashed', 'purged') GROUP BY 1 ORDER BY 1",
    )
    .bind(since)
    .fetch_all(&state.pool)
    .await?;

    let upcoming: Vec<Item> = sqlx::query_as(AssertSqlSafe(format!(
        "SELECT {ITEM_COLUMNS} FROM items WHERE due_at IS NOT NULL AND due_at >= $1 AND status != 'done' AND status NOT IN ('trashed', 'purged')
         ORDER BY due_at, id LIMIT 8"
    )))
    .bind(now)
    .fetch_all(&state.pool)
    .await?;

    let overdue: Vec<Item> = sqlx::query_as(AssertSqlSafe(format!(
        "SELECT {ITEM_COLUMNS} FROM items WHERE due_at IS NOT NULL AND due_at < $1 AND status != 'done' AND status NOT IN ('trashed', 'purged')
         ORDER BY due_at, id LIMIT 8"
    )))
    .bind(now)
    .fetch_all(&state.pool)
    .await?;

    let recent: Vec<Item> = sqlx::query_as(AssertSqlSafe(format!("SELECT {ITEM_COLUMNS} FROM items WHERE status NOT IN ('trashed', 'purged') ORDER BY fetched_at DESC, id DESC LIMIT 10")))
        .fetch_all(&state.pool)
        .await?;

    let last_runs: Vec<SyncRun> =
        sqlx::query_as("SELECT * FROM sync_runs ORDER BY id DESC LIMIT 5")
            .fetch_all(&state.pool)
            .await?;

    let dashboard = Dashboard {
        totals,
        by_kind,
        per_day,
        upcoming,
        overdue,
        recent,
        last_runs,
    };
    let (past_events, trash_count) = (dashboard.totals.past_events, dashboard.totals.trash);
    let mut value = serde_json::to_value(dashboard).map_err(AppError::internal)?;
    // Badges for the nav (also in `totals`).
    value["past_events"] = json!(past_events);
    value["trash"] = json!(trash_count);
    value["inbox"] = json!(
        helvyx_core::inbox::counts(&state.pool)
            .await
            .map_err(AppError::internal)?
            .0
    );
    let (settings, last, next) =
        schedule::status(&state.pool, &state.cfg.sync, state.notifier.timezone()).await?;
    let fmt = |d: DateTime<Utc>| d.to_rfc3339_opts(chrono::SecondsFormat::Secs, true);
    value["sync"] = json!({
        "last_sync_at": last.map(fmt),
        "next_sync_at": fmt(next),
        "mode": settings.mode,
        "interval_minutes": settings.interval_minutes,
    });
    Ok(Json(value))
}

#[derive(Deserialize)]
struct StatsQuery {
    period: Option<String>,
}

/// Statistiques: aggregates of the existing tables over one period (see `helvyx_core::stats`).
async fn stats(
    State(state): State<AppState>,
    Query(q): Query<StatsQuery>,
) -> Result<Json<helvyx_core::stats::Stats>, AppError> {
    let period = helvyx_core::stats::Period::parse(q.period.as_deref().unwrap_or("30d"))
        .ok_or_else(|| {
            AppError::bad(tr(
                "unknown period: choose 7d, 30d or 12w",
                "période inconnue : choisis 7d, 30d ou 12w",
            ))
        })?;
    let tz = state.notifier.timezone();
    let module_of = |title: &str| state.enrichment.library().event(title, None).module_label;
    let stats = helvyx_core::stats::compute(&state.pool, tz, Utc::now(), period, &module_of)
        .await
        .map_err(AppError::internal)?;
    Ok(Json(stats))
}

#[derive(Deserialize)]
struct ItemQuery {
    q: Option<String>,
    category: Option<String>,
    kind: Option<String>,
    status: Option<String>,
    limit: Option<i64>,
    offset: Option<i64>,
}

/// The columns of [`Item`]. Not `*`: `search` is for the database only.
pub(crate) const ITEM_COLUMNS: &str = "id, source_id, external_id, kind, title, summary, body_md, url, author, category,
    labels, due_at, start_at, end_at, status, priority, content_hash, raw, fetched_at, created_at, updated_at";

async fn list_items(
    State(state): State<AppState>,
    Query(q): Query<ItemQuery>,
) -> Result<Json<Vec<Item>>, AppError> {
    let limit = q.limit.unwrap_or(50).clamp(1, 500);
    let offset = q.offset.unwrap_or(0).max(0);
    // Without `$7 IS NULL OR …`, and with search_query in a subquery (it runs once), a search always uses its
    // index. Otherwise PostgreSQL reads every text again: 10 s for a common word in 10 000 items.
    let text = q.q.as_deref().map(str::trim).filter(|t| !t.is_empty());
    // With a sign (« C++ »), also the text as written, and first.
    let columns = ["i.title", "i.summary", "i.body_md"];
    let rank = "ts_rank(i.search, (SELECT search_query($7))) DESC NULLS LAST, ";
    let (search, rank) = match text {
        Some(text) if tasks::only_words(text) => {
            (tasks::search_sql("$7", "i.search", &[]), rank.to_owned())
        }
        Some(_) => (
            tasks::search_sql("$7", "i.search", &columns),
            format!(
                "{} IS TRUE DESC, {rank}",
                tasks::literal_sql("$7", &columns)
            ),
        ),
        None => ("$7::text IS NULL".into(), String::new()),
    };
    let rows: Vec<Item> = sqlx::query_as(AssertSqlSafe(format!(
        "SELECT {ITEM_COLUMNS} FROM items i
         WHERE i.status NOT IN ('trashed', 'purged')
           AND ($1 IS NULL OR i.category = $2)
           AND ($3 IS NULL OR i.kind = $4)
           AND ($5 IS NULL OR i.status = $6)
           AND {search}
         ORDER BY {rank}i.fetched_at DESC, i.id DESC LIMIT $8 OFFSET $9"
    )))
    .bind(&q.category)
    .bind(&q.category)
    .bind(&q.kind)
    .bind(&q.kind)
    .bind(&q.status)
    .bind(&q.status)
    .bind(text)
    .bind(limit)
    .bind(offset)
    .fetch_all(&state.pool)
    .await?;
    Ok(Json(rows))
}

async fn get_item(
    State(state): State<AppState>,
    Path(id): Path<i64>,
) -> Result<Json<Value>, AppError> {
    let item: Item = sqlx::query_as(AssertSqlSafe(format!(
        "SELECT {ITEM_COLUMNS} FROM items WHERE id = $1"
    )))
    .bind(id)
    .fetch_optional(&state.pool)
    .await?
    .ok_or_else(AppError::not_found)?;
    let documents: Vec<Document> = sqlx::query_as(AssertSqlSafe(format!(
        "SELECT {DOCUMENT_COLUMNS} FROM documents WHERE item_id = $1 ORDER BY id"
    )))
    .bind(id)
    .fetch_all(&state.pool)
    .await?;
    // Not `*`: the search vector is as long as the note.
    let notes: Vec<Note> = sqlx::query_as(
        "SELECT id, item_id, document_id, title, body_md, tags, pinned, created_at, updated_at, event_id, category
         FROM notes WHERE item_id = $1 ORDER BY id DESC",
    )
    .bind(id)
    .fetch_all(&state.pool)
    .await?;
    let notes: Vec<Note> = notes.into_iter().map(Note::versioned).collect();
    let events: Vec<Event> = sqlx::query_as(AssertSqlSafe(format!(
        "SELECT {} FROM events WHERE item_id = $1 ORDER BY start_at, id",
        events::EVENT_COLUMNS
    )))
    .bind(id)
    .fetch_all(&state.pool)
    .await?;
    let tasks: Vec<Task> = sqlx::query_as(AssertSqlSafe(format!(
        "{} WHERE item_id = $1 ORDER BY id",
        tasks::TASK_SELECT
    )))
    .bind(id)
    .fetch_all(&state.pool)
    .await?;
    Ok(Json(json!({
        "item": item, "documents": documents, "notes": notes, "events": events, "tasks": tasks
    })))
}

#[derive(Deserialize)]
struct ItemPatch {
    status: Option<String>,
    priority: Option<i64>,
    category: Option<String>,
}

async fn patch_item(
    State(state): State<AppState>,
    Path(id): Path<i64>,
    Json(p): Json<ItemPatch>,
) -> Result<Json<Value>, AppError> {
    if let Some(status) = p.status.as_deref()
        && !matches!(
            status,
            "new" | "read" | "sorted" | "archived" | "trashed" | "purged"
        )
    {
        return Err(AppError::bad(tr(
            "invalid item status",
            "statut d'élément invalide",
        )));
    }
    if let Some(priority) = p.priority
        && !(0..=3).contains(&priority)
    {
        return Err(AppError::bad(tr(
            "invalid priority (0 to 3)",
            "priorité invalide (0 à 3)",
        )));
    }
    sqlx::query(
        "UPDATE items SET status = coalesce($1, status), priority = coalesce($2, priority),
         category = coalesce($3, category), updated_at = now()
         WHERE id = $4",
    )
    .bind(&p.status)
    .bind(p.priority)
    .bind(&p.category)
    .bind(id)
    .execute(&state.pool)
    .await?;
    let _ = state.tx.send("refresh".into());
    Ok(Json(json!({ "ok": true })))
}

/// Remind later: keep the due date, hide the task from the active lists until
/// `remind`. `status` comes from [`TaskAction::Snooze`].
async fn snooze_until(
    pool: &sqlx::PgPool,
    task_id: i64,
    status: TaskStatus,
    remind: DateTime<Utc>,
) -> Result<(), AppError> {
    // Together: a push of before must not go out once the new reminder is saved.
    let mut tx = pool.begin().await?;
    sqlx::query("UPDATE tasks SET status = $1, remind_at = $2 WHERE id = $3")
        .bind(status)
        .bind(remind)
        .bind(task_id)
        .execute(&mut *tx)
        .await?;
    cancel_pending_task_reminders(&mut *tx, task_id).await?;
    tx.commit().await?;
    Ok(())
}

#[derive(Deserialize)]
struct TaskActionRequest {
    action: String,
    due_at: Option<String>,
    /// For `snooze`: an exact time to be reminded at...
    remind_at: Option<String>,
    /// ...or a preset: 1h | evening | tomorrow | monday.
    #[serde(default)]
    preset: Option<String>,
}

async fn task_action(
    State(state): State<AppState>,
    Path(id): Path<i64>,
    Json(req): Json<TaskActionRequest>,
) -> Result<Json<Value>, AppError> {
    let current: Task = sqlx::query_as("SELECT * FROM tasks WHERE id = $1")
        .bind(id)
        .fetch_optional(&state.pool)
        .await?
        .ok_or_else(AppError::not_found)?;

    let mut next_task_id = None;
    let next_status = |action| transition(&current.state(), action, Utc::now());
    match req.action.as_str() {
        "complete" => {
            next_task_id =
                tasks::complete(&state.pool, state.notifier.timezone(), &current).await?;
        }
        "keep_overdue" => {
            let status = next_status(TaskAction::KeepOverdue)?;
            if status != current.status {
                let mut tx = state.pool.begin().await?;
                sqlx::query("UPDATE tasks SET status = $1, remind_at = NULL WHERE id = $2")
                    .bind(status)
                    .bind(id)
                    .execute(&mut *tx)
                    .await?;
                cancel_pending_task_reminders(&mut *tx, id).await?;
                tx.commit().await?;
            }
        }
        "reschedule" => {
            let status = next_status(TaskAction::Reschedule)?;
            let raw = req.due_at.as_deref().ok_or_else(|| {
                AppError::bad(tr("choose a new due date", "choisis une nouvelle échéance"))
            })?;
            let due_at = parse_task_due(raw)?;
            if due_at.at() <= Utc::now() {
                return Err(AppError::bad(tr(
                    "the new due date must be in the future",
                    "la nouvelle échéance doit être dans le futur",
                )));
            }
            let mut tx = state.pool.begin().await?;
            sqlx::query(
                "UPDATE tasks SET due_at = $1, due_all_day = false, status = $2, done_at = NULL,
                 remind_at = NULL, managed_by_source = false WHERE id = $3",
            )
            .bind(due_at)
            .bind(status)
            .bind(id)
            .execute(&mut *tx)
            .await?;
            cancel_pending_task_reminders(&mut *tx, id).await?;
            tx.commit().await?;
        }
        "dismiss" => {
            let status = next_status(TaskAction::Dismiss)?;
            if status != current.status {
                sqlx::query("UPDATE tasks SET status = $1, remind_at = NULL, dismissed_at = now() WHERE id = $2")
                    .bind(status)
                    .bind(id)
                    .execute(&state.pool)
                    .await?;
                cancel_pending_task_reminders(&state.pool, id).await?;
            }
        }
        "snooze" => {
            let status = next_status(TaskAction::Snooze)?;
            // Remind later: the original due date is kept, the task leaves the
            // active lists until `remind_at`.
            let remind = match (req.preset.as_deref(), req.remind_at.as_deref()) {
                (Some(preset), _) => {
                    let tz = state.notifier.timezone();
                    Snooze::parse(preset)?.target(Utc::now(), tz)
                }
                (None, Some(raw)) => parse_task_due(raw)?.at(),
                (None, None) => {
                    return Err(AppError::bad(tr(
                        "choose when to be reminded",
                        "choisis quand te le rappeler",
                    )));
                }
            };
            if remind <= Utc::now() {
                return Err(AppError::bad(tr(
                    "the reminder must be in the future",
                    "le rappel doit être dans le futur",
                )));
            }
            snooze_until(&state.pool, id, status, remind).await?;
        }
        "cancel_reminder" => {
            next_status(TaskAction::CancelReminder)?;
            let mut tx = state.pool.begin().await?;
            sqlx::query("UPDATE tasks SET remind_at = NULL WHERE id = $1")
                .bind(id)
                .execute(&mut *tx)
                .await?;
            cancel_pending_task_reminders(&mut *tx, id).await?;
            tx.commit().await?;
        }
        "reopen" => {
            let status = next_status(TaskAction::Reopen)?;
            // Done or dismissed → open again. Already-active tasks are a no-op.
            // A repeating task's next occurrence (if any) is kept.
            if status != current.status {
                // A source task whose item still exists follows its source
                // again (title/date updates), like before it was closed.
                sqlx::query(
                    "UPDATE tasks SET status = $1, done_at = NULL, remind_at = NULL,
                     managed_by_source = CASE
                         WHEN origin = 'source' AND item_id IS NOT NULL
                              AND EXISTS (SELECT 1 FROM items WHERE items.id = tasks.item_id)
                         THEN true ELSE managed_by_source END,
                     updated_at = now() WHERE id = $2 AND NOT purged",
                )
                .bind(status)
                .bind(id)
                .execute(&state.pool)
                .await?;
            }
        }
        _ => {
            return Err(AppError::bad(tr(
                "invalid task action",
                "action de tâche invalide",
            )));
        }
    }

    let task = tasks::load(&state.pool, state.notifier.timezone(), id).await?;
    let _ = state.tx.send("refresh".into());
    let mut value = serde_json::to_value(task).map_err(AppError::internal)?;
    value["next_task_id"] = json!(next_task_id);
    Ok(Json(value))
}

pub(crate) fn parse_task_due(raw: &str) -> Result<Stamp, AppError> {
    let date = DateTime::parse_from_rfc3339(raw).map_err(|_| {
        AppError::bad(tr(
            "invalid date: use an ISO date with timezone",
            "date invalide : utilise une date ISO avec fuseau",
        ))
    })?;
    Ok(date.with_timezone(&Utc).trunc_subsecs(0).into())
}

/// Stops every push of a task that is not out yet. One being sent keeps its row and its key, marked
/// `skipped`: a send that fails does not put it back in the queue, a send that succeeds marks it `sent`.
pub(crate) async fn cancel_pending_task_reminders(
    db: impl sqlx::PgExecutor<'_>,
    task_id: i64,
) -> Result<(), sqlx::Error> {
    // Locked first, in one statement: the dispatcher may take a push or give it back meanwhile.
    sqlx::query(
        "WITH unsent AS MATERIALIZED (
             SELECT id, status FROM notifications
             WHERE status IN ('pending', 'sending') AND dedupe_key LIKE $1 ORDER BY id FOR UPDATE),
         dropped AS (
             DELETE FROM notifications n USING unsent u WHERE n.id = u.id AND u.status = 'pending')
         UPDATE notifications n SET status = 'skipped', error = $2
         FROM unsent u WHERE n.id = u.id AND u.status = 'sending'",
    )
    .bind(format!("task:{task_id}:%"))
    .bind(tr("the task has changed", "la tâche a changé"))
    .execute(db)
    .await?;
    Ok(())
}

/// The columns of [`Document`]. Not `*`: `search` is for the database only.
const DOCUMENT_COLUMNS: &str = "id, item_id, title, path, mime, sha256, size, pages, created_at";

#[derive(Deserialize)]
struct DocumentQuery {
    limit: Option<i64>,
    offset: Option<i64>,
    q: Option<String>,
    /// Source id.
    source: Option<i64>,
}

#[derive(sqlx::FromRow)]
struct DocumentRow {
    #[sqlx(flatten)]
    document: Document,
    /// Found by the text of the file, not by its title.
    in_text: bool,
}

async fn list_documents(
    State(state): State<AppState>,
    Query(q): Query<DocumentQuery>,
) -> Result<Json<Vec<Value>>, AppError> {
    let mut qb: sqlx::QueryBuilder<sqlx::Postgres> =
        sqlx::QueryBuilder::new(format!("SELECT {DOCUMENT_COLUMNS}, "));
    let text = q.q.as_deref().map(str::trim).filter(|t| !t.is_empty());
    if let Some(text) = text {
        qb.push("(true");
        tasks::push_search(&mut qb, text, &["title"]);
        qb.push(") IS NOT TRUE AS in_text FROM documents d WHERE (true");
        tasks::push_search(&mut qb, text, &["title"]);
        // The item holds the text of a text file as it is now; a changed file has one more row here, so only the last
        // one counts. An array, not `IN`: PostgreSQL can still use the indexes on both sides of the OR.
        qb.push(
            " OR d.id = ANY(ARRAY(SELECT max(own.id) FROM items i JOIN documents own ON own.item_id = i.id WHERE ",
        );
        // As for the title in `push_search`: « C++ » is not the word « C ».
        qb.push("(false");
        if tasks::separate_words(text) {
            qb.push(" OR i.search @@ (SELECT search_query(")
                .push_bind(text)
                .push("))");
        }
        if !tasks::only_words(text) {
            for column in ["i.summary", "i.body_md"] {
                qb.push(format!(
                    " OR fold_text({column}) LIKE '%' || regexp_replace(fold_text("
                ))
                .push_bind(text)
                .push(tasks::LIKE_ESCAPED);
            }
        }
        qb.push(")");
        qb.push(" GROUP BY i.id))");
        qb.push(")");
    } else {
        qb.push("false AS in_text FROM documents d WHERE true");
    }
    if let Some(source) = q.source {
        qb.push(" AND d.item_id IN (SELECT id FROM items WHERE source_id = ")
            .push_bind(source)
            .push(")");
    }
    qb.push(" ORDER BY ");
    if let Some(text) = text {
        qb.push("in_text, ");
        tasks::push_rank(&mut qb, text);
    }
    qb.push("d.created_at DESC, d.id DESC LIMIT ")
        .push_bind(q.limit.unwrap_or(1000).clamp(1, 5000));
    qb.push(" OFFSET ").push_bind(q.offset.unwrap_or(0).max(0));
    let rows: Vec<DocumentRow> = qb.build_query_as().fetch_all(&state.pool).await?;
    let links: Vec<(i64, i64)> = sqlx::query_as(
        "SELECT l.document_id, l.event_id FROM event_documents l
         JOIN events e ON e.id = l.event_id WHERE NOT e.purged ORDER BY l.event_id",
    )
    .fetch_all(&state.pool)
    .await?;
    let mut event_ids: HashMap<i64, Vec<i64>> = HashMap::new();
    for (document, event) in links {
        event_ids.entry(document).or_default().push(event);
    }
    // Only these sources name an item by its path; the folder is what tells two files of the same name apart.
    let paths: Vec<(i64, String)> = sqlx::query_as(
        "SELECT i.id, i.external_id FROM items i JOIN sources s ON s.id = i.source_id
         WHERE s.kind IN ('local', 'webdav') AND i.id = ANY($1)",
    )
    .bind(
        rows.iter()
            .filter_map(|r| r.document.item_id)
            .collect::<Vec<_>>(),
    )
    .fetch_all(&state.pool)
    .await?;
    let paths: HashMap<i64, String> = paths.into_iter().collect();
    let library = state.enrichment.library();
    let documents = rows
        .into_iter()
        .map(|DocumentRow { document, in_text }| {
            let extra = library.document(&document.title, document.mime.as_deref());
            let path = document.item_id.and_then(|id| paths.get(&id));
            let folder = path.and_then(|p| p.rsplit_once('/')).map(|(dir, _)| dir);
            let mut value = serde_json::to_value(&document).unwrap_or_else(|_| json!({}));
            if let Value::Object(map) = &mut value {
                if in_text {
                    map.insert("in_text".into(), json!(true));
                }
                map.insert("folder".into(), json!(folder));
                map.insert("description".into(), json!(extra.description));
                map.insert("module".into(), json!(extra.module));
                map.insert("module_label".into(), json!(extra.module_label));
                map.insert("related".into(), json!(extra.related));
                map.insert(
                    "event_ids".into(),
                    json!(event_ids.remove(&document.id).unwrap_or_default()),
                );
            }
            value
        })
        .collect();
    Ok(Json(documents))
}

#[derive(Deserialize)]
struct DocumentFileQuery {
    /// `1` forces a download instead of an inline view.
    download: Option<u8>,
}

/// Raw file bytes. Served with `nosniff` and a locked-down CSP; anything that
/// a browser could run (HTML, SVG, XML) is forced to download.
async fn document_file(
    State(state): State<AppState>,
    Path(id): Path<i64>,
    Query(query): Query<DocumentFileQuery>,
) -> Result<Response, AppError> {
    let doc: Document = sqlx::query_as("SELECT * FROM documents WHERE id = $1")
        .bind(id)
        .fetch_optional(&state.pool)
        .await?
        .ok_or_else(AppError::not_found)?;
    let path = state.cfg.paths.data_dir.join(&doc.path);
    let file = match tokio::fs::File::open(&path).await {
        Ok(file) => file,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Err(AppError::not_found()),
        Err(e) => return Err(AppError::internal(format!("{}: {e}", path.display()))),
    };
    let length = file.metadata().await.map_err(AppError::internal)?.len();
    let mime = doc
        .mime
        .unwrap_or_else(|| "application/octet-stream".into());
    let active = documents_view::is_active_content(&doc.title, &mime);
    let mime_is_pdf = mime == "application/pdf";
    let disposition = if query.download == Some(1) || active {
        "attachment"
    } else {
        "inline"
    };
    Response::builder()
        .header(header::CONTENT_TYPE, mime)
        .header(header::CONTENT_LENGTH, length)
        .header(
            header::CONTENT_DISPOSITION,
            documents_view::content_disposition(disposition, &doc.title),
        )
        .header(header::X_CONTENT_TYPE_OPTIONS, "nosniff")
        .header(
            header::CONTENT_SECURITY_POLICY,
            // The PDF viewer needs plugin embedding, so PDFs skip the `sandbox` directive; everything else gets it.
            // Trade-off (accepted, #25): PDFs run the browser's own PDF viewer on this origin. That is fine for a
            // single-user hub serving its owner's files; revisit before serving PDFs from anyone else.
            if mime_is_pdf { "default-src 'none'; object-src 'self'; frame-ancestors 'self'" } else { "default-src 'none'; style-src 'unsafe-inline'; img-src 'self' data:; frame-ancestors 'self'; sandbox" },
        )
        .header(header::CACHE_CONTROL, "private, no-cache")
        .body(Body::from_stream(tokio_util::io::ReaderStream::new(file)))
        .map_err(AppError::internal)
}

/// Preview of a document, rendered on the server: `GET /api/documents/{id}/view`.
/// Kinds: markdown (sanitized HTML), docx (sanitized HTML), xlsx/csv (tables),
/// text (plain), pdf/image (the browser shows `/file`), other (download only).
async fn document_view(
    State(state): State<AppState>,
    Path(id): Path<i64>,
) -> Result<Json<Value>, AppError> {
    let doc: Document = sqlx::query_as("SELECT * FROM documents WHERE id = $1")
        .bind(id)
        .fetch_optional(&state.pool)
        .await?
        .ok_or_else(AppError::not_found)?;
    let mime = doc.mime.clone().unwrap_or_default();
    let kind = documents_view::view_kind(&doc.title, &mime);
    if matches!(kind, "pdf" | "image" | "other") {
        return Ok(Json(json!({ "kind": kind })));
    }
    let path = state.cfg.paths.data_dir.join(&doc.path);
    let missing = || {
        Ok(Json(json!({
            "kind": kind,
            "note": tr(
                "File not found on disk. Run a sync.",
                "Fichier introuvable sur le disque. Lance une synchronisation.",
            ),
        })))
    };
    let size = match tokio::fs::metadata(&path).await {
        Ok(meta) => meta.len() as usize,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return missing(),
        Err(e) => return Err(AppError::internal(format!("{}: {e}", path.display()))),
    };
    let limit = if matches!(kind, "markdown" | "text" | "csv") {
        documents_view::MAX_TEXT_BYTES * 4
    } else {
        documents_view::MAX_RENDER_BYTES
    };
    if size > limit {
        return Ok(Json(json!({
            "kind": kind,
            "note": documents_view::too_large_note(),
        })));
    }
    // Take a render slot before loading the file, so waiting requests do not hold blobs in memory.
    let Some(permit) = documents_view::render_slot(std::time::Duration::from_secs(5)).await else {
        return Err(AppError::unavailable(tr(
            "Preview is busy. Try again in a moment.",
            "Aperçu occupé. Réessaie dans un instant.",
        )));
    };
    let bytes = match tokio::fs::read(&path).await {
        Ok(bytes) => bytes,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return missing(),
        Err(e) => return Err(AppError::internal(format!("{}: {e}", path.display()))),
    };
    let kind_owned = kind.to_string();
    let title_owned = doc.title.clone();
    let known = if kind == "markdown" {
        Some(notes::link_names(&state.pool, &String::from_utf8_lossy(&bytes)).await?)
    } else {
        None
    };
    let rendered = tokio::time::timeout(
        std::time::Duration::from_secs(10),
        tokio::task::spawn_blocking(move || {
            // The permit lives as long as the parser, even after the timeout below gives up on it.
            let _permit = permit;
            documents_view::render(&kind_owned, &title_owned, &bytes, known.as_ref())
        }),
    )
    .await
    .map_err(|_| {
        AppError::unavailable(tr(
            "Preview is taking too long. Download the file.",
            "L’aperçu prend trop de temps. Télécharge le fichier.",
        ))
    })?
    .map_err(AppError::internal)?;
    match rendered {
        Ok(value) => Ok(Json(value)),
        Err(message) => Ok(Json(json!({ "kind": kind, "note": message }))),
    }
}

impl From<SourceError> for AppError {
    fn from(e: SourceError) -> Self {
        match e {
            SourceError::Invalid(m) => AppError::bad(m),
            SourceError::Duplicate(id) => AppError {
                status: StatusCode::CONFLICT,
                message: if id > 0 {
                    tr!(
                        "this source already exists (#{id})",
                        "cette source existe déjà (#{id})"
                    )
                } else {
                    tr("this source already exists", "cette source existe déjà").into()
                },
            },
            // The only 428 of the API: ask, then send again with `confirm`.
            SourceError::Unrelated => AppError {
                status: StatusCode::PRECONDITION_REQUIRED,
                message: e.to_string(),
            },
            SourceError::NotFound => AppError::not_found(),
            SourceError::Internal(e) => AppError::internal(e),
        }
    }
}

/// Longest time a web request waits for a sync before answering "running".
const SYNC_WAIT: std::time::Duration = std::time::Duration::from_secs(90);

fn outcome_json(kind: &str, o: &helvyx_ingest::SyncOutcome) -> Value {
    json!({
        "status": if o.error.is_some() { "error" } else { "ok" },
        "new": o.new,
        "updated": o.updated,
        "skipped": o.skipped,
        "failed": o.failed,
        "warning": o.warning,
        "error": o.error.as_deref().map(helvyx_ingest::manage::mask_urls),
        "error_info": o
            .error
            .as_deref()
            .map(|e| helvyx_core::syncerr::explain(kind, &helvyx_ingest::manage::mask_urls(e))),
    })
}

fn sync_busy() -> AppError {
    AppError {
        status: StatusCode::CONFLICT,
        message: tr(
            "a sync is already running",
            "une synchronisation est déjà en cours",
        )
        .into(),
    }
}

/// Sync the given sources in a background task (so it finishes even if the
/// client goes away) and wait up to [`SYNC_WAIT`] for the summary.
async fn run_sync(
    state: &AppState,
    sources: Vec<Source>,
) -> Result<Option<Vec<(i64, String, Value)>>, AppError> {
    // Shared with the scheduler's sync_all: a web sync never overlaps it.
    let guard = state.engine.try_lock_sync().ok_or_else(sync_busy)?;
    let engine = state.engine.clone();
    let tx = state.tx.clone();
    let task = tokio::spawn(async move {
        let outcomes = engine.sync_sources_locked(&guard, &sources).await;
        let out = sources
            .into_iter()
            .zip(outcomes)
            .map(|(s, outcome)| (s.id, s.name, outcome_json(&s.kind, &outcome)))
            .collect();
        // Release the lock before the caller can see the result, so a request
        // sent right after this response never meets a still-held lock (409).
        drop(guard);
        let _ = tx.send("refresh".into());
        out
    });
    match tokio::time::timeout(SYNC_WAIT, task).await {
        Ok(Ok(out)) => Ok(Some(out)),
        Ok(Err(e)) => Err(AppError::internal(e)),
        Err(_) => Ok(None),
    }
}

fn running_json() -> Value {
    json!({ "status": "running", "new": 0, "updated": 0, "skipped": 0, "failed": 0, "error": null })
}

async fn list_sources(State(state): State<AppState>) -> Result<Json<Vec<SourceView>>, AppError> {
    let mut views = manage::list_views(&state.pool).await?;
    let (_, _, next) =
        schedule::status(&state.pool, &state.cfg.sync, state.notifier.timezone()).await?;
    for v in &mut views {
        v.next_sync_at = v.enabled.then(|| next.trunc_subsecs(0).into());
    }
    Ok(Json(views))
}

async fn sync_settings_json(state: &AppState) -> Result<Value, AppError> {
    let (settings, last, next) =
        schedule::status(&state.pool, &state.cfg.sync, state.notifier.timezone()).await?;
    let fmt = |d: DateTime<Utc>| d.to_rfc3339_opts(chrono::SecondsFormat::Secs, true);
    Ok(json!({
        "settings": settings,
        "status": {
            "last_full_sync_at": last.map(fmt),
            "next_sync_at": fmt(next),
            "running": state.engine.is_syncing(),
        }
    }))
}

async fn get_sync_settings(State(state): State<AppState>) -> Result<Json<Value>, AppError> {
    Ok(Json(sync_settings_json(&state).await?))
}

async fn put_sync_settings(
    State(state): State<AppState>,
    body: Result<Json<schedule::SyncSettingsPatch>, axum::extract::rejection::JsonRejection>,
) -> Result<Json<Value>, AppError> {
    let Json(patch) = body.map_err(|_| {
        AppError::bad(tr(
            "invalid sync settings",
            "réglages de synchronisation invalides",
        ))
    })?;
    let current = schedule::load_settings(&state.pool, &state.cfg.sync).await?;
    let next = current.patched(patch).map_err(AppError::bad)?;
    schedule::save_settings(&state.pool, &next).await?;
    let _ = state.tx.send("refresh".into());
    Ok(Json(sync_settings_json(&state).await?))
}

async fn source_folders(State(state): State<AppState>) -> Json<Value> {
    let roots = &state.cfg.sources.local_roots;
    Json(json!({
        "configured": !roots.is_empty(),
        "folders": manage::folder_choices(roots),
    }))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct CreateSourceReq {
    kind: String,
    name: String,
    #[serde(default)]
    url: Option<String>,
    #[serde(default)]
    path: Option<String>,
    /// CalDAV and WebDAV only. The password goes to its own file; neither is returned or logged.
    #[serde(default)]
    username: Option<String>,
    #[serde(default)]
    password: Option<String>,
    #[serde(default)]
    category: Option<String>,
    /// Run a first sync right away (default true).
    #[serde(default)]
    sync: Option<bool>,
}

async fn create_source(
    State(state): State<AppState>,
    body: Result<Json<CreateSourceReq>, axum::extract::rejection::JsonRejection>,
) -> Result<(StatusCode, Json<Value>), AppError> {
    let Json(req) = body.map_err(|_| AppError::bad(tr("invalid request", "requête invalide")))?;
    let input = SourceInput {
        url: req.url,
        path: req.path,
        username: req.username,
        password: req.password,
        category: req.category,
    };
    let id = manage::add(
        &state.pool,
        &state.cfg.paths.data_dir,
        &req.name,
        &req.kind,
        &input,
        state.cfg.sources.allow_private_ics,
        Some(&state.cfg.sources.local_roots),
    )
    .await?;
    // Never log the URL: only id and kind.
    tracing::info!("source #{id} ({}) added from the web UI", req.kind);
    let _ = state.tx.send("refresh".into());

    let mut sync = Value::Null;
    if req.sync.unwrap_or(true) {
        let source: Source = sqlx::query_as("SELECT * FROM sources WHERE id = $1")
            .bind(id)
            .fetch_one(&state.pool)
            .await?;
        sync = match run_sync(&state, vec![source]).await {
            Ok(Some(mut out)) => out.pop().map(|r| r.2).unwrap_or(Value::Null),
            Ok(None) => running_json(),
            // Another sync is running: the source is saved, it will be
            // picked up by the next one. Any other failure is a real error.
            Err(e) if e.status == StatusCode::CONFLICT => json!({ "status": "queued" }),
            // The source is saved: report the failed first sync, don't 500.
            Err(e) => {
                tracing::error!("first sync of source #{id} failed: {}", e.message);
                json!({
                    "status": "error", "new": 0, "updated": 0, "skipped": 0, "failed": 0,
                    "error": tr(
                        "internal error during the first sync",
                        "erreur interne pendant la première synchronisation",
                    ),
                })
            }
        };
    }
    let view = manage::view(&state.pool, id).await?;
    Ok((
        StatusCode::CREATED,
        Json(json!({ "source": view, "sync": sync })),
    ))
}

#[derive(Deserialize)]
struct TestSourceReq {
    kind: String,
    config: SourceInput,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct DiscoverReq {
    url: String,
    username: String,
    password: String,
}

/// The calendars of a CalDAV account; the user then adds the ones they want.
async fn discover_calendars(
    State(state): State<AppState>,
    body: Result<Json<DiscoverReq>, axum::extract::rejection::JsonRejection>,
) -> Result<Json<Vec<Calendar>>, AppError> {
    // The rejection text could quote the body, password included.
    let Json(req) = body.map_err(|_| AppError::bad(tr("invalid request", "requête invalide")))?;
    let input = SourceInput {
        url: Some(req.url),
        username: Some(req.username),
        password: Some(req.password),
        ..Default::default()
    };
    Ok(Json(manage::discover_calendars(&state.cfg, &input).await?))
}

/// Try a source before adding it: one bounded read, nothing is stored.
/// A refused setting is a 400; a source that does not answer is `ok: false`.
async fn test_source(
    State(state): State<AppState>,
    body: Result<Json<TestSourceReq>, axum::extract::rejection::JsonRejection>,
) -> Result<Json<manage::TestReport>, AppError> {
    // The rejection text could quote the body, password included.
    let Json(req) = body.map_err(|_| AppError::bad(tr("invalid request", "requête invalide")))?;
    Ok(Json(
        manage::test_source(&state.cfg, &req.kind, &req.config).await?,
    ))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct UpdateSourceReq {
    #[serde(default)]
    name: Option<String>,
    /// `null` clears the category; absent leaves it unchanged.
    #[serde(default, with = "double_option")]
    category: Option<Option<String>>,
    #[serde(default)]
    enabled: Option<bool>,
    /// A DESIGN.md palette hue, or `null` for the automatic colour; absent leaves it unchanged.
    #[serde(default, with = "double_option")]
    color: Option<Option<i64>>,
}

mod double_option {
    use serde::{Deserialize, Deserializer};
    pub fn deserialize<'de, D: Deserializer<'de>, T: Deserialize<'de>>(
        d: D,
    ) -> Result<Option<Option<T>>, D::Error> {
        Ok(Some(Option::deserialize(d)?))
    }
}

async fn update_source(
    State(state): State<AppState>,
    Path(id): Path<i64>,
    body: Result<Json<UpdateSourceReq>, axum::extract::rejection::JsonRejection>,
) -> Result<Json<SourceView>, AppError> {
    let Json(req) = body.map_err(|_| AppError::bad(tr("invalid request", "requête invalide")))?;
    manage::update(
        &state.pool,
        id,
        req.name.as_deref(),
        req.category.as_ref().map(|c| c.as_deref()),
        req.enabled,
        req.color,
    )
    .await?;
    let _ = state.tx.send("refresh".into());
    Ok(Json(manage::view(&state.pool, id).await?))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ReplaceSourceReq {
    url: Option<String>,
    username: Option<String>,
    password: Option<String>,
    #[serde(default)]
    confirm: bool,
}

/// New link or password for a source, which keeps its items. Absent or empty fields stay as
/// they are; 428 when the new address looks like another source and `confirm` is not set.
async fn replace_source(
    State(state): State<AppState>,
    Path(id): Path<i64>,
    body: Result<Json<ReplaceSourceReq>, axum::extract::rejection::JsonRejection>,
) -> Result<Json<SourceView>, AppError> {
    // The rejection text could quote the body, password included.
    let Json(req) = body.map_err(|_| AppError::bad(tr("invalid request", "requête invalide")))?;
    let input = SourceInput {
        url: req.url,
        username: req.username,
        password: req.password,
        ..Default::default()
    };
    // No sync may read half of the change, or store the old feed's validators after it.
    let guard = state.engine.try_lock_sync().ok_or_else(sync_busy)?;
    let (cfg, pool) = (state.cfg.clone(), state.pool.clone());
    // In a task: it finishes even if the client goes away.
    tokio::spawn(async move {
        let _guard = guard;
        manage::replace(&cfg, &pool, id, input, req.confirm).await
    })
    .await
    .map_err(AppError::internal)??;
    tracing::info!("source #{id}: link replaced from the web UI");
    let _ = state.tx.send("refresh".into());
    Ok(Json(manage::view(&state.pool, id).await?))
}

async fn delete_source(
    State(state): State<AppState>,
    Path(id): Path<i64>,
) -> Result<Json<Value>, AppError> {
    let (name, items) = manage::remove(&state.pool, &state.cfg.paths.data_dir, id).await?;
    tracing::info!("source #{id} removed from the web UI ({items} items)");
    let _ = state.tx.send("refresh".into());
    Ok(Json(
        json!({ "ok": true, "id": id, "name": name, "items_removed": items }),
    ))
}

async fn sync_source(
    State(state): State<AppState>,
    Path(id): Path<i64>,
) -> Result<Json<Value>, AppError> {
    let source: Source = sqlx::query_as("SELECT * FROM sources WHERE id = $1")
        .bind(id)
        .fetch_optional(&state.pool)
        .await?
        .ok_or_else(AppError::not_found)?;
    let sync = match run_sync(&state, vec![source]).await? {
        Some(mut out) => out.pop().map(|r| r.2).unwrap_or(Value::Null),
        None => running_json(),
    };
    Ok(Json(
        json!({ "source": manage::view(&state.pool, id).await?, "sync": sync }),
    ))
}

async fn sync_all_sources(State(state): State<AppState>) -> Result<Json<Value>, AppError> {
    let sources: Vec<Source> =
        sqlx::query_as("SELECT * FROM sources WHERE enabled = true ORDER BY id")
            .fetch_all(&state.pool)
            .await?;
    let count = sources.len();
    let Some(out) = run_sync(&state, sources).await? else {
        return Ok(Json(
            json!({ "status": "running", "sources": count, "results": [] }),
        ));
    };
    let mut totals = json!({ "new": 0, "updated": 0, "skipped": 0, "failed": 0, "errors": 0 });
    for (_, _, r) in &out {
        for k in ["new", "updated", "skipped", "failed"] {
            totals[k] = json!(totals[k].as_i64().unwrap_or(0) + r[k].as_i64().unwrap_or(0));
        }
        if r["status"] == "error" {
            totals["errors"] = json!(totals["errors"].as_i64().unwrap_or(0) + 1);
        }
    }
    let results: Vec<Value> = out
        .into_iter()
        .map(|(id, name, sync)| json!({ "source_id": id, "name": name, "sync": sync }))
        .collect();
    Ok(Json(
        json!({ "status": "done", "sources": count, "results": results, "totals": totals }),
    ))
}

async fn list_categories(State(state): State<AppState>) -> Result<Json<Vec<Category>>, AppError> {
    let rows: Vec<Category> = sqlx::query_as("SELECT * FROM categories ORDER BY sort, name")
        .fetch_all(&state.pool)
        .await?;
    Ok(Json(rows))
}

#[derive(Deserialize)]
struct NotificationsQuery {
    limit: Option<i64>,
    status: Option<String>,
}

fn notification_json(n: Notification) -> Value {
    let tags: Vec<&str> = n
        .tags
        .as_deref()
        .unwrap_or("")
        .split(',')
        .map(str::trim)
        .filter(|t| !t.is_empty())
        .collect();
    json!({
        "id": n.id,
        "kind": n.kind,
        "task_id": n.task_id,
        "item_id": n.item_id,
        "title": n.title,
        "body": n.body,
        "priority": n.priority,
        "tags": tags,
        "click": n.click,
        "channel": n.channel,
        "status": n.status,
        "error": n.error,
        "attempts": n.attempts,
        "scheduled_at": n.scheduled_at,
        "sent_at": n.sent_at,
        "created_at": n.created_at,
    })
}

async fn list_notifications(
    State(state): State<AppState>,
    Query(q): Query<NotificationsQuery>,
) -> Result<Json<Vec<Value>>, AppError> {
    let limit = q.limit.unwrap_or(50).clamp(1, 200);
    let status = q.status.as_deref().unwrap_or("all");
    if !matches!(
        status,
        "all" | "pending" | "sending" | "sent" | "failed" | "skipped"
    ) {
        return Err(AppError::bad(tr(
            "unknown status (all, pending, sent, failed, skipped)",
            "statut inconnu (all, pending, sent, failed, skipped)",
        )));
    }
    let rows: Vec<Notification> = sqlx::query_as(
        "SELECT * FROM notifications WHERE ($1 = 'all' OR status = $2)
         ORDER BY COALESCE(sent_at, created_at) DESC, id DESC LIMIT $3",
    )
    .bind(status)
    .bind(status)
    .bind(limit)
    .fetch_all(&state.pool)
    .await?;
    Ok(Json(rows.into_iter().map(notification_json).collect()))
}

async fn test_notification(State(state): State<AppState>) -> Result<Json<Value>, AppError> {
    let notice = helvyx_ingest::test_notice(&state.cfg.server.base_url);
    match helvyx_ingest::send_now(&state.pool, &state.notifier, "test", &notice).await {
        Ok((id, delivery)) => {
            let _ = state.tx.send("refresh".into());
            Ok(Json(
                json!({ "ok": true, "id": id, "channels": delivery.channels }),
            ))
        }
        Err(e) => {
            let _ = state.tx.send("refresh".into());
            tracing::warn!("test notification failed: {e}");
            Err(AppError::bad_gateway(tr!(
                "send failed: {e}",
                "échec de l'envoi : {e}"
            )))
        }
    }
}

async fn notification_settings_json(state: &AppState) -> Result<Value, AppError> {
    let (pending,): (i64,) =
        sqlx::query_as("SELECT count(*) FROM notifications WHERE status = 'pending'")
            .fetch_one(&state.pool)
            .await?;
    let (last_sent,): (Option<Stamp>,) =
        sqlx::query_as("SELECT max(sent_at) FROM notifications WHERE status = 'sent'")
            .fetch_one(&state.pool)
            .await?;
    let cfg = state.notifier.config();
    Ok(json!({
        "settings": state.notifier.settings(),
        "status": {
            "ntfy_configured": state.notifier.ntfy_configured(),
            "ntfy_url": cfg.ntfy_url.trim_end_matches('/'),
            "ntfy_token_set": state.notifier.ntfy_token_set(),
            "timezone": state.notifier.timezone().name(),
            "quiet_now": state.notifier.quiet(),
            "pending": pending,
            "last_sent_at": last_sent,
        }
    }))
}

async fn get_notification_settings(State(state): State<AppState>) -> Result<Json<Value>, AppError> {
    Ok(Json(notification_settings_json(&state).await?))
}

async fn put_notification_settings(
    State(state): State<AppState>,
    body: Result<Json<NotificationSettingsPatch>, axum::extract::rejection::JsonRejection>,
) -> Result<Json<Value>, AppError> {
    let Json(patch) =
        body.map_err(|_| AppError::bad(tr("invalid settings", "réglages invalides")))?;
    let next = state
        .notifier
        .settings()
        .patched(patch)
        .map_err(AppError::bad)?;
    notifications::save_settings(&state.pool, &next).await?;
    state.notifier.apply_settings(&next);
    let _ = state.tx.send("refresh".into());
    Ok(Json(notification_settings_json(&state).await?))
}

#[derive(Deserialize)]
struct ActionRequest {
    token: String,
}

async fn notification_action(
    State(state): State<AppState>,
    body: Result<Json<ActionRequest>, axum::extract::rejection::JsonRejection>,
) -> Result<Json<Value>, AppError> {
    // Public route: limit token guessing before touching the database.
    if !state.action_limiter.allow() {
        return Err(AppError::too_many(tr(
            "too many requests: try again in a minute",
            "trop de requêtes : réessaie dans une minute",
        )));
    }
    let Json(req) = body.map_err(|_| AppError::bad(tr("invalid request", "requête invalide")))?;
    let Some((target, action)) =
        notifications::redeem_action_token(&state.pool, &req.token).await?
    else {
        return Err(AppError {
            status: StatusCode::FORBIDDEN,
            message: tr(
                "link expired or already used: open Helvyx",
                "lien expiré ou déjà utilisé : ouvre Helvyx",
            )
            .into(),
        });
    };
    let task_id = match target {
        notifications::ActionTarget::Task(id) => id,
        notifications::ActionTarget::Event(id, start) => {
            let message = events::push_button(&state.pool, id, start, &action).await?;
            let _ = state.tx.send("refresh".into());
            return Ok(Json(
                json!({ "ok": true, "event_id": id, "message": message }),
            ));
        }
    };
    let task: Option<Task> = sqlx::query_as(AssertSqlSafe(format!(
        "{} WHERE id = $1",
        tasks::TASK_SELECT
    )))
    .bind(task_id)
    .fetch_optional(&state.pool)
    .await?;
    let Some(task) = task else {
        return Err(AppError::not_found());
    };
    // A button on a closed task is refused, even « Terminé » on a done one.
    task.state().require_active()?;
    let message = match action.as_str() {
        notifications::ACTION_COMPLETE => {
            tasks::complete(&state.pool, state.notifier.timezone(), &task).await?;
            tr!("Done: {}", "Terminé : {}", task.title)
        }
        notifications::ACTION_POSTPONE => {
            let tz = state.notifier.timezone();
            let next = postponed_due(task.due_at.as_deref(), Utc::now(), tz);
            tasks::reschedule_to(&state.pool, tz, &task, next).await?;
            tr!(
                "Rescheduled to the next day: {}",
                "Reporté d'un jour : {}",
                task.title
            )
        }
        notifications::ACTION_SNOOZE_HOUR | notifications::ACTION_SNOOZE_TOMORROW => {
            let tz = state.notifier.timezone();
            let preset = if action == notifications::ACTION_SNOOZE_HOUR {
                Snooze::Hour
            } else {
                Snooze::Tomorrow
            };
            let status = transition(&task.state(), TaskAction::Snooze, Utc::now())?;
            snooze_until(&state.pool, task_id, status, preset.target(Utc::now(), tz)).await?;
            tr!(
                "Reminder {}: {}",
                "Rappel {} : {}",
                preset.label(),
                task.title
            )
        }
        _ => {
            return Err(AppError::bad(tr("unknown action", "action inconnue")));
        }
    };
    cancel_pending_task_reminders(&state.pool, task_id).await?;
    tracing::info!("notification action {action} on task {task_id}");
    let _ = state.tx.send("refresh".into());
    Ok(Json(
        json!({ "ok": true, "task_id": task_id, "message": message }),
    ))
}

/// Cleanup delays (#54): effective values, plus the config.toml defaults.
async fn defaults_json(state: &AppState) -> Result<Value, AppError> {
    let effective = helvyx_core::cleanup::load(&state.pool, &state.cfg.cleanup)
        .await
        .map_err(AppError::internal)?;
    let mut out = effective.to_json();
    out["defaults"] = serde_json::to_value(&state.cfg.cleanup).map_err(AppError::internal)?;
    Ok(out)
}

async fn get_defaults(State(state): State<AppState>) -> Result<Json<Value>, AppError> {
    Ok(Json(defaults_json(&state).await?))
}

/// Set some cleanup delays. `null` gives a key back to its config.toml default.
/// Every key is checked before anything is written.
async fn put_defaults(
    State(state): State<AppState>,
    Json(body): Json<serde_json::Map<String, Value>>,
) -> Result<Json<Value>, AppError> {
    let mut changes: Vec<(String, Option<i64>)> = Vec::with_capacity(body.len());
    for (key, value) in body {
        if !helvyx_core::cleanup::KEYS.contains(&key.as_str()) {
            return Err(AppError::bad(tr!(
                "unknown setting: {key}",
                "réglage inconnu : {key}"
            )));
        }
        if value.is_null() {
            changes.push((key, None));
            continue;
        }
        let days = value.as_i64().ok_or_else(|| {
            AppError::bad(tr(
                "delay must be a whole number of days",
                "le délai doit être un nombre entier de jours",
            ))
        })?;
        helvyx_core::cleanup::CleanupSettings::check(&key, days).map_err(AppError::bad)?;
        changes.push((key, Some(days)));
    }
    helvyx_core::cleanup::apply_changes(&state.pool, &changes)
        .await
        .map_err(AppError::internal)?;
    let _ = state.tx.send("refresh".into());
    Ok(Json(defaults_json(&state).await?))
}

async fn get_settings(State(state): State<AppState>) -> Result<Json<Value>, AppError> {
    let rows: Vec<(String, String)> = sqlx::query_as("SELECT key, value FROM settings")
        .fetch_all(&state.pool)
        .await?;
    let mut map = serde_json::Map::new();
    for (k, v) in rows {
        let parsed: Value = serde_json::from_str(&v).unwrap_or(Value::String(v));
        map.insert(k, parsed);
    }
    Ok(Json(Value::Object(map)))
}

async fn put_settings(
    State(state): State<AppState>,
    Json(body): Json<serde_json::Map<String, Value>>,
) -> Result<Json<Value>, AppError> {
    // Validate every key before writing any of them.
    let mut writes = Vec::with_capacity(body.len());
    for (k, v) in body {
        let v = if k == "sync_interval_minutes" {
            let minutes = v.as_i64().ok_or_else(|| {
                AppError::bad(tr(
                    "sync interval must be a whole number of minutes",
                    "la fréquence de synchro doit être un nombre entier de minutes",
                ))
            })?;
            json!(helvyx_core::config::clamp_sync_interval(minutes))
        } else {
            v
        };
        writes.push((
            k,
            serde_json::to_string(&v).unwrap_or_else(|_| "null".into()),
        ));
    }
    for (k, text) in writes {
        db::set_setting(&state.pool, &k, &text).await?;
    }
    Ok(Json(json!({ "ok": true })))
}

async fn stream(
    State(state): State<AppState>,
) -> Sse<impl futures::Stream<Item = Result<SseEvent, Infallible>>> {
    let rx = state.tx.subscribe();
    // Ends the stream on shutdown (also when it already started).
    let mut stop = state.shutdown.subscribe();
    let stopped = async move {
        let _ = stop.wait_for(|down| *down).await;
    };
    let stream = BroadcastStream::new(rx)
        .filter_map(|msg| async move {
            match msg {
                Ok(m) => Some(Ok(SseEvent::default().event("refresh").data(m))),
                Err(_) => None,
            }
        })
        .take_until(stopped);
    Sse::new(stream).keep_alive(KeepAlive::default())
}

/// Compare secrets without an early exit on the first differing byte.
fn constant_time_eq(a: &[u8], b: &[u8]) -> bool {
    let mut diff = (a.len() ^ b.len()) as u64;
    for i in 0..a.len().max(b.len()) {
        let x = a.get(i).copied().unwrap_or(0);
        let y = b.get(i).copied().unwrap_or(0);
        diff |= (x ^ y) as u64;
    }
    diff == 0 && !b.is_empty()
}

async fn calendar_feed(
    State(state): State<AppState>,
    Path(token): Path<String>,
) -> Result<Response, AppError> {
    // An empty configured token must never match (defensive: the feed stays closed).
    let expected = state.cfg.calendar.token.as_bytes();
    if expected.is_empty() || !constant_time_eq(token.as_bytes(), expected) {
        return Err(AppError::not_found());
    }
    // Manual and synced events, except the ones hidden locally.
    let rows: Vec<Event> = sqlx::query_as(AssertSqlSafe(format!("SELECT {} FROM events WHERE NOT hidden AND trashed_at IS NULL AND NOT purged ORDER BY start_at, id", events::EVENT_COLUMNS)))
        .fetch_all(&state.pool)
        .await?;
    // A moved occurrence (`<master>#<stamp>`) is exported only while its master is live.
    let live: std::collections::HashSet<String> = rows.iter().map(|e| e.uid.clone()).collect();
    let mut events = Vec::new();
    for e in rows {
        let (master, moved) = helvyx_core::ics::split_moved_uid(&e.uid);
        if moved.is_some() && !live.contains(master) {
            continue;
        }
        let excluded = helvyx_core::recurrence::parse_exdates(e.exdates.as_deref());
        events.push(helvyx_core::ics::IcsEvent {
            uid: e.uid,
            title: e.title,
            description: e.description,
            location: e.location,
            start: e.start_at.at(),
            end: e.end_at.map(|d| d.at()),
            all_day: e.all_day,
            rrule: e.rrule,
            rrule_tz: e.rrule_tz.and_then(|zone| zone.parse().ok()),
            rdates: helvyx_core::recurrence::parse_exdates(e.rdates.as_deref()).instants,
            has_rdate: e.has_rdate,
            cancelled: false,
            recurrence_id: None,
            recurrence_is_date: false,
            sequence: 0,
            exdates: excluded.instants,
            exdate_days: excluded.days,
        });
    }
    let body = helvyx_core::ics::calendar("Helvyx", &events, state.notifier.timezone());
    Ok((
        [(header::CONTENT_TYPE, "text/calendar; charset=utf-8")],
        body,
    )
        .into_response())
}

pub async fn build_state(cfg: Config) -> anyhow::Result<AppState> {
    helvyx_core::lang::set_default(cfg.lang);
    let cfg = Arc::new(cfg);
    let pool = db::connect(&cfg).await?;
    // Passwords stored in the database by older versions. A failure is not
    // fatal: such a source still syncs, and the next start tries again.
    match helvyx_ingest::dav_secret::move_out_of_database(&pool, &cfg.paths.data_dir).await {
        Ok(0) => {}
        Ok(n) => tracing::info!(
            "{}",
            tr!(
                "source passwords moved out of the database: {n}",
                "{n} mot(s) de passe de source sorti(s) de la base"
            )
        ),
        Err(e) => tracing::warn!("moving source passwords out of the database failed: {e}"),
    }
    // Crash recovery: a push claimed before a crash/restart is marked failed,
    // never re-sent automatically (it may already be on the phone).
    match notifications::fail_interrupted_sends(&pool).await {
        Ok(0) => {}
        Ok(n) => tracing::warn!(
            "{}",
            tr!(
                "interrupted notifications marked as failed: {n}",
                "{n} notification(s) interrompue(s) marquée(s) en échec"
            )
        ),
        Err(e) => tracing::warn!("notification crash recovery failed: {e}"),
    }
    let (tx, _) = broadcast::channel(128);
    let notifier = Notifier::from_config(&cfg);
    // Runtime settings saved from the UI override config.toml defaults.
    match notifications::load_settings(&pool, &cfg.notifications).await {
        Ok(settings) => notifier.apply_settings(&settings),
        Err(e) => tracing::warn!("loading notification settings failed: {e}"),
    }
    let engine = Arc::new(Engine::new(
        cfg.clone(),
        pool.clone(),
        notifier.clone(),
        tx.clone(),
    ));
    let action_limiter = Arc::new(RateLimiter::new(
        ACTION_RATE_PER_MINUTE,
        std::time::Duration::from_secs(60),
    ));
    let login_limiter = Arc::new(RateLimiter::new(
        LOGIN_FAILURES_PER_MINUTE,
        std::time::Duration::from_secs(60),
    ));
    let (shutdown, _) = watch::channel(false);
    let enrichment = Arc::new(enrichment::Enrichment::new(&cfg));
    Ok(AppState {
        cfg,
        pool,
        tx,
        notifier,
        engine,
        action_limiter,
        login_limiter,
        shutdown: Arc::new(shutdown),
        enrichment,
    })
}

/// Refresh the open pages when another process (the CLI) changes the data. Ends on shutdown.
pub async fn listen_for_refresh(state: AppState) {
    // A connection of its own: a listener keeps it for good, and `state.pool` is for requests.
    let pool = PgPoolOptions::new()
        .max_connections(1)
        .acquire_timeout(std::time::Duration::from_secs(10))
        .connect_lazy_with((*state.pool.connect_options()).clone());
    let forward = async {
        loop {
            let Err(e) = forward_refreshes(&pool, &state.tx).await;
            tracing::warn!("listening for refreshes failed, trying again: {e}");
            tokio::time::sleep(std::time::Duration::from_secs(1)).await;
        }
    };
    let mut stop = state.shutdown.subscribe();
    tokio::select! {
        _ = stop.wait_for(|down| *down) => {}
        () = forward => {}
    }
}

async fn forward_refreshes(
    pool: &PgPool,
    tx: &broadcast::Sender<String>,
) -> Result<Infallible, sqlx::Error> {
    let mut listener = PgListener::connect_with(pool).await?;
    listener.listen(db::REFRESH_CHANNEL).await?;
    loop {
        // Also right after LISTEN, and on `None` (connection lost, then made again):
        // a notification sent while nobody listened is gone.
        let _ = tx.send("refresh".into());
        if listener.try_recv().await?.is_none() {
            // A connection that keeps dropping must not flood the pages.
            tokio::time::sleep(std::time::Duration::from_secs(1)).await;
        }
    }
}

#[allow(dead_code)]
async fn annotations_for(pool: &PgPool, doc: i64) -> Result<Vec<Annotation>, sqlx::Error> {
    sqlx::query_as("SELECT * FROM annotations WHERE document_id = $1 ORDER BY page, id")
        .bind(doc)
        .fetch_all(pool)
        .await
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The page reloads once per cache name, so both files must carry the same one.
    #[test]
    fn service_worker_and_page_share_the_cache_name() {
        let name = |source: &str, declaration: &str, quote: char| {
            let start = source.find(declaration).unwrap() + declaration.len();
            source[start..].split(quote).next().unwrap().to_owned()
        };
        assert_eq!(
            name(include_str!("../assets/sw.js"), "const CACHE = '", '\''),
            name(app_js::APP_JS, "const PWA_CACHE_VERSION = \"", '"'),
        );
    }

    #[test]
    fn logged_paths_hide_the_calendar_token() {
        assert_eq!(log_path("/cal/s3cr3t/helvyx.ics"), "/cal/***/helvyx.ics");
        assert_eq!(log_path("/cal/s3cr3t"), "/cal/***");
        assert_eq!(log_path("/api/items"), "/api/items");
        assert!(!log_path("/cal/s3cr3t/helvyx.ics").contains("s3cr3t"));
    }

    #[test]
    fn constant_time_eq_matches_only_equal_secrets() {
        assert!(constant_time_eq(b"abc123", b"abc123"));
        assert!(!constant_time_eq(b"abc124", b"abc123"));
        assert!(!constant_time_eq(b"abc", b"abc123"));
        assert!(!constant_time_eq(b"", b""));
    }

    #[test]
    fn saving_the_ntfy_topic_never_replaces_a_config_it_cannot_read() {
        let dir = std::env::temp_dir().join(format!("helvyx-topic-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("config.toml");
        let topic = || Some("probe".to_string());
        // A typo, then bytes that are not text.
        let typo = b"[server]\nsession_hours = 5\n[calendar\ntoken = \"kept\"\n".as_slice();
        for broken in [typo, b"[server]\nbind = \"\xff\"\n"] {
            std::fs::write(&path, broken).unwrap();
            let refused = store_ntfy_topic(&path, topic());
            assert!(refused.is_err(), "accepted");
            assert_eq!(std::fs::read(&path).unwrap(), broken, "file changed");
        }
        // A readable file keeps its other settings; a missing one is created.
        std::fs::write(&path, "[server]\nsession_hours = 5\n").unwrap();
        store_ntfy_topic(&path, topic()).unwrap();
        let saved = std::fs::read_to_string(&path).unwrap();
        assert!(saved.contains("session_hours = 5") && saved.contains("\"probe\""));
        std::fs::remove_file(&path).unwrap();
        assert_eq!(store_ntfy_topic(&path, topic()).unwrap().0, "probe");
        std::fs::remove_dir_all(dir).unwrap();
    }

    /// The change is held between closing the sessions and its commit: the login has read the old hash by then.
    #[tokio::test]
    async fn an_old_password_opens_no_session_while_it_is_being_changed() {
        let dir = std::env::temp_dir().join(format!("helvyx-passwd-{}", std::process::id()));
        let mut cfg = Config::default();
        cfg.paths.data_dir = dir.clone();
        cfg.database.url = helvyx_core::testdb::url().await;
        cfg.notifications.desktop = false;
        let state = build_state(cfg).await.unwrap();
        let pool = state.pool.clone();
        auth::create_user(&pool, "ana", "test-old-password")
            .await
            .unwrap();
        sqlx::raw_sql(
            "CREATE FUNCTION hold() RETURNS trigger LANGUAGE plpgsql
             AS $$ BEGIN PERFORM pg_advisory_xact_lock(1); RETURN NULL; END $$;
             CREATE TRIGGER hold AFTER DELETE ON sessions
             FOR EACH STATEMENT EXECUTE FUNCTION hold();",
        )
        .execute(&pool)
        .await
        .unwrap();
        let mut gate = pool.begin().await.unwrap();
        sqlx::query("SELECT pg_advisory_xact_lock(1)")
            .execute(&mut *gate)
            .await
            .unwrap();
        let waiting = async |wanted: i64| {
            sqlx::query_scalar::<_, i64>(
                "SELECT count(*) FROM pg_stat_activity
                 WHERE datname = current_database() AND wait_event_type = 'Lock'",
            )
            .fetch_one(&pool)
            .await
            .unwrap()
                >= wanted
        };
        let pause = || tokio::time::sleep(std::time::Duration::from_millis(20));
        let limit = std::time::Duration::from_secs(30);

        let changing = pool.clone();
        let change =
            tokio::spawn(async move { auth::set_password(&changing, "ana", "new-password").await });
        tokio::time::timeout(limit, async {
            while !waiting(1).await {
                pause().await;
            }
        })
        .await
        .expect("the change never reached the gate");
        let request = LoginReq {
            username: "ana".into(),
            password: "test-old-password".into(),
        };
        let attempt = tokio::spawn(login(State(state), Json(request)));
        // It either answers at once or waits for the change.
        tokio::time::timeout(limit, async {
            while !attempt.is_finished() && !waiting(2).await {
                pause().await;
            }
        })
        .await
        .expect("the login neither answered nor waited");
        gate.commit().await.unwrap();
        change.await.unwrap().unwrap();

        assert!(attempt.await.unwrap().is_err(), "old password accepted");
        let live: i64 = sqlx::query_scalar("SELECT count(*) FROM sessions")
            .fetch_one(&pool)
            .await
            .unwrap();
        assert_eq!(live, 0);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn rate_limiter_blocks_after_max_in_window() {
        let limiter = RateLimiter::new(3, std::time::Duration::from_secs(60));
        assert!(limiter.allow() && limiter.allow() && limiter.allow());
        assert!(!limiter.allow());
        limiter.give_back();
        assert!(limiter.allow() && !limiter.allow(), "one place, once");
        let short = RateLimiter::new(1, std::time::Duration::from_millis(1));
        assert!(short.allow());
        std::thread::sleep(std::time::Duration::from_millis(5));
        assert!(short.allow());
    }
}
