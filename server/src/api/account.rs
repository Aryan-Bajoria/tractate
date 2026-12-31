//! Registration, sign-in, and a person's control over their own data.

use axum::Json;
use axum::extract::State;
use axum::http::header::{CONTENT_DISPOSITION, SET_COOKIE};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sqlx::FromRow;

use super::Body;
use crate::auth::{self, Session};
use crate::db::{new_id, now};
use crate::error::{ApiResult, AppError};
use crate::models::{RegisterRequest, User};
use crate::retention;
use crate::state::AppState;

async fn profile(app: &AppState, user_id: &str) -> ApiResult<Json<User>> {
    sqlx::query_as("SELECT id, email, created_at FROM users WHERE id = ?")
        .bind(user_id)
        .fetch_optional(&app.store.db)
        .await?
        .map(Json)
        .ok_or(AppError::Unauthorized)
}

/// Checks a signed-in person's password. Guesses count against the same limit as sign-in attempts, so a
/// borrowed session cannot be used to find the password.
async fn password_matches(app: &AppState, me: &User, password: String) -> ApiResult<bool> {
    app.limiter.attempt(&me.email)?;
    let hash: String = sqlx::query_scalar("SELECT password_hash FROM users WHERE id = ?")
        .bind(&me.id)
        .fetch_one(&app.store.db)
        .await?;
    let matches = auth::verify_password(password, hash).await?;
    if matches {
        app.limiter.clear(&me.email);
    }
    Ok(matches)
}

pub async fn register(State(app): State<AppState>, Body(req): Body<RegisterRequest>) -> ApiResult<Response> {
    if !app.cfg.signup_enabled {
        return Err(AppError::Forbidden("Registration is closed on this server.".into()));
    }
    let email = auth::normalize_email(&req.email)?;
    auth::check_password(&req.password)?;
    let exists = || AppError::conflict("An account with this email already exists. Sign in instead.");
    // Looked up before the slow hash, so that repeated sign-ups for a taken address cost the server little.
    let taken: Option<i64> =
        sqlx::query_scalar("SELECT 1 FROM users WHERE email = ?").bind(&email).fetch_optional(&app.store.db).await?;
    if taken.is_some() {
        return Err(exists());
    }
    let (id, at) = (new_id(), now());
    let created =
        sqlx::query("INSERT INTO users (id, email, password_hash, created_at, last_seen_at) VALUES (?, ?, ?, ?, ?)")
            .bind(&id)
            .bind(&email)
            .bind(auth::hash_password(req.password).await?)
            .bind(&at)
            .bind(&at)
            .execute(&app.store.db)
            .await;
    match created {
        Ok(_) => {}
        Err(sqlx::Error::Database(e)) if e.is_unique_violation() => return Err(exists()),
        Err(e) => return Err(e.into()),
    }
    let cookie = auth::start_session(&app, &id).await?;
    Ok(([(SET_COOKIE, cookie)], profile(&app, &id).await?).into_response())
}

#[derive(Deserialize)]
pub struct Login {
    email: String,
    password: String,
}

pub async fn login(State(app): State<AppState>, Body(req): Body<Login>) -> ApiResult<Response> {
    let email = auth::normalize_email(&req.email).map_err(|_| AppError::WrongLogin)?;
    app.limiter.attempt(&email)?;
    let found: Option<(String, String)> = sqlx::query_as("SELECT id, password_hash FROM users WHERE email = ?")
        .bind(&email)
        .fetch_optional(&app.store.db)
        .await?;
    let (id, hash) = match found {
        Some((id, hash)) => (Some(id), hash),
        None => (None, auth::dummy_hash().await?),
    };
    let verified = auth::verify_password(req.password, hash).await?;
    match id.filter(|_| verified) {
        Some(id) => {
            app.limiter.clear(&email);
            let cookie = auth::start_session(&app, &id).await?;
            Ok(([(SET_COOKIE, cookie)], profile(&app, &id).await?).into_response())
        }
        None => Err(AppError::WrongLogin),
    }
}

pub async fn logout(State(app): State<AppState>, headers: HeaderMap) -> ApiResult<Response> {
    let cookie = auth::end_session(&app, &headers).await?;
    Ok((StatusCode::NO_CONTENT, [(SET_COOKIE, cookie)]).into_response())
}

pub async fn me(State(app): State<AppState>, Session(me): Session) -> ApiResult<Json<User>> {
    profile(&app, &me.id).await
}

#[derive(Deserialize)]
pub struct Update {
    current_password: Option<String>,
    new_password: Option<String>,
}

pub async fn update(State(app): State<AppState>, Session(me): Session, Body(req): Body<Update>) -> ApiResult<Response> {
    let mut cookie = None;
    match (req.current_password, req.new_password) {
        (Some(current), Some(new)) => {
            auth::check_password(&new)?;
            if !password_matches(&app, &me, current).await? {
                return Err(AppError::Forbidden("The current password is incorrect.".into()));
            }
            sqlx::query("UPDATE users SET password_hash = ? WHERE id = ?")
                .bind(auth::hash_password(new).await?)
                .bind(&me.id)
                .execute(&app.store.db)
                .await?;
            // Every existing session ends; this browser gets a fresh one.
            sqlx::query("DELETE FROM sessions WHERE user_id = ?").bind(&me.id).execute(&app.store.db).await?;
            cookie = Some(auth::start_session(&app, &me.id).await?);
        }
        (None, None) => {}
        _ => return Err(AppError::bad("Send both the current and the new password.")),
    }
    let body = profile(&app, &me.id).await?;
    Ok(match cookie {
        Some(cookie) => ([(SET_COOKIE, cookie)], body).into_response(),
        None => body.into_response(),
    })
}

#[derive(Serialize, FromRow)]
struct SessionRow {
    created_at: String,
    expires_at: String,
}

#[derive(Serialize, FromRow)]
struct ProviderRow {
    id: String,
    name: String,
    kind: String,
    base_url: String,
    api_key_ending: Option<String>,
    max_concurrency: i64,
    created_at: String,
}

#[derive(Serialize, FromRow)]
struct ModelRow {
    provider_id: String,
    model: String,
    label: String,
    effort: String,
    enabled: bool,
}

/// The account's data and content as one JSON file. It leaves out the password hash, session tokens and API keys.
pub async fn export(State(app): State<AppState>, Session(me): Session) -> ApiResult<Response> {
    let db = &app.store.db;
    let last_sign_in: String =
        sqlx::query_scalar("SELECT last_seen_at FROM users WHERE id = ?").bind(&me.id).fetch_one(db).await?;
    let sessions: Vec<SessionRow> =
        sqlx::query_as("SELECT created_at, expires_at FROM sessions WHERE user_id = ? ORDER BY created_at")
            .bind(&me.id)
            .fetch_all(db)
            .await?;
    let providers: Vec<ProviderRow> = sqlx::query_as(
        "SELECT id, name, kind, base_url, key_hint AS api_key_ending, max_concurrency, created_at FROM providers
         WHERE user_id = ? ORDER BY created_at",
    )
    .bind(&me.id)
    .fetch_all(db)
    .await?;
    let models: Vec<ModelRow> = sqlx::query_as(
        "SELECT m.provider_id, m.model, m.label, m.effort, m.enabled FROM models m JOIN providers p ON p.id = m.provider_id
         WHERE p.user_id = ? ORDER BY m.created_at",
    )
    .bind(&me.id)
    .fetch_all(db)
    .await?;

    let mut papers = Vec::new();
    for paper in app.store.papers(&me.id).await? {
        let mut versions = Vec::new();
        for v in app.store.versions(&paper.id).await? {
            versions.push(app.store.version(&paper.id, v.seq).await?);
        }
        let sources: Vec<Value> = app
            .store
            .sources(&paper.id)
            .await?
            .into_iter()
            .map(|s| json!({ "record": s.source, "finding": s.finding }))
            .collect();
        papers.push(json!({
            "authors": app.store.authors(&paper.id).await?,
            "versions": versions,
            "runs": app.store.runs(&paper.id).await?,
            "notes": app.store.notes(&paper.id).await?,
            "events": app.store.events_after(&paper.id, 0, i64::MAX).await?,
            "sources": sources,
            "paper": paper,
        }));
    }
    let export = json!({
        "exported_at": now(),
        "account": me,
        "last_sign_in_at": last_sign_in,
        "sessions": sessions,
        "providers": providers,
        "models": models,
        "papers": papers,
    });
    let disposition = format!("attachment; filename=\"{}-data-export.json\"", app.cfg.brand.to_lowercase());
    Ok(([(CONTENT_DISPOSITION, disposition)], Json(export)).into_response())
}

#[derive(Deserialize)]
pub struct Delete {
    password: String,
}

pub async fn delete(
    State(app): State<AppState>,
    Session(me): Session,
    headers: HeaderMap,
    Body(req): Body<Delete>,
) -> ApiResult<Response> {
    if !password_matches(&app, &me, req.password).await? {
        return Err(AppError::Forbidden("The password is incorrect.".into()));
    }
    retention::delete_account(&app, &me.id).await?;
    let cookie = auth::end_session(&app, &headers).await?;
    Ok((StatusCode::NO_CONTENT, [(SET_COOKIE, cookie)]).into_response())
}
