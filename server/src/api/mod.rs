//! HTTP surface: routes, the request guard, and the built web app.

use axum::extract::{DefaultBodyLimit, FromRequest, Path, Request, State};
use axum::http::header::{CACHE_CONTROL, CONTENT_TYPE, HOST, ORIGIN};
use axum::http::{HeaderMap, HeaderName, HeaderValue, Method, StatusCode, Uri};
use axum::middleware::{self, Next};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, patch, post};
use axum::{Json, Router};
use rust_embed::RustEmbed;
use serde::de::DeserializeOwned;
use serde_json::{Value, json};
use tower_http::compression::CompressionLayer;
use tower_http::trace::TraceLayer;

use crate::config::{Config, VERSION};
use crate::error::{ApiResult, AppError};
use crate::export::FORMATS;
use crate::state::AppState;

mod account;
mod papers;
mod providers;

pub use account::UNSUBSCRIBE;

const MAX_BODY_BYTES: usize = 5 << 20;
pub const UNSUBSCRIBE_PATH: &str = "/api/unsubscribe";
const INDEX: &str = "index.html";

#[derive(RustEmbed)]
#[folder = "../web/dist"]
#[allow_missing = true]
struct WebApp;

/// A JSON request body. Malformed input is reported in the API's own error shape.
pub struct Body<T>(pub T);

impl<T: DeserializeOwned, S: Send + Sync> FromRequest<S> for Body<T> {
    type Rejection = AppError;

    async fn from_request(req: Request, state: &S) -> Result<Self, AppError> {
        match Json::<T>::from_request(req, state).await {
            Ok(Json(value)) => Ok(Self(value)),
            Err(rejection) => Err(AppError::bad(rejection.body_text())),
        }
    }
}

pub fn router(app: AppState) -> Router {
    let api = Router::new()
        .route("/config", get(config))
        .route("/legal", get(legal_list))
        .route("/legal/{slug}", get(legal_doc))
        .route("/auth/register", post(account::register))
        .route("/auth/login", post(account::login))
        .route("/auth/logout", post(account::logout))
        .route("/unsubscribe", post(account::unsubscribe))
        .route("/me", get(account::me).patch(account::update).delete(account::delete))
        .route("/me/accept", post(account::accept))
        .route("/me/export", get(account::export))
        .route("/provider-presets", get(providers::presets))
        .route("/providers", get(providers::list).post(providers::create))
        .route("/providers/{id}", patch(providers::update).delete(providers::delete))
        .route("/providers/{id}/test", post(providers::test))
        .route("/providers/{id}/models", post(providers::add_model))
        .route("/models/{id}", patch(providers::update_model).delete(providers::delete_model))
        .route("/papers", get(papers::list).post(papers::create))
        .route("/papers/{id}", get(papers::detail).patch(papers::rename).delete(papers::delete))
        .route("/papers/{id}/versions", get(papers::versions).post(papers::save))
        .route("/papers/{id}/versions/{seq}", get(papers::version))
        .route("/papers/{id}/restore", post(papers::restore))
        .route("/papers/{id}/diff", get(papers::diff))
        .route("/papers/{id}/compile", post(papers::compile))
        .route("/papers/{id}/pdf", get(papers::pdf))
        .route("/papers/{id}/export", get(papers::export))
        .route("/papers/{id}/sources", get(papers::sources))
        .route("/papers/{id}/notes", get(papers::notes))
        .route("/papers/{id}/runs", get(papers::runs).post(papers::start_run))
        .route("/papers/{id}/events", get(papers::events))
        .route("/runs/{id}/cancel", post(papers::cancel_run))
        .fallback(|| async { AppError::NotFound })
        .layer(DefaultBodyLimit::max(MAX_BODY_BYTES));

    Router::new()
        .nest("/api", api)
        .route("/health", get(|| async { Json(json!({ "status": "ok" })) }))
        .fallback(web_app)
        .layer(middleware::from_fn_with_state(app.clone(), guard))
        .layer(CompressionLayer::new())
        // Only the path is logged: a query string can carry an unsubscribe token.
        .layer(TraceLayer::new_for_http().make_span_with(
            |req: &Request| tracing::debug_span!("request", method = %req.method(), path = req.uri().path()),
        ))
        .with_state(app)
}

async fn config(State(app): State<AppState>) -> Json<Value> {
    let cfg = &app.cfg;
    let backends: Vec<String> = cfg.research.backends.iter().map(|b| format!("{b:?}").to_lowercase()).collect();
    Json(json!({
        "brand": cfg.brand,
        "version": VERSION,
        "signup_enabled": cfg.signup_enabled,
        "minimum_age": cfg.minimum_age,
        "demo_provider": cfg.demo_provider,
        "latex_engine": app.compiler.engine(),
        "export_formats": FORMATS.iter().filter(|f| f.available(&app)).map(|f| f.id).collect::<Vec<_>>(),
        "legal": { "terms_version": app.legal.version("terms"), "privacy_version": app.legal.version("privacy") },
        "analytics": cfg.analytics_script_url.as_ref().map(|url| json!({ "script_url": url })),
        "operator": {
            "name": cfg.operator.name,
            "address": cfg.operator.address,
            "contact_email": cfg.operator.contact_email,
            "privacy_email": cfg.operator.privacy_email,
        },
        "research_backends": backends,
    }))
}

async fn legal_list(State(app): State<AppState>) -> Json<Value> {
    Json(json!(app.legal.list()))
}

async fn legal_doc(State(app): State<AppState>, Path(slug): Path<String>) -> ApiResult<Json<Value>> {
    app.legal.get(&slug).map(|doc| Json(json!(doc))).ok_or(AppError::NotFound)
}

/// Rejects state-changing requests from other sites, and sets the security headers on every response.
async fn guard(State(app): State<AppState>, req: Request, next: Next) -> Response {
    // A mail client's one-click unsubscribe is a cross-site POST by design; its signed token is the authority.
    let open_to_other_sites = req.uri().path() == UNSUBSCRIBE_PATH;
    if !open_to_other_sites && !is_same_origin(&app.cfg, req.method(), req.headers()) {
        return AppError::Forbidden("This request came from another site and was refused.".into()).into_response();
    }
    let is_api = req.uri().path().starts_with("/api/");
    let mut response = next.run(req).await;
    let headers = response.headers_mut();
    for (name, value) in security_headers(&app.cfg) {
        headers.insert(name, value);
    }
    if is_api && !headers.contains_key(CACHE_CONTROL) {
        headers.insert(CACHE_CONTROL, HeaderValue::from_static("no-store"));
    }
    response
}

/// Whether a request may change state: reads always may; writes must come from this site.
fn is_same_origin(cfg: &Config, method: &Method, headers: &HeaderMap) -> bool {
    if matches!(*method, Method::GET | Method::HEAD | Method::OPTIONS) {
        return true;
    }
    let text = |name: HeaderName| headers.get(name).and_then(|v| v.to_str().ok());
    let fetch_site = text(HeaderName::from_static("sec-fetch-site")).map(str::to_ascii_lowercase);
    // A request with two Origin headers did not come from a browser's page; only the first would be compared.
    if matches!(fetch_site.as_deref(), Some("cross-site" | "same-site")) || headers.get_all(ORIGIN).iter().count() > 1 {
        return false;
    }
    match text(ORIGIN) {
        // Browsers always send Origin on cross-site writes; other clients carry no ambient cookie.
        None => true,
        Some(origin) => {
            // A page served over plain HTTP at this host is not this site when the site is HTTPS.
            let is_this_host = origin
                .split_once("://")
                .is_some_and(|(scheme, host)| Some(host) == text(HOST) && (scheme == "https" || !cfg.is_https()));
            origin == cfg.public_url || is_this_host
        }
    }
}

fn security_headers(cfg: &Config) -> Vec<(HeaderName, HeaderValue)> {
    // Nothing is loaded from another site: an operator's analytics script has to be served from this one.
    let csp = "default-src 'self'; script-src 'self'; style-src 'self' 'unsafe-inline'; img-src 'self' data: blob:; \
               font-src 'self'; connect-src 'self'; frame-src 'self' blob:; object-src 'none'; base-uri 'self'; \
               form-action 'self'; frame-ancestors 'self'"
        .to_owned();
    let mut headers = vec![
        ("content-security-policy", csp),
        ("x-content-type-options", "nosniff".to_owned()),
        ("x-frame-options", "SAMEORIGIN".to_owned()),
        ("referrer-policy", "same-origin".to_owned()),
        ("permissions-policy", "camera=(), microphone=(), geolocation=(), interest-cohort=()".to_owned()),
    ];
    if cfg.is_https() {
        headers.push(("strict-transport-security", "max-age=31536000; includeSubDomains".to_owned()));
    }
    headers
        .into_iter()
        .filter_map(|(name, value)| Some((HeaderName::from_static(name), HeaderValue::from_str(&value).ok()?)))
        .collect()
}

/// Serves the built web app. Paths that are not files get the app shell, which routes in the browser.
async fn web_app(method: Method, uri: Uri) -> Response {
    if !matches!(method, Method::GET | Method::HEAD) {
        return AppError::NotFound.into_response();
    }
    let path = uri.path().trim_start_matches('/');
    let (name, file) = match WebApp::get(path) {
        Some(file) if !path.is_empty() => (path, file),
        // A missing file with an extension is a real 404, not a page of the app.
        _ if path.rsplit('/').next().is_some_and(|last| last.contains('.')) => {
            return StatusCode::NOT_FOUND.into_response();
        }
        _ => match WebApp::get(INDEX) {
            Some(file) => (INDEX, file),
            None => {
                let hint =
                    "The web app has not been built. Run `npm ci && npm run build` in web/, then rebuild the server.";
                return (StatusCode::SERVICE_UNAVAILABLE, hint).into_response();
            }
        },
    };
    let cache = if name.starts_with("assets/") { "public, max-age=31536000, immutable" } else { "no-cache" };
    let mime = mime_guess::from_path(name).first_or_octet_stream();
    ([(CONTENT_TYPE, mime.as_ref().to_owned()), (CACHE_CONTROL, cache.to_owned())], file.data).into_response()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn config(vars: &[(&str, &str)]) -> Config {
        Config::load(&|name| vars.iter().find(|(k, _)| *k == name).map(|(_, v)| (*v).to_owned())).unwrap()
    }

    fn headers(pairs: &[(&'static str, &'static str)]) -> HeaderMap {
        pairs.iter().map(|(k, v)| (HeaderName::from_static(k), HeaderValue::from_static(v))).collect()
    }

    #[test]
    fn writes_from_other_sites_are_refused() {
        let cfg = config(&[("PUBLIC_URL", "https://papers.example")]);
        let post = |pairs| is_same_origin(&cfg, &Method::POST, &headers(pairs));
        assert!(is_same_origin(&cfg, &Method::GET, &headers(&[("origin", "https://evil.example")])));
        assert!(post(&[]), "non-browser clients send no Origin");
        assert!(post(&[("origin", "https://papers.example")]));
        let local = config(&[]);
        let dev = headers(&[("origin", "http://localhost:5173"), ("host", "localhost:5173")]);
        assert!(is_same_origin(&local, &Method::POST, &dev), "the development proxy keeps working");
        assert!(!post(&[("origin", "https://evil.example"), ("host", "papers.example")]));
        assert!(post(&[("origin", "https://papers.example:8443"), ("host", "papers.example:8443")]));
        assert!(!post(&[("origin", "http://papers.example"), ("host", "papers.example")]), "plain HTTP is not us");
        assert!(!post(&[("origin", "null")]));
        assert!(!post(&[("sec-fetch-site", "cross-site")]) && !post(&[("sec-fetch-site", "Cross-Site")]));
        assert!(!post(&[("origin", "https://papers.example"), ("origin", "https://evil.example")]), "two origins");
        assert!(!post(&[("sec-fetch-site", "same-site"), ("origin", "https://papers.example")]));
        assert!(post(&[("sec-fetch-site", "same-origin"), ("origin", "https://papers.example")]));
    }

    #[test]
    fn security_headers_lock_the_page_down() {
        let plain = security_headers(&config(&[]));
        let csp = plain.iter().find(|(name, _)| name == "content-security-policy").unwrap().1.to_str().unwrap();
        assert!(
            csp.contains("default-src 'self'")
                && csp.contains("script-src 'self';")
                && csp.contains("object-src 'none'")
        );
        assert!(!plain.iter().any(|(name, _)| name == "strict-transport-security"));

        let cfg = config(&[("PUBLIC_URL", "https://papers.example"), ("ANALYTICS_SCRIPT_URL", "/stats/s.js")]);
        let secure = security_headers(&cfg);
        let with_analytics =
            secure.iter().find(|(name, _)| name == "content-security-policy").unwrap().1.to_str().unwrap();
        assert_eq!(with_analytics, csp, "analytics is same-origin, so the policy never widens");
        assert!(secure.iter().any(|(name, _)| name == "strict-transport-security"));
    }
}
