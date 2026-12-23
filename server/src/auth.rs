//! Passwords, sessions and the signed-in user extractor.

use std::collections::HashMap;
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

use argon2::Argon2;
use argon2::password_hash::phc::PasswordHash;
use argon2::password_hash::{PasswordHasher, PasswordVerifier};
use axum::extract::FromRequestParts;
use axum::http::header::COOKIE;
use axum::http::request::Parts;
use axum::http::{HeaderMap, HeaderValue};
use chrono::Utc;
use tokio::sync::{Semaphore, SemaphorePermit};

use crate::config::Config;
use crate::crypto::{random_token, token_hash};
use crate::db::{now, stamp};
use crate::error::{ApiResult, AppError};
use crate::models::User;
use crate::state::AppState;

pub const COOKIE_NAME: &str = "sid";
pub const MIN_PASSWORD_CHARS: usize = 10;
const MAX_PASSWORD_CHARS: usize = 256;
const MAX_FAILURES: u32 = 8;
const LOCKOUT: Duration = Duration::from_secs(15 * 60);

/// Argon2 is slow and memory-hungry on purpose, so only a few run at once and the rest wait their turn.
static HASHING: Semaphore = Semaphore::const_new(4);
/// Those four and the requests waiting behind them. Further ones are turned away at once, so that a flood of
/// sign-ins cannot queue up work without end.
static HASHING_QUEUE: Semaphore = Semaphore::const_new(36);

/// A turn at hashing, or "busy" when enough requests are already waiting for one.
async fn hashing_turn() -> ApiResult<[SemaphorePermit<'static>; 2]> {
    let busy = |_| AppError::Unavailable("The server is busy. Try again in a moment.".into());
    let place = HASHING_QUEUE.try_acquire().map_err(busy)?;
    Ok([place, HASHING.acquire().await.map_err(|e| AppError::Internal(e.into()))?])
}

pub async fn hash_password(password: String) -> ApiResult<String> {
    let _turn = hashing_turn().await?;
    tokio::task::spawn_blocking(move || Argon2::default().hash_password(password.as_bytes()).map(|h| h.to_string()))
        .await
        .map_err(|e| AppError::Internal(e.into()))?
        .map_err(|e| AppError::Internal(anyhow::anyhow!("password hashing failed: {e}")))
}

pub async fn verify_password(password: String, hash: String) -> ApiResult<bool> {
    let _turn = hashing_turn().await?;
    let verify = move || {
        PasswordHash::new(&hash)
            .is_ok_and(|parsed| Argon2::default().verify_password(password.as_bytes(), &parsed).is_ok())
    };
    tokio::task::spawn_blocking(verify).await.map_err(|e| AppError::Internal(e.into()))
}

/// Checked when the email is unknown, so the reply takes as long as a wrong password does.
pub async fn dummy_hash() -> ApiResult<String> {
    static HASH: OnceLock<String> = OnceLock::new();
    if let Some(hash) = HASH.get() {
        return Ok(hash.clone());
    }
    let hash = hash_password(random_token()).await?;
    Ok(HASH.get_or_init(|| hash).clone())
}

/// A trimmed, lower-cased address, if it has the shape of one.
pub fn normalize_email(raw: &str) -> ApiResult<String> {
    let email = raw.trim().to_lowercase();
    let valid = email.len() <= 254
        && !email.chars().any(|c| c.is_whitespace() || c.is_control())
        && email.split_once('@').is_some_and(|(local, domain)| {
            !local.is_empty()
                && !domain.contains('@')
                && domain.split('.').count() >= 2
                && domain.split('.').all(|p| !p.is_empty())
        });
    if valid { Ok(email) } else { Err(AppError::bad("Enter a valid email address.")) }
}

pub fn check_password(password: &str) -> ApiResult<()> {
    match password.chars().count() {
        n if n < MIN_PASSWORD_CHARS => {
            Err(AppError::bad(format!("Use a password of at least {MIN_PASSWORD_CHARS} characters.")))
        }
        n if n > MAX_PASSWORD_CHARS => {
            Err(AppError::bad(format!("Use a password of at most {MAX_PASSWORD_CHARS} characters.")))
        }
        _ => Ok(()),
    }
}

/// Starts a session and returns the `Set-Cookie` value that carries it.
pub async fn start_session(app: &AppState, user_id: &str) -> ApiResult<HeaderValue> {
    let token = random_token();
    let lifetime = chrono::Duration::days(app.cfg.session_days);
    sqlx::query("INSERT INTO sessions (token_hash, user_id, created_at, expires_at) VALUES (?, ?, ?, ?)")
        .bind(token_hash(&token))
        .bind(user_id)
        .bind(now())
        .bind(stamp(Utc::now() + lifetime))
        .execute(&app.store.db)
        .await?;
    // The time of the last sign-in is what the inactive-account limit counts from.
    sqlx::query("UPDATE users SET last_seen_at = ? WHERE id = ?")
        .bind(now())
        .bind(user_id)
        .execute(&app.store.db)
        .await?;
    Ok(cookie(&app.cfg, &token, lifetime.num_seconds()))
}

pub async fn end_session(app: &AppState, headers: &HeaderMap) -> ApiResult<HeaderValue> {
    if let Some(token) = session_token(headers) {
        sqlx::query("DELETE FROM sessions WHERE token_hash = ?").bind(token_hash(token)).execute(&app.store.db).await?;
    }
    Ok(cookie(&app.cfg, "", 0))
}

fn cookie(cfg: &Config, token: &str, max_age: i64) -> HeaderValue {
    let secure = if cfg.is_https() { "; Secure" } else { "" };
    let value = format!("{COOKIE_NAME}={token}; Path=/; HttpOnly; SameSite=Lax; Max-Age={max_age}{secure}");
    HeaderValue::from_str(&value).expect("cookie is ASCII")
}

fn session_token(headers: &HeaderMap) -> Option<&str> {
    headers
        .get_all(COOKIE)
        .iter()
        .filter_map(|value| value.to_str().ok())
        .flat_map(|value| value.split(';'))
        .filter_map(|pair| pair.trim().split_once('='))
        .find(|(name, _)| *name == COOKIE_NAME)
        .map(|(_, token)| token)
        .filter(|token| !token.is_empty())
}

/// The signed-in user. Handlers that take this reject anonymous requests with 401.
pub struct Session(pub User);

impl FromRequestParts<AppState> for Session {
    type Rejection = AppError;

    async fn from_request_parts(parts: &mut Parts, app: &AppState) -> Result<Self, AppError> {
        signed_in(app, &parts.headers).await.map(Self)
    }
}

/// The user whose session cookie these headers carry, if that session is still open.
pub async fn signed_in(app: &AppState, headers: &HeaderMap) -> ApiResult<User> {
    let token = session_token(headers).ok_or(AppError::Unauthorized)?;
    sqlx::query_as(
        "SELECT u.id, u.email, u.created_at, u.marketing_opt_in
         FROM sessions s JOIN users u ON u.id = s.user_id
         WHERE s.token_hash = ? AND s.expires_at > ?",
    )
    .bind(token_hash(token))
    .bind(now())
    .fetch_optional(&app.store.db)
    .await?
    .ok_or(AppError::Unauthorized)
}

/// Slows password guessing: after repeated failures an email is locked out for a while.
#[derive(Default)]
pub struct LoginLimiter {
    /// Attempts since the first one in the current window, by email address.
    attempts: Mutex<HashMap<String, (u32, Instant)>>,
}

impl LoginLimiter {
    /// Counts a sign-in attempt before the password is checked, so that attempts made at the same moment
    /// cannot all slip under the limit. A successful sign-in clears the count.
    pub fn attempt(&self, email: &str) -> ApiResult<()> {
        let mut attempts = self.attempts.lock().expect("limiter");
        attempts.retain(|_, (_, first)| first.elapsed() < LOCKOUT);
        let (count, first) = attempts.entry(email.to_owned()).or_insert((0, Instant::now()));
        if *count >= MAX_FAILURES {
            let minutes = LOCKOUT.saturating_sub(first.elapsed()).as_secs().div_ceil(60).max(1);
            return Err(AppError::RateLimited(format!("Too many attempts. Try again in {minutes} minutes.")));
        }
        *count += 1;
        Ok(())
    }

    pub fn clear(&self, email: &str) {
        self.attempts.lock().expect("limiter").remove(email);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn passwords_verify_only_against_their_own_hash() {
        let hash = hash_password("correct horse battery".into()).await.unwrap();
        assert!(hash.starts_with("$argon2id$"));
        assert!(verify_password("correct horse battery".into(), hash.clone()).await.unwrap());
        assert!(!verify_password("wrong".into(), hash).await.unwrap());
        assert!(!verify_password("anything".into(), "not a hash".into()).await.unwrap());
        assert!(!verify_password("anything".into(), dummy_hash().await.unwrap()).await.unwrap());
    }

    #[test]
    fn emails_are_normalized_and_validated() {
        assert_eq!(normalize_email("  Ada@Example.ORG ").unwrap(), "ada@example.org");
        for bad in
            ["", "ada", "@example.org", "ada@", "ada@example", "a b@example.org", "a@b@example.org", "a@example..org"]
        {
            assert!(normalize_email(bad).is_err(), "{bad:?} should be rejected");
        }
    }

    #[test]
    fn password_length_is_bounded() {
        assert!(check_password("short").is_err());
        assert!(check_password("ten chars!").is_ok());
        assert!(check_password(&"x".repeat(MAX_PASSWORD_CHARS + 1)).is_err());
    }

    #[test]
    fn cookie_is_http_only_and_secure_on_https() {
        let load = |url: &str| Config::load(&|name| (name == "PUBLIC_URL").then(|| url.to_owned())).unwrap();
        let plain = cookie(&load("http://localhost:8787"), "tok", 60);
        assert_eq!(plain, "sid=tok; Path=/; HttpOnly; SameSite=Lax; Max-Age=60");
        assert!(cookie(&load("https://papers.example"), "tok", 60).to_str().unwrap().ends_with("; Secure"));
    }

    #[test]
    fn session_token_is_read_from_the_cookie_header() {
        let mut headers = HeaderMap::new();
        assert_eq!(session_token(&headers), None);
        headers.insert(COOKIE, HeaderValue::from_static("theme=dark; sid=abc123; other=1"));
        assert_eq!(session_token(&headers), Some("abc123"));
        headers.insert(COOKIE, HeaderValue::from_static("sid="));
        assert_eq!(session_token(&headers), None);
    }

    #[test]
    fn limiter_locks_out_after_repeated_failures_and_clears() {
        let limiter = LoginLimiter::default();
        for _ in 0..MAX_FAILURES {
            assert!(limiter.attempt("a@example.org").is_ok());
        }
        assert!(matches!(limiter.attempt("a@example.org"), Err(AppError::RateLimited(_))));
        assert!(limiter.attempt("b@example.org").is_ok());
        limiter.clear("a@example.org");
        assert!(limiter.attempt("a@example.org").is_ok());
    }
}
