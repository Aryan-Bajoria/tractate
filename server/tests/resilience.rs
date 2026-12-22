//! Runs keep going when a model fails or writes LaTeX that does not compile, and fail cleanly when none can answer.

mod common;

use std::sync::atomic::{AtomicUsize, Ordering};

use common::{Server, User};
use llm::{ChatRequest, Effort};
use serde_json::{Value, json};
use tractate::swarm::demo;
use wiremock::matchers::{method, path};
use wiremock::{Mock, MockServer, Request, Respond, ResponseTemplate};

const THESIS: &str = "Language models that can call external tools make fewer factual errors in chemistry.";
const BROKEN_LATEX: &str = "Tools help \\citep{invented2031}. \\textbf{An unclosed group, a stray $ sign & more.\n\n\
                            \\begin{figure}\\includegraphics{missing.png}\\end{figure}\n\nA second paragraph that is fine.";

/// An OpenAI-compatible server whose models answer like the demo provider, optionally badly.
#[derive(Default)]
struct Backend {
    broken_latex: bool,
    briefs: AtomicUsize,
}

impl Respond for Backend {
    fn respond(&self, request: &Request) -> ResponseTemplate {
        let body: Value = serde_json::from_slice(&request.body).unwrap();
        let said = |role: &str| {
            let messages = body["messages"].as_array().unwrap();
            messages
                .iter()
                .find(|m| m["role"] == role)
                .and_then(|m| m["content"].as_str())
                .unwrap_or_default()
                .to_owned()
        };
        let chat =
            ChatRequest { system: said("system"), user: said("user"), max_tokens: 1000, effort: Effort::Default };
        let task = chat.user.lines().next().unwrap_or_default().trim_start_matches("# Task: ").to_owned();
        let mut text = demo::reply(body["model"].as_str().unwrap(), &chat).unwrap().text;
        if self.broken_latex && matches!(task.as_str(), "draft" | "repair") {
            text = BROKEN_LATEX.to_owned();
        }
        // The first brief is prose where JSON was asked for.
        if self.broken_latex && task == "brief" && self.briefs.fetch_add(1, Ordering::SeqCst) == 0 {
            text = "Here is my brief: it is not JSON.".to_owned();
        }
        ResponseTemplate::new(200).set_body_json(json!({
            "choices": [{ "index": 0, "message": { "role": "assistant", "content": text }, "finish_reason": "stop" }],
            "usage": { "prompt_tokens": 12, "completion_tokens": 34 },
        }))
    }
}

async fn openai_server(respond: impl Respond + 'static) -> MockServer {
    let server = MockServer::start().await;
    Mock::given(method("POST")).and(path("/v1/chat/completions")).respond_with(respond).mount(&server).await;
    server
}

/// Registers an OpenAI-compatible provider at `backend` with these models, and returns their ids.
async fn add_models(user: &User<'_>, name: &str, backend: &MockServer, models: &[&str]) -> Vec<String> {
    let body = json!({ "name": name, "kind": "openai", "base_url": format!("{}/v1", backend.uri()), "api_key": "sk-test-key-123456" });
    let provider = user.post("/api/providers", body).await.ok();
    let mut ids = Vec::new();
    for model in models {
        let url = format!("/api/providers/{}/models", provider["id"].as_str().unwrap());
        ids.push(user.post(&url, json!({ "model": model })).await.ok()["id"].as_str().unwrap().to_owned());
    }
    ids
}

fn write(models: &[String]) -> Value {
    json!({ "kind": "write", "models": models, "depth": "quick", "target_words": 900, "research": true })
}

async fn start() -> Server {
    Server::start(&[("ALLOW_PRIVATE_PROVIDER_HOSTS", "true")]).await
}

#[tokio::test(flavor = "multi_thread")]
async fn a_failing_model_is_covered_by_the_others() {
    let server = start().await;
    let cookie = server.register("author@example.org").await;
    let user = server.as_user(&cookie);
    let good = openai_server(Backend::default()).await;
    let refusing =
        openai_server(ResponseTemplate::new(401).set_body_json(json!({ "error": { "message": "bad key" } }))).await;
    let mut models = add_models(&user, "Revoked", &refusing, &["revoked-model"]).await;
    models.extend(add_models(&user, "Working", &good, &["model-one", "model-two"]).await);
    let paper = user.new_paper(THESIS).await;

    let run = user.run(&paper, write(&models)).await;
    assert_eq!(run["status"], "succeeded", "{run}");
    assert_eq!(run["usage"]["input_tokens"].as_u64().unwrap() % 12, 0, "token use is the sum the provider reported");

    let events = user.events(&paper).await;
    let failures: Vec<&Value> = events.iter().filter(|e| e["kind"] == "agent.failed").collect();
    assert!(!failures.is_empty());
    assert!(
        failures.iter().all(|e| e["data"]["error"].as_str().unwrap().to_lowercase().contains("key")),
        "{failures:?}"
    );
    assert!(failures.iter().any(|e| e["data"]["retry_with"].is_string()), "another model takes over");

    let detail = user.get(&format!("/api/papers/{paper}")).await.ok();
    let revoked =
        detail["authors"].as_array().unwrap().iter().find(|a| a["label"] == "revoked-model").unwrap()["idx"].clone();
    assert!(
        detail["head"]["spans"].as_array().unwrap().iter().all(|s| s[0] != revoked),
        "a model that never answered wrote nothing"
    );
    assert!(user.get(&format!("/api/papers/{paper}/pdf")).await.bytes.starts_with(b"%PDF"));
    let sent = good.received_requests().await.unwrap();
    assert!(
        sent.iter().all(|r| r.headers["authorization"] == "Bearer sk-test-key-123456"),
        "the stored key is used for the provider"
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn a_run_fails_cleanly_when_no_model_answers() {
    let server = start().await;
    let cookie = server.register("author@example.org").await;
    let user = server.as_user(&cookie);
    let refusing =
        openai_server(ResponseTemplate::new(401).set_body_json(json!({ "error": { "message": "bad key" } }))).await;
    let models = add_models(&user, "Revoked", &refusing, &["revoked-model"]).await;
    let paper = user.new_paper(THESIS).await;

    let run = user.run(&paper, write(&models)).await;
    assert_eq!(run["status"], "failed");
    let error = run["error"].as_str().unwrap();
    assert!(error.contains("revoked-model") && !error.contains("sk-test"), "{error}");
    let detail = user.get(&format!("/api/papers/{paper}")).await.ok();
    assert_eq!((detail["paper"]["status"].as_str(), detail["active_run"].is_null()), (Some("failed"), true));
    assert_eq!(user.events(&paper).await.last().unwrap()["kind"], "run.failed");

    // Nothing is left locked: the same paper can be run again with a working model.
    let working = add_models(&user, "Working", &openai_server(Backend::default()).await, &["model-one"]).await;
    assert_eq!(user.run(&paper, write(&working)).await["status"], "succeeded");
}

#[tokio::test(flavor = "multi_thread")]
async fn latex_that_does_not_compile_never_reaches_the_final_paper() {
    let server = start().await;
    let cookie = server.register("author@example.org").await;
    let user = server.as_user(&cookie);
    let sloppy = openai_server(Backend { broken_latex: true, ..Backend::default() }).await;
    let models = add_models(&user, "Sloppy", &sloppy, &["sloppy-one", "sloppy-two"]).await;
    let paper = user.new_paper(THESIS).await;

    let run = user.run(&paper, write(&models)).await;
    assert_eq!(run["status"], "succeeded", "{run}");
    let head = user.get(&format!("/api/papers/{paper}")).await.ok()["head"].clone();
    let source = head["tex"].as_str().unwrap();
    assert!(!source.contains("invented2031"), "a citation that was never retrieved is removed");
    assert!(!source.contains("includegraphics") && source.contains("A second paragraph that is fine."));
    let compiled = user.post(&format!("/api/papers/{paper}/compile"), json!({})).await.ok();
    assert_eq!(compiled["ok"], true, "{}", compiled["errors"]);

    let events = user.events(&paper).await;
    let warnings: Vec<&str> =
        events.iter().filter(|e| e["kind"] == "warning").filter_map(|e| e["data"]["message"].as_str()).collect();
    assert!(warnings.iter().any(|w| w.contains("reduced to plain text")), "the fallback is reported: {warnings:?}");
    assert!(
        events.iter().any(|e| e["kind"] == "agent.completed" && e["data"]["task"] == "repair"),
        "the model is asked to repair first"
    );
    assert!(
        events.iter().filter(|e| e["kind"] == "agent.completed" && e["data"]["task"] == "brief").count() >= 2,
        "bad JSON is asked for again"
    );
}
