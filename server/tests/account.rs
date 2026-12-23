//! Accounts, consent, privacy controls, provider keys and the request guard.

mod common;

use axum::body::Body;
use axum::http::{Method, Request, StatusCode, header};
use common::{PASSWORD, Server, session_cookie};
use serde_json::{Value, json};
use tractate::api::UNSUBSCRIBE;
use tractate::email::{self, Announcement};
use tractate::retention;

async fn count(server: &Server, table: &str) -> i64 {
    sqlx::query_scalar(sqlx::AssertSqlSafe(format!("SELECT COUNT(*) FROM {table}")))
        .fetch_one(&server.app.store.db)
        .await
        .unwrap()
}

fn registration(email: &str) -> Value {
    json!({ "email": email, "password": PASSWORD, "accept_terms": true, "confirm_age": true })
}

#[tokio::test]
async fn registration_needs_consent_and_records_it() {
    let server = Server::start(&[("WORKER", "false")]).await;
    let register = |body: Value| server.send(Method::POST, "/api/auth/register", None, Some(body));

    let mut no_terms = registration("a@example.org");
    no_terms["accept_terms"] = json!(false);
    let mut no_age = registration("a@example.org");
    no_age["confirm_age"] = json!(false);
    let mut weak = registration("a@example.org");
    weak["password"] = json!("short");
    for refused in [no_terms, no_age, weak, registration("not-an-email")] {
        assert_eq!(register(refused.clone()).await.status, StatusCode::BAD_REQUEST, "{refused}");
    }
    assert_eq!(count(&server, "users").await, 0);

    let created = register(registration("A@Example.org")).await;
    let user = created.ok();
    assert_eq!((user["email"].as_str(), user["marketing_opt_in"].as_bool()), (Some("a@example.org"), Some(false)));
    assert!(user.get("password_hash").is_none());
    let cookie = created.headers["set-cookie"].to_str().unwrap().to_owned();
    assert!(cookie.contains("HttpOnly") && cookie.contains("SameSite=Lax"), "{cookie}");

    let consents: Vec<(String, String, bool)> =
        sqlx::query_as("SELECT kind, version, granted FROM consents ORDER BY id")
            .fetch_all(&server.app.store.db)
            .await
            .unwrap();
    let terms_version = server.app.legal.version("terms").to_owned();
    assert_eq!(consents.len(), 4);
    assert!(consents.contains(&("terms".into(), terms_version, true)));
    assert!(consents.contains(&("age".into(), "16".into(), true)));
    assert!(
        consents.iter().any(|(kind, _, granted)| kind == "marketing" && !granted),
        "marketing is opt-in, never assumed"
    );

    let duplicate = register(registration("a@example.org")).await;
    assert_eq!(duplicate.status, StatusCode::CONFLICT);

    let closed = Server::start(&[("WORKER", "false"), ("SIGNUP_ENABLED", "false")]).await;
    let refused = closed.send(Method::POST, "/api/auth/register", None, Some(registration("b@example.org"))).await;
    assert_eq!(refused.status, StatusCode::FORBIDDEN);
}

#[tokio::test]
async fn sign_in_out_and_lockout() {
    let server = Server::start(&[("WORKER", "false")]).await;
    let first = server.register("user@example.org").await;
    let login = |email: &str, password: &str| {
        server.send(Method::POST, "/api/auth/login", None, Some(json!({ "email": email, "password": password })))
    };

    assert_eq!(server.send(Method::GET, "/api/me", None, None).await.status, StatusCode::UNAUTHORIZED);
    assert_eq!(server.as_user("sid=forged").get("/api/me").await.status, StatusCode::UNAUTHORIZED);
    assert_eq!(server.as_user(&first).get("/api/me").await.ok()["email"], "user@example.org");

    // A wrong password and an unknown address are indistinguishable.
    let wrong = login("user@example.org", "wrong password!").await;
    let unknown = login("nobody@example.org", "wrong password!").await;
    assert_eq!((wrong.status, unknown.status), (StatusCode::UNAUTHORIZED, StatusCode::UNAUTHORIZED));
    assert_eq!(wrong.json(), unknown.json());

    let second = session_cookie(&login("USER@example.org", PASSWORD).await);
    assert_ne!(first, second);
    let out = server.send(Method::POST, "/api/auth/logout", Some(&second), None).await;
    assert_eq!(out.status, StatusCode::NO_CONTENT);
    assert!(out.headers["set-cookie"].to_str().unwrap().contains("Max-Age=0"));
    assert_eq!(server.as_user(&second).get("/api/me").await.status, StatusCode::UNAUTHORIZED);
    assert_eq!(server.as_user(&first).get("/api/me").await.status, StatusCode::OK, "other sessions stay signed in");

    // Guesses sent at the same moment are counted before any password is checked, so none slip through.
    let guesses = (0..30).map(|_| login("user@example.org", "wrong password!"));
    let checked =
        futures::future::join_all(guesses).await.iter().filter(|r| r.status == StatusCode::UNAUTHORIZED).count();
    assert_eq!(checked, 8, "only the allowed number of attempts reach the password check");
    let locked = login("user@example.org", PASSWORD).await;
    assert_eq!((locked.status, locked.error_code().as_str()), (StatusCode::TOO_MANY_REQUESTS, "rate_limited"));
}

#[tokio::test]
async fn a_signed_in_session_cannot_be_used_to_guess_the_password() {
    let server = Server::start(&[("WORKER", "false")]).await;
    let cookie = server.register("user@example.org").await;
    let user = &server.as_user(&cookie);
    let guess = |n: usize| async move {
        let change = json!({ "current_password": format!("guess number {n}"), "new_password": "a new long password" });
        match n % 2 {
            0 => user.patch("/api/me", change).await.status,
            _ => user.delete("/api/me", Some(json!({ "password": format!("guess number {n}") }))).await.status,
        }
    };
    let replies = futures::future::join_all((0..20).map(guess)).await;
    assert_eq!(replies.iter().filter(|status| **status == StatusCode::FORBIDDEN).count(), 8);
    assert_eq!(replies.iter().filter(|status| **status == StatusCode::TOO_MANY_REQUESTS).count(), 12);
    let even_the_right_one = user.delete("/api/me", Some(json!({ "password": PASSWORD }))).await;
    assert_eq!(even_the_right_one.status, StatusCode::TOO_MANY_REQUESTS);
    assert_eq!(user.get("/api/me").await.status, StatusCode::OK, "the session itself keeps working");

    let taken = server.send(Method::POST, "/api/auth/register", None, Some(registration("user@example.org"))).await;
    assert_eq!((taken.status, taken.error_code().as_str()), (StatusCode::CONFLICT, "conflict"));
}

#[tokio::test]
async fn changing_the_password_ends_other_sessions() {
    let server = Server::start(&[("WORKER", "false")]).await;
    let old = server.register("user@example.org").await;
    let user = server.as_user(&old);
    let new_password = "a different long password";

    let wrong =
        user.patch("/api/me", json!({ "current_password": "not the password", "new_password": new_password })).await;
    assert_eq!(wrong.status, StatusCode::FORBIDDEN);
    assert_eq!(user.patch("/api/me", json!({ "new_password": new_password })).await.status, StatusCode::BAD_REQUEST);

    let changed = user.patch("/api/me", json!({ "current_password": PASSWORD, "new_password": new_password })).await;
    assert_eq!(changed.status, StatusCode::OK);
    let fresh = session_cookie(&changed);
    assert_eq!(server.as_user(&old).get("/api/me").await.status, StatusCode::UNAUTHORIZED);
    assert_eq!(server.as_user(&fresh).get("/api/me").await.status, StatusCode::OK);
    let login = json!({ "email": "user@example.org", "password": new_password });
    assert_eq!(server.send(Method::POST, "/api/auth/login", None, Some(login)).await.status, StatusCode::OK);
}

#[tokio::test]
async fn accounts_cannot_reach_each_others_data() {
    let server = Server::start(&[("WORKER", "false")]).await;
    let (alice, mallory) = (server.register("alice@example.org").await, server.register("mallory@example.org").await);
    let (alice, mallory) = (server.as_user(&alice), server.as_user(&mallory));
    let models = alice.demo_models().await;
    let paper = alice.new_paper("A private thesis.").await;
    let provider = alice.get("/api/providers").await.ok()[0]["id"].as_str().unwrap().to_owned();

    for uri in [
        "",
        "/versions",
        "/versions/1",
        "/sources",
        "/notes",
        "/runs",
        "/events",
        "/pdf",
        "/export?format=tex",
        "/diff?from=1&to=1",
    ] {
        let reply = mallory.get(&format!("/api/papers/{paper}{uri}")).await;
        assert_eq!(reply.status, StatusCode::NOT_FOUND, "GET {uri}");
    }
    let run = json!({ "kind": "write", "models": models, "depth": "quick", "target_words": 1200, "research": false });
    for (uri, body) in [
        ("/versions", json!({ "base_seq": 1, "tex": "x" })),
        ("/restore", json!({ "seq": 1 })),
        ("/runs", run),
        ("/compile", json!({})),
    ] {
        assert_eq!(
            mallory.post(&format!("/api/papers/{paper}{uri}"), body).await.status,
            StatusCode::NOT_FOUND,
            "POST {uri}"
        );
    }
    assert_eq!(mallory.delete(&format!("/api/papers/{paper}"), None).await.status, StatusCode::NOT_FOUND);
    assert_eq!(
        mallory.patch(&format!("/api/providers/{provider}"), json!({ "name": "mine" })).await.status,
        StatusCode::NOT_FOUND
    );
    assert_eq!(
        mallory.post(&format!("/api/providers/{provider}/models"), json!({ "model": "x" })).await.status,
        StatusCode::NOT_FOUND
    );
    assert_eq!(mallory.delete(&format!("/api/models/{}", models[0]), None).await.status, StatusCode::NOT_FOUND);
    assert!(mallory.get("/api/papers").await.ok().as_array().unwrap().is_empty());
    assert!(mallory.get("/api/providers").await.ok().as_array().unwrap().is_empty());

    // Mallory cannot run Alice's models on a paper of their own either.
    let own = mallory.new_paper("Another thesis.").await;
    let borrowed =
        json!({ "kind": "write", "models": models, "depth": "quick", "target_words": 1200, "research": false });
    assert_eq!(mallory.post(&format!("/api/papers/{own}/runs"), borrowed).await.status, StatusCode::BAD_REQUEST);
}

#[tokio::test]
async fn provider_keys_are_sealed_and_never_returned() {
    let server = Server::start(&[("WORKER", "false")]).await;
    let cookie = server.register("user@example.org").await;
    let user = server.as_user(&cookie);
    let key = "sk-test-0123456789abcdefWXYZ";

    let presets = user.get("/api/provider-presets").await.ok();
    assert_eq!(presets[0]["kind"], "demo");
    assert!(
        presets.as_array().unwrap().iter().any(|p| p["local"] == true && p["kind"] == "openai"),
        "local models are offered"
    );

    let body = json!({ "name": "Cloud", "kind": "openai", "base_url": "https://api.example.com/v1/", "api_key": key });
    let created = user.post("/api/providers", body).await;
    let provider = created.ok();
    assert_eq!((provider["has_key"].as_bool(), provider["key_hint"].as_str()), (Some(true), Some("WXYZ")));
    assert_eq!(provider["base_url"], "https://api.example.com/v1");
    assert!(!created.text().contains(key) && !user.get("/api/providers").await.text().contains(key));
    let stored: Vec<u8> =
        sqlx::query_scalar("SELECT api_key FROM providers").fetch_one(&server.app.store.db).await.unwrap();
    assert!(!String::from_utf8_lossy(&stored).contains(key), "the key is encrypted at rest");
    assert_eq!(server.app.crypto.open(&stored).as_deref(), Some(key));
    assert!(!user.get("/api/me/export").await.text().contains(key), "the data export leaves keys out");

    // Private addresses are refused unless the operator allows them, so the server cannot be aimed at its own network.
    for url in ["http://127.0.0.1:11434/v1", "http://169.254.169.254/latest", "file:///etc/passwd", "not a url"] {
        let reply = user.post("/api/providers", json!({ "name": "Local", "kind": "openai", "base_url": url })).await;
        assert_eq!(reply.status, StatusCode::BAD_REQUEST, "{url}");
    }

    let id = provider["id"].as_str().unwrap();
    let model = user
        .post(&format!("/api/providers/{id}/models"), json!({ "model": "big-model", "label": "Big", "effort": "high" }))
        .await
        .ok();
    assert_eq!(
        (model["label"].as_str(), model["effort"].as_str(), model["enabled"].as_bool()),
        (Some("Big"), Some("high"), Some(true))
    );
    let clash = user.post(&format!("/api/providers/{id}/models"), json!({ "model": "other", "label": "big" })).await;
    assert_eq!(clash.status, StatusCode::CONFLICT, "labels identify authors, so they are unique");
    let bad = user.post(&format!("/api/providers/{id}/models"), json!({ "model": "other", "effort": "extreme" })).await;
    assert_eq!(bad.status, StatusCode::BAD_REQUEST);
    let off =
        user.patch(&format!("/api/models/{}", model["id"].as_str().unwrap()), json!({ "enabled": false })).await.ok();
    assert_eq!(off["enabled"], false);

    let cleared = user.patch(&format!("/api/providers/{id}"), json!({ "api_key": "" })).await.ok();
    assert_eq!((cleared["has_key"].as_bool(), cleared["key_hint"].is_null()), (Some(false), true));
    assert_eq!(user.delete(&format!("/api/providers/{id}"), None).await.status, StatusCode::NO_CONTENT);
    assert_eq!(count(&server, "models").await, 0);
}

#[tokio::test]
async fn local_providers_work_when_the_operator_allows_private_hosts() {
    let server = Server::start(&[("WORKER", "false"), ("ALLOW_PRIVATE_PROVIDER_HOSTS", "true")]).await;
    let cookie = server.register("user@example.org").await;
    let user = server.as_user(&cookie);
    let local = wiremock::MockServer::start().await;
    wiremock::Mock::given(wiremock::matchers::path("/v1/models"))
        .respond_with(wiremock::ResponseTemplate::new(200).set_body_json(json!({ "data": [{ "id": "llama-local" }] })))
        .mount(&local)
        .await;

    let body = json!({ "name": "Local", "kind": "openai", "base_url": format!("{}/v1", local.uri()) });
    let provider = user.post("/api/providers", body).await.ok();
    let test = user.post(&format!("/api/providers/{}/test", provider["id"].as_str().unwrap()), json!({})).await.ok();
    assert_eq!(test, json!({ "ok": true, "models": ["llama-local"], "error": null }));

    let demo = user.post("/api/providers", json!({ "name": "Demo", "kind": "demo" })).await.ok();
    let tested = user.post(&format!("/api/providers/{}/test", demo["id"].as_str().unwrap()), json!({})).await.ok();
    assert_eq!(tested["models"].as_array().unwrap().len(), 3);
}

#[tokio::test]
async fn people_can_export_and_delete_everything() {
    let server = Server::start(&[("RESEARCH_BACKENDS", "none")]).await;
    let cookie = server.register("leaver@example.org").await;
    let user = server.as_user(&cookie);
    let models = user.demo_models().await;
    let paper = user.new_paper("A thesis that will be deleted.").await;
    let run =
        json!({ "kind": "write", "models": models[..1], "depth": "quick", "target_words": 600, "research": false });
    assert_eq!(user.run(&paper, run).await["status"], "succeeded");
    assert!(user.get(&format!("/api/papers/{paper}/pdf")).await.bytes.starts_with(b"%PDF"));
    let cache = server.app.cfg.data_dir.join(tractate::state::PDF_CACHE);
    assert!(std::fs::read_dir(&cache).unwrap().count() > 0);

    let export = user.get("/api/me/export").await;
    assert!(export.headers["content-disposition"].to_str().unwrap().starts_with("attachment"));
    let data = export.ok();
    assert_eq!(data["account"]["email"], "leaver@example.org");
    assert_eq!(data["consents"].as_array().unwrap().len(), 4);
    let exported = &data["papers"][0];
    assert_eq!(exported["paper"]["id"], paper.as_str());
    assert!(exported["versions"].as_array().unwrap().len() > 3 && exported["versions"][0]["tex"].is_string());
    assert!(!exported["events"].as_array().unwrap().is_empty() && !exported["notes"].as_array().unwrap().is_empty());
    assert!(!export.text().contains("password_hash") && !export.text().contains("token_hash"));

    assert_eq!(
        user.delete("/api/me", Some(json!({ "password": "wrong password!" }))).await.status,
        StatusCode::FORBIDDEN
    );
    assert_eq!(user.delete("/api/me", Some(json!({ "password": PASSWORD }))).await.status, StatusCode::NO_CONTENT);
    assert_eq!(user.get("/api/me").await.status, StatusCode::UNAUTHORIZED);
    for table in [
        "users",
        "sessions",
        "consents",
        "providers",
        "models",
        "papers",
        "authors",
        "versions",
        "runs",
        "events",
        "notes",
        "sources",
    ] {
        assert_eq!(count(&server, table).await, 0, "{table} still holds rows after the account was deleted");
    }
    assert_eq!(std::fs::read_dir(&cache).unwrap().count(), 0, "cached PDFs are deleted with the account");
}

#[tokio::test]
async fn marketing_email_is_opt_in_and_one_click_to_leave() {
    let vars =
        [("WORKER", "false"), ("OPERATOR_NAME", "Example Ltd"), ("OPERATOR_ADDRESS", "1 Example Street, Exampletown")];
    let server = Server::start(&vars).await;
    let cookie = server.register("reader@example.org").await;
    let user = server.as_user(&cookie);
    let id = user.get("/api/me").await.ok()["id"].as_str().unwrap().to_owned();

    assert_eq!(user.patch("/api/me", json!({ "marketing_opt_in": true })).await.ok()["marketing_opt_in"], true);
    let announcement = Announcement { subject: "News".into(), body: "Something changed.".into() };
    let from = "News <news@example.org>".parse().unwrap();
    let message = email::compose(&server.app, &from, &id, "reader@example.org", &announcement).unwrap();
    let raw = String::from_utf8(message.formatted()).unwrap();
    assert!(raw.contains("List-Unsubscribe: <http://127.0.0.1:8787/api/unsubscribe?token="), "{raw}");
    assert!(raw.contains("List-Unsubscribe-Post: List-Unsubscribe=One-Click"));
    assert!(raw.contains("Example Ltd, 1 Example Street, Exampletown") && raw.contains("/unsubscribe?token="));

    // The link works without signing in; a forged or repurposed token does not.
    let token = server.app.crypto.sign(UNSUBSCRIBE, &id);
    let forged = server.app.crypto.sign("something-else", &id);
    for bad in [forged.as_str(), "garbage", ""] {
        let reply = server.send(Method::POST, &format!("/api/unsubscribe?token={bad}"), None, None).await;
        assert_eq!(reply.status, StatusCode::BAD_REQUEST);
    }
    let one_click = server.send(Method::POST, &format!("/api/unsubscribe?token={token}"), None, None).await;
    assert_eq!(one_click.ok(), json!({ "email_hint": "r***@example.org" }));
    assert_eq!(user.get("/api/me").await.ok()["marketing_opt_in"], false);
    let from_page = server.send(Method::POST, "/api/unsubscribe", None, Some(json!({ "token": token }))).await;
    assert_eq!(from_page.status, StatusCode::OK, "unsubscribing twice is harmless");

    let history: Vec<bool> = sqlx::query_scalar("SELECT granted FROM consents WHERE kind = 'marketing' ORDER BY id")
        .fetch_all(&server.app.store.db)
        .await
        .unwrap();
    assert_eq!(history, [false, true, false, false], "every change of mind is on record");

    let anonymous = Server::start(&[("WORKER", "false")]).await;
    let nobody = email::compose(&anonymous.app, &from, &id, "reader@example.org", &announcement);
    assert!(nobody.is_err(), "marketing email is not sent without the sender's name and address");
}

#[tokio::test]
async fn mail_clients_can_unsubscribe_with_one_click() {
    let server = Server::start(&[("WORKER", "false")]).await;
    let mut body = registration("reader@example.org");
    body["marketing_opt_in"] = json!(true);
    let registered = server.send(Method::POST, "/api/auth/register", None, Some(body)).await;
    let cookie = session_cookie(&registered);
    let token = server.app.crypto.sign(UNSUBSCRIBE, registered.ok()["id"].as_str().unwrap());

    // What a mail service sends for the List-Unsubscribe header: a form post, from its own site.
    let from_mail_service = |uri: String| {
        Request::builder()
            .method(Method::POST)
            .uri(uri)
            .header(header::CONTENT_TYPE, "application/x-www-form-urlencoded")
            .header(header::ORIGIN, "https://mail.example")
            .header("sec-fetch-site", "cross-site")
            .body(Body::from("List-Unsubscribe=One-Click"))
            .unwrap()
    };
    let reply = server.request(from_mail_service(format!("/api/unsubscribe?token={token}"))).await;
    assert_eq!(reply.ok(), json!({ "email_hint": "r***@example.org" }));
    assert_eq!(server.as_user(&cookie).get("/api/me").await.ok()["marketing_opt_in"], false);

    let elsewhere = server.request(from_mail_service("/api/auth/logout".to_owned())).await;
    assert_eq!(elsewhere.status, StatusCode::FORBIDDEN, "only unsubscribing is open to other sites");
}

#[tokio::test]
async fn changed_terms_must_be_accepted_again() {
    let server = Server::start(&[("WORKER", "false")]).await;
    let cookie = server.register("ada@example.org").await;
    let user = server.as_user(&cookie);
    assert_eq!(user.get("/api/me").await.ok()["must_accept"], json!([]));

    // The terms the account accepted are no longer the current ones.
    sqlx::query("UPDATE consents SET version = '2020-01-01' WHERE kind = 'terms'")
        .execute(&server.app.store.db)
        .await
        .unwrap();
    assert_eq!(user.get("/api/me").await.ok()["must_accept"], json!(["terms"]));
    let login = json!({ "email": "ada@example.org", "password": PASSWORD });
    assert_eq!(
        server.send(Method::POST, "/api/auth/login", None, Some(login)).await.ok()["must_accept"],
        json!(["terms"])
    );

    let unticked = user.post("/api/me/accept", json!({ "accept_terms": false })).await;
    assert_eq!(unticked.status, StatusCode::BAD_REQUEST);
    assert_eq!(user.post("/api/me/accept", json!({ "accept_terms": true })).await.ok()["must_accept"], json!([]));

    let accepted: Vec<String> = sqlx::query_scalar("SELECT version FROM consents WHERE kind = 'terms' ORDER BY id")
        .fetch_all(&server.app.store.db)
        .await
        .unwrap();
    assert_eq!(accepted, ["2020-01-01", server.app.legal.version("terms")], "both acceptances stay on record");
    assert_eq!(count(&server, "consents").await, 5, "accepting again records only what changed");
}

#[tokio::test]
async fn retention_limits_are_enforced() {
    let server = Server::start(&[("RESEARCH_BACKENDS", "none"), ("INACTIVE_ACCOUNT_DAYS", "365")]).await;
    let (active, dormant) = (server.register("active@example.org").await, server.register("dormant@example.org").await);
    let user = server.as_user(&active);
    let models = user.demo_models().await;
    let paper = user.new_paper("A thesis.").await;
    let run =
        json!({ "kind": "write", "models": models[..1], "depth": "quick", "target_words": 600, "research": false });
    assert_eq!(user.run(&paper, run).await["status"], "succeeded");
    server.as_user(&dormant).new_paper("A forgotten thesis.").await;
    let db = &server.app.store.db;

    assert_eq!(retention::purge(&server.app).await.unwrap(), retention::Purged::default(), "nothing is old yet");

    let long_ago = tractate::db::days_ago(400);
    sqlx::query("UPDATE runs SET finished_at = ?").bind(&long_ago).execute(db).await.unwrap();
    sqlx::query("UPDATE users SET last_seen_at = ? WHERE email = 'dormant@example.org'")
        .bind(&long_ago)
        .execute(db)
        .await
        .unwrap();
    sqlx::query(
        "UPDATE sessions SET expires_at = ? WHERE user_id = (SELECT id FROM users WHERE email = 'dormant@example.org')",
    )
    .bind(&long_ago)
    .execute(db)
    .await
    .unwrap();
    let (events, notes) = (count(&server, "events").await, count(&server, "notes").await);
    assert!(events > 0 && notes > 0);

    let purged = retention::purge(&server.app).await.unwrap();
    assert_eq!((purged.sessions, purged.accounts, purged.log_entries), (1, 1, (events + notes) as u64));
    assert_eq!(
        (count(&server, "events").await, count(&server, "notes").await, count(&server, "users").await),
        (0, 0, 1)
    );
    assert_eq!(
        count(&server, "versions").await,
        user.get(&format!("/api/papers/{paper}/versions")).await.ok().as_array().unwrap().len() as i64
    );
    assert_eq!(
        user.get(&format!("/api/papers/{paper}")).await.ok()["paper"]["status"],
        "ready",
        "papers outlive their logs"
    );
}

#[tokio::test]
async fn the_request_guard_and_public_pages() {
    let server = Server::start(&[("WORKER", "false"), ("SESSION_DAYS", "14")]).await;
    let config = server.send(Method::GET, "/api/config", None, None).await;
    let body = config.ok();
    assert_eq!((body["brand"].as_str(), body["minimum_age"].as_i64()), (Some("Tractate"), Some(16)));
    assert!(body["analytics"].is_null(), "no analytics unless the operator configures it");
    assert!(body["export_formats"].as_array().unwrap().iter().any(|f| f == "pdf"));
    assert_eq!(config.headers["cache-control"], "no-store");
    assert!(config.headers["content-security-policy"].to_str().unwrap().contains("default-src 'self'"));
    assert_eq!(config.headers["x-content-type-options"], "nosniff");

    let docs = server.send(Method::GET, "/api/legal", None, None).await.ok();
    let slugs: Vec<&str> = docs.as_array().unwrap().iter().map(|d| d["slug"].as_str().unwrap()).collect();
    for slug in ["terms", "privacy", "cookies", "subprocessors", "refunds", "acceptable-use", "copyright", "dpa"] {
        assert!(slugs.contains(&slug), "no {slug} document in {slugs:?}");
        let doc = server.send(Method::GET, &format!("/api/legal/{slug}"), None, None).await.ok();
        assert!(doc["html"].as_str().unwrap().len() > 500 && !doc["html"].as_str().unwrap().contains("{{"), "{slug}");
    }
    let cookies = server.send(Method::GET, "/api/legal/cookies", None, None).await.ok();
    assert!(cookies["html"].as_str().unwrap().contains("14 days"), "the policy states the configured session length");
    assert_eq!(server.send(Method::GET, "/api/legal/nope", None, None).await.status, StatusCode::NOT_FOUND);
    assert_eq!(server.send(Method::GET, "/api/nope", None, None).await.error_code(), "not_found");
    assert_eq!(server.send(Method::GET, "/health", None, None).await.ok(), json!({ "status": "ok" }));

    // A form on another site cannot act with the visitor's session.
    let cookie = server.register("user@example.org").await;
    let request = axum::http::Request::builder()
        .method(Method::POST)
        .uri("/api/papers")
        .header("cookie", &cookie)
        .header("origin", "https://evil.example")
        .header("content-type", "application/json")
        .body(axum::body::Body::from(json!({ "thesis": "x" }).to_string()))
        .unwrap();
    let response = tower::ServiceExt::oneshot(tractate::api::router(server.app.clone()), request).await.unwrap();
    assert_eq!(response.status(), StatusCode::FORBIDDEN);
    assert_eq!(count(&server, "papers").await, 0);

    let malformed = server.as_user(&cookie).post("/api/papers", json!({ "thesis": 7 })).await;
    assert_eq!((malformed.status, malformed.error_code().as_str()), (StatusCode::BAD_REQUEST, "bad_request"));
    let too_long = server.as_user(&cookie).post("/api/papers", json!({ "thesis": "x".repeat(4001) })).await;
    assert_eq!(too_long.status, StatusCode::BAD_REQUEST);
}
