//! A server running in-process against mock scholarly indexes and the offline demo models.
#![allow(dead_code)]

use std::time::{Duration, Instant};

use axum::Router;
use axum::body::Body;
use axum::http::{Method, Request, StatusCode, header};
use serde_json::{Value, json};
use tempfile::TempDir;
use tower::ServiceExt;
use tractate::config::Config;
use tractate::state::{App, AppState};
use tractate::{api, swarm};
use wiremock::matchers::{method, path};
use wiremock::{Mock, MockServer, ResponseTemplate};

pub const PASSWORD: &str = "correct horse battery";

pub struct Server {
    pub app: AppState,
    router: Router,
    _data: TempDir,
    _indexes: Vec<MockServer>,
}

pub struct Reply {
    pub status: StatusCode,
    pub headers: axum::http::HeaderMap,
    pub bytes: Vec<u8>,
}

impl Reply {
    pub fn json(&self) -> Value {
        serde_json::from_slice(&self.bytes)
            .unwrap_or_else(|_| panic!("not JSON: {}", String::from_utf8_lossy(&self.bytes)))
    }

    pub fn text(&self) -> String {
        String::from_utf8_lossy(&self.bytes).into_owned()
    }

    /// The JSON body of a reply that must have succeeded.
    pub fn ok(&self) -> Value {
        assert!(self.status.is_success(), "{}: {}", self.status, self.text());
        self.json()
    }

    pub fn error_code(&self) -> String {
        self.json()["error"]["code"].as_str().unwrap_or_default().to_owned()
    }
}

async fn index(route: &str, body: &str) -> MockServer {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path(route))
        .respond_with(ResponseTemplate::new(200).set_body_string(body))
        .mount(&server)
        .await;
    server
}

impl Server {
    /// Starts a server with its worker. `vars` override the test defaults.
    pub async fn start(vars: &[(&str, &str)]) -> Self {
        research::set_arxiv_min_interval(Duration::from_millis(5));
        let fixtures = concat!(env!("CARGO_MANIFEST_DIR"), "/../crates/research/tests/fixtures");
        let fixture = |name: &str| std::fs::read_to_string(format!("{fixtures}/{name}")).unwrap();
        let indexes = vec![
            index("/works", &fixture("openalex_works.json")).await,
            index("/works", &fixture("crossref_works.json")).await,
            index("/api/query", &fixture("arxiv_search.xml")).await,
        ];
        let data = tempfile::tempdir().unwrap();
        let defaults = [
            ("DATA_DIR", data.path().to_str().unwrap().to_owned()),
            ("OPENALEX_URL", indexes[0].uri()),
            ("CROSSREF_URL", indexes[1].uri()),
            ("ARXIV_URL", indexes[2].uri()),
            ("DEMO_DELAY_MS", "0".to_owned()),
        ];
        let cfg = Config::load(&|name| {
            let given = vars.iter().find(|(k, _)| *k == name).map(|(_, v)| (*v).to_owned());
            given.or_else(|| defaults.iter().find(|(k, _)| *k == name).map(|(_, v)| v.clone()))
        })
        .unwrap();
        let app = App::start(cfg).await.unwrap();
        if app.cfg.worker {
            tokio::spawn(swarm::work(app.clone()));
        }
        Self { router: api::router(app.clone()), app, _data: data, _indexes: indexes }
    }

    pub async fn send(&self, method: Method, uri: &str, cookie: Option<&str>, body: Option<Value>) -> Reply {
        let mut request = Request::builder().method(method).uri(uri);
        if let Some(cookie) = cookie {
            request = request.header(header::COOKIE, cookie);
        }
        let request = match body {
            Some(body) => request.header(header::CONTENT_TYPE, "application/json").body(Body::from(body.to_string())),
            None => request.body(Body::empty()),
        };
        self.request(request.unwrap()).await
    }

    pub async fn request(&self, request: Request<Body>) -> Reply {
        let response = self.router.clone().oneshot(request).await.unwrap();
        let (parts, body) = response.into_parts();
        let bytes = axum::body::to_bytes(body, usize::MAX).await.unwrap().to_vec();
        Reply { status: parts.status, headers: parts.headers, bytes }
    }

    /// Registers an account and returns its session cookie.
    pub async fn register(&self, email: &str) -> String {
        let body = json!({ "email": email, "password": PASSWORD, "accept_terms": true, "confirm_age": true });
        let reply = self.send(Method::POST, "/api/auth/register", None, Some(body)).await;
        assert_eq!(reply.status, StatusCode::OK, "{}", reply.text());
        session_cookie(&reply)
    }

    pub fn as_user<'a>(&'a self, cookie: &'a str) -> User<'a> {
        User { server: self, cookie }
    }
}

pub fn session_cookie(reply: &Reply) -> String {
    let set = reply.headers.get(header::SET_COOKIE).expect("a session cookie").to_str().unwrap();
    set.split(';').next().unwrap().to_owned()
}

/// Requests made with one account's session.
pub struct User<'a> {
    server: &'a Server,
    cookie: &'a str,
}

impl User<'_> {
    pub async fn get(&self, uri: &str) -> Reply {
        self.server.send(Method::GET, uri, Some(self.cookie), None).await
    }

    pub async fn post(&self, uri: &str, body: Value) -> Reply {
        self.server.send(Method::POST, uri, Some(self.cookie), Some(body)).await
    }

    pub async fn patch(&self, uri: &str, body: Value) -> Reply {
        self.server.send(Method::PATCH, uri, Some(self.cookie), Some(body)).await
    }

    pub async fn delete(&self, uri: &str, body: Option<Value>) -> Reply {
        self.server.send(Method::DELETE, uri, Some(self.cookie), body).await
    }

    /// Adds the offline demo provider with its three models and returns the model ids.
    pub async fn demo_models(&self) -> Vec<String> {
        let provider = self.post("/api/providers", json!({ "name": "Demo", "kind": "demo" })).await.ok();
        let provider_id = provider["id"].as_str().unwrap();
        let mut ids = Vec::new();
        for model in swarm::demo::MODELS {
            let added =
                self.post(&format!("/api/providers/{provider_id}/models"), json!({ "model": model })).await.ok();
            ids.push(added["id"].as_str().unwrap().to_owned());
        }
        ids
    }

    pub async fn new_paper(&self, thesis: &str) -> String {
        self.post("/api/papers", json!({ "thesis": thesis })).await.ok()["paper"]["id"].as_str().unwrap().to_owned()
    }

    /// Starts a run and waits for it to end. Returns the finished run.
    pub async fn run(&self, paper_id: &str, request: Value) -> Value {
        let run = self.post(&format!("/api/papers/{paper_id}/runs"), request).await.ok();
        self.wait_for_run(paper_id, run["id"].as_str().unwrap()).await
    }

    pub async fn wait_for_run(&self, paper_id: &str, run_id: &str) -> Value {
        let started = Instant::now();
        loop {
            let runs = self.get(&format!("/api/papers/{paper_id}/runs")).await.ok();
            let run = runs.as_array().unwrap().iter().find(|r| r["id"] == run_id).expect("the run is listed").clone();
            if !matches!(run["status"].as_str(), Some("queued" | "running")) {
                return run;
            }
            assert!(started.elapsed() < Duration::from_secs(240), "the run did not finish: {run}");
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
    }

    pub async fn events(&self, paper_id: &str) -> Vec<Value> {
        let rows = tractate::store::Store::events_after(&self.server.app.store, paper_id, 0, i64::MAX).await.unwrap();
        rows.into_iter().map(|e| json!(e)).collect()
    }
}
