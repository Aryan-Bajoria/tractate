//! A person's model providers and the models they have enabled on each.

use axum::Json;
use axum::extract::{Path, State};
use axum::http::StatusCode;
use llm::ProviderConfig;
use serde::Deserialize;
use serde_json::{Value, json};
use std::sync::Arc;

use super::Body;
use crate::auth::Session;
use crate::db::{new_id, now};
use crate::error::{ApiResult, AppError};
use crate::models::{ModelEntry, Provider, ProviderKind, ProviderTest};
use crate::state::AppState;
use crate::swarm::demo;

const MAX_PROVIDERS: i64 = 20;
const MAX_MODELS_PER_PROVIDER: i64 = 50;
const MAX_CONCURRENCY: i64 = 16;
const DEFAULT_CONCURRENCY: i64 = 4;
const MODEL: &str = "m.id, m.provider_id, m.model, m.label, m.effort, m.enabled";

type ProviderRow = (String, String, String, String, Option<Vec<u8>>, Option<String>, i64);

pub async fn presets(State(app): State<AppState>, _: Session) -> Json<Value> {
    let mut presets = json!(llm::presets());
    if app.cfg.demo_provider {
        let demo = json!({
            "id": "demo",
            "name": "Offline demo",
            "kind": "demo",
            "base_url": "",
            "local": true,
            "needs_key": false,
            "suggested_models": demo::MODELS,
            "note": "Writes placeholder text without calling any model. Use it to try the app before adding a real provider.",
        });
        if let Some(list) = presets.as_array_mut() {
            list.insert(0, demo);
        }
    }
    Json(presets)
}

fn to_provider(row: ProviderRow, models: &[ModelEntry]) -> Provider {
    let (id, name, kind, base_url, api_key, key_hint, max_concurrency) = row;
    Provider {
        models: models.iter().filter(|m| m.provider_id == id).cloned().collect(),
        has_key: api_key.is_some(),
        id,
        name,
        kind,
        base_url,
        key_hint,
        max_concurrency,
    }
}

async fn models_of(app: &AppState, user_id: &str) -> ApiResult<Vec<ModelEntry>> {
    let sql = format!(
        "SELECT {MODEL} FROM models m JOIN providers p ON p.id = m.provider_id WHERE p.user_id = ? ORDER BY m.created_at"
    );
    Ok(sqlx::query_as(sqlx::AssertSqlSafe(sql)).bind(user_id).fetch_all(&app.store.db).await?)
}

async fn row(app: &AppState, user_id: &str, id: &str) -> ApiResult<ProviderRow> {
    sqlx::query_as(
        "SELECT id, name, kind, base_url, api_key, key_hint, max_concurrency FROM providers WHERE id = ? AND user_id = ?",
    )
    .bind(id)
    .bind(user_id)
    .fetch_optional(&app.store.db)
    .await?
    .ok_or(AppError::NotFound)
}

async fn provider(app: &AppState, user_id: &str, id: &str) -> ApiResult<Json<Provider>> {
    Ok(Json(to_provider(row(app, user_id, id).await?, &models_of(app, user_id).await?)))
}

pub async fn list(State(app): State<AppState>, Session(me): Session) -> ApiResult<Json<Vec<Provider>>> {
    let rows: Vec<ProviderRow> = sqlx::query_as(
        "SELECT id, name, kind, base_url, api_key, key_hint, max_concurrency FROM providers WHERE user_id = ? ORDER BY created_at",
    )
    .bind(&me.id)
    .fetch_all(&app.store.db)
    .await?;
    let models = models_of(&app, &me.id).await?;
    Ok(Json(rows.into_iter().map(|row| to_provider(row, &models)).collect()))
}

fn clean_name(name: &str, what: &str, max: usize) -> ApiResult<String> {
    let name = name.trim();
    if name.is_empty() || name.chars().count() > max || name.chars().any(char::is_control) {
        return Err(AppError::bad(format!("Enter a {what} of 1 to {max} characters.")));
    }
    Ok(name.to_owned())
}

/// The key sealed for storage, with the last characters kept apart for display.
fn seal_key(app: &AppState, key: Option<&str>) -> ApiResult<(Option<Vec<u8>>, Option<String>)> {
    let Some(key) = key.map(str::trim).filter(|k| !k.is_empty()) else { return Ok((None, None)) };
    if key.len() > 512 || key.chars().any(char::is_whitespace) {
        return Err(AppError::bad("That does not look like an API key."));
    }
    let hint =
        (key.chars().count() >= 12).then(|| key.chars().rev().take(4).collect::<Vec<_>>().into_iter().rev().collect());
    Ok((Some(app.crypto.seal(key)), hint))
}

/// A client for this provider. Fails if its address is malformed or not allowed.
fn client(
    app: &AppState,
    kind: ProviderKind,
    base_url: &str,
    sealed_key: Option<&[u8]>,
) -> ApiResult<Arc<dyn llm::Provider>> {
    if kind == ProviderKind::Demo {
        if !app.cfg.demo_provider {
            return Err(AppError::bad("The demo provider is turned off on this server."));
        }
        return Ok(Arc::new(demo::Demo { delay: app.cfg.demo_delay }));
    }
    let api_key = match sealed_key {
        Some(sealed) => Some(
            app.crypto
                .open(sealed)
                .ok_or_else(|| AppError::bad("The stored API key could not be read. Enter it again."))?,
        ),
        None => None,
    };
    llm::build(&ProviderConfig {
        kind: if kind == ProviderKind::Anthropic { llm::Kind::Anthropic } else { llm::Kind::OpenAi },
        base_url: base_url.to_owned(),
        api_key,
        allow_private_hosts: app.cfg.allow_private_hosts,
        timeout: app.cfg.llm_timeout,
    })
    .map_err(|e| AppError::bad(e.to_string()))
}

fn concurrency(requested: Option<i64>) -> ApiResult<i64> {
    match requested.unwrap_or(DEFAULT_CONCURRENCY) {
        n if (1..=MAX_CONCURRENCY).contains(&n) => Ok(n),
        _ => Err(AppError::bad(format!("Parallel requests must be between 1 and {MAX_CONCURRENCY}."))),
    }
}

#[derive(Deserialize)]
pub struct Create {
    name: String,
    kind: ProviderKind,
    #[serde(default)]
    base_url: String,
    api_key: Option<String>,
    max_concurrency: Option<i64>,
}

pub async fn create(
    State(app): State<AppState>,
    Session(me): Session,
    Body(req): Body<Create>,
) -> ApiResult<Json<Provider>> {
    let count: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM providers WHERE user_id = ?")
        .bind(&me.id)
        .fetch_one(&app.store.db)
        .await?;
    if count >= MAX_PROVIDERS {
        return Err(AppError::bad(format!("An account can have at most {MAX_PROVIDERS} providers.")));
    }
    let name = clean_name(&req.name, "name", 80)?;
    let base_url = req.base_url.trim().trim_end_matches('/').to_owned();
    let (sealed, hint) =
        if req.kind == ProviderKind::Demo { (None, None) } else { seal_key(&app, req.api_key.as_deref())? };
    client(&app, req.kind, &base_url, sealed.as_deref())?;
    let id = new_id();
    sqlx::query(
        "INSERT INTO providers (id, user_id, name, kind, base_url, api_key, key_hint, max_concurrency, created_at)
         VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?)",
    )
    .bind(&id)
    .bind(&me.id)
    .bind(name)
    .bind(req.kind.as_str())
    .bind(base_url)
    .bind(sealed)
    .bind(hint)
    .bind(concurrency(req.max_concurrency)?)
    .bind(now())
    .execute(&app.store.db)
    .await?;
    provider(&app, &me.id, &id).await
}

#[derive(Deserialize)]
pub struct Update {
    name: Option<String>,
    base_url: Option<String>,
    /// An empty string removes the stored key.
    api_key: Option<String>,
    max_concurrency: Option<i64>,
}

pub async fn update(
    State(app): State<AppState>,
    Session(me): Session,
    Path(id): Path<String>,
    Body(req): Body<Update>,
) -> ApiResult<Json<Provider>> {
    let (_, name, kind, base_url, sealed, hint, max_concurrency) = row(&app, &me.id, &id).await?;
    let kind = ProviderKind::parse(&kind).ok_or(AppError::NotFound)?;
    let name = req.name.map(|n| clean_name(&n, "name", 80)).transpose()?.unwrap_or(name);
    let base_url = req.base_url.map(|u| u.trim().trim_end_matches('/').to_owned()).unwrap_or(base_url);
    let (sealed, hint) = match req.api_key {
        Some(key) if kind != ProviderKind::Demo => seal_key(&app, Some(&key))?,
        _ => (sealed, hint),
    };
    client(&app, kind, &base_url, sealed.as_deref())?;
    sqlx::query(
        "UPDATE providers SET name = ?, base_url = ?, api_key = ?, key_hint = ?, max_concurrency = ? WHERE id = ?",
    )
    .bind(name)
    .bind(base_url)
    .bind(sealed)
    .bind(hint)
    .bind(concurrency(req.max_concurrency.or(Some(max_concurrency)))?)
    .bind(&id)
    .execute(&app.store.db)
    .await?;
    provider(&app, &me.id, &id).await
}

pub async fn delete(
    State(app): State<AppState>,
    Session(me): Session,
    Path(id): Path<String>,
) -> ApiResult<StatusCode> {
    row(&app, &me.id, &id).await?;
    sqlx::query("DELETE FROM providers WHERE id = ?").bind(&id).execute(&app.store.db).await?;
    Ok(StatusCode::NO_CONTENT)
}

/// Asks the provider for its model list, which also proves the address and key work.
pub async fn test(
    State(app): State<AppState>,
    Session(me): Session,
    Path(id): Path<String>,
) -> ApiResult<Json<ProviderTest>> {
    let (_, _, kind, base_url, sealed, _, _) = row(&app, &me.id, &id).await?;
    let kind = ProviderKind::parse(&kind).ok_or(AppError::NotFound)?;
    let listed = match client(&app, kind, &base_url, sealed.as_deref()) {
        Ok(client) => client.list_models().await.map_err(|e| e.to_string()),
        Err(e) => Err(e.to_string()),
    };
    Ok(Json(match listed {
        Ok(models) => ProviderTest { ok: true, models, error: None },
        Err(error) => ProviderTest { ok: false, models: Vec::new(), error: Some(error) },
    }))
}

fn effort(value: Option<String>) -> ApiResult<Option<String>> {
    match value {
        Some(e) if serde_json::from_value::<llm::Effort>(Value::String(e.clone())).is_err() => {
            Err(AppError::bad("Effort must be default, low, medium, high or max."))
        }
        other => Ok(other),
    }
}

/// Labels identify a model in a paper's attribution, so they are unique within an account.
async fn label_is_free(app: &AppState, user_id: &str, label: &str, except: Option<&str>) -> ApiResult<()> {
    let taken: Option<String> = sqlx::query_scalar(
        "SELECT m.id FROM models m JOIN providers p ON p.id = m.provider_id WHERE p.user_id = ? AND m.label = ? COLLATE NOCASE",
    )
    .bind(user_id)
    .bind(label)
    .fetch_optional(&app.store.db)
    .await?;
    match taken {
        Some(id) if Some(id.as_str()) != except => {
            Err(AppError::conflict(format!("Another model is already called {label}. Give this one a different name.")))
        }
        _ => Ok(()),
    }
}

async fn model(app: &AppState, user_id: &str, id: &str) -> ApiResult<ModelEntry> {
    let sql = format!(
        "SELECT {MODEL} FROM models m JOIN providers p ON p.id = m.provider_id WHERE m.id = ? AND p.user_id = ?"
    );
    sqlx::query_as(sqlx::AssertSqlSafe(sql))
        .bind(id)
        .bind(user_id)
        .fetch_optional(&app.store.db)
        .await?
        .ok_or(AppError::NotFound)
}

#[derive(Deserialize)]
pub struct AddModel {
    model: String,
    label: Option<String>,
    effort: Option<String>,
}

pub async fn add_model(
    State(app): State<AppState>,
    Session(me): Session,
    Path(provider_id): Path<String>,
    Body(req): Body<AddModel>,
) -> ApiResult<Json<ModelEntry>> {
    row(&app, &me.id, &provider_id).await?;
    let count: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM models WHERE provider_id = ?")
        .bind(&provider_id)
        .fetch_one(&app.store.db)
        .await?;
    if count >= MAX_MODELS_PER_PROVIDER {
        return Err(AppError::bad(format!("A provider can have at most {MAX_MODELS_PER_PROVIDER} models.")));
    }
    let name = clean_name(&req.model, "model id", 200)?;
    let label = clean_name(req.label.as_deref().filter(|l| !l.trim().is_empty()).unwrap_or(&name), "display name", 60)?;
    label_is_free(&app, &me.id, &label, None).await?;
    let id = new_id();
    sqlx::query("INSERT INTO models (id, provider_id, model, label, effort, created_at) VALUES (?, ?, ?, ?, ?, ?)")
        .bind(&id)
        .bind(&provider_id)
        .bind(name)
        .bind(label)
        .bind(effort(req.effort)?.unwrap_or_else(|| "default".into()))
        .bind(now())
        .execute(&app.store.db)
        .await?;
    Ok(Json(model(&app, &me.id, &id).await?))
}

#[derive(Deserialize)]
pub struct UpdateModel {
    label: Option<String>,
    effort: Option<String>,
    enabled: Option<bool>,
}

pub async fn update_model(
    State(app): State<AppState>,
    Session(me): Session,
    Path(id): Path<String>,
    Body(req): Body<UpdateModel>,
) -> ApiResult<Json<ModelEntry>> {
    let current = model(&app, &me.id, &id).await?;
    let label = match req.label {
        Some(label) => {
            let label = clean_name(&label, "display name", 60)?;
            label_is_free(&app, &me.id, &label, Some(&id)).await?;
            label
        }
        None => current.label,
    };
    sqlx::query("UPDATE models SET label = ?, effort = ?, enabled = ? WHERE id = ?")
        .bind(label)
        .bind(effort(req.effort)?.unwrap_or(current.effort))
        .bind(req.enabled.unwrap_or(current.enabled))
        .bind(&id)
        .execute(&app.store.db)
        .await?;
    Ok(Json(model(&app, &me.id, &id).await?))
}

pub async fn delete_model(
    State(app): State<AppState>,
    Session(me): Session,
    Path(id): Path<String>,
) -> ApiResult<StatusCode> {
    model(&app, &me.id, &id).await?;
    sqlx::query("DELETE FROM models WHERE id = ?").bind(&id).execute(&app.store.db).await?;
    Ok(StatusCode::NO_CONTENT)
}
