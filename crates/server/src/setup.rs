//! First launch: create the one account from the browser while no user exists.
//! Once an account exists, these routes are closed for good.

use axum::Json;
use axum::extract::State;
use axum::http::{StatusCode, header};
use axum::response::{IntoResponse, Redirect, Response};
use helvyx_core::auth;
use helvyx_core::lang::tr;
use serde_json::{Value, json};

use crate::{AppError, AppState, LoginReq, session_cookie};

/// Page-only CSP: the inline style and script are the whole page; it may only
/// call this server.
const SETUP_CSP: &str = "default-src 'none'; style-src 'self' 'unsafe-inline'; \
     font-src 'self'; script-src 'unsafe-inline'; connect-src 'self'; img-src 'self'; \
     form-action 'self'; base-uri 'none'; frame-ancestors 'none'";

pub(crate) async fn needed(state: &AppState) -> Result<bool, AppError> {
    Ok(auth::user_count(&state.pool).await? == 0)
}

fn closed() -> AppError {
    AppError {
        status: StatusCode::CONFLICT,
        message: tr(
            "an account already exists: sign in",
            "un compte existe déjà : connectez-vous",
        )
        .into(),
    }
}

pub(crate) async fn status(State(state): State<AppState>) -> Result<Json<Value>, AppError> {
    Ok(Json(json!({ "needed": needed(&state).await? })))
}

pub(crate) async fn page(State(state): State<AppState>) -> Result<Response, AppError> {
    if !needed(&state).await? {
        return Ok(Redirect::to("/").into_response());
    }
    Ok((
        [
            (header::CONTENT_TYPE, "text/html; charset=utf-8"),
            (header::CONTENT_SECURITY_POLICY, SETUP_CSP),
            (header::CACHE_CONTROL, "no-store"),
            (header::REFERRER_POLICY, "no-referrer"),
        ],
        include_str!("../assets/setup.html"),
    )
        .into_response())
}

pub(crate) async fn create(
    State(state): State<AppState>,
    Json(req): Json<LoginReq>,
) -> Result<Response, AppError> {
    // Cheap check first: once closed, no argon2 work for any caller.
    if !needed(&state).await? {
        return Err(closed());
    }
    auth::check_username(&req.username)
        .and_then(|_| auth::check_password(&req.password, auth::SETUP_MIN_PASSWORD))
        .map_err(|e| AppError::bad(e.to_string()))?;
    let user = auth::create_first_user(&state.pool, &req.username, &req.password)
        .await?
        .ok_or_else(closed)?;
    let token = auth::create_session(&state.pool, user.id, state.cfg.server.session_hours).await?;
    tracing::info!("first account created from the setup page");
    Ok((
        StatusCode::CREATED,
        [(header::SET_COOKIE, session_cookie(&state.cfg, &token))],
        Json(json!({ "user": user.username })),
    )
        .into_response())
}
