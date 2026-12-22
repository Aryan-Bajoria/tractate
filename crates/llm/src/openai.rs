//! OpenAI-compatible Chat Completions servers, hosted and local.

use std::error::Error;
use std::hash::{BuildHasher, RandomState};
use std::time::Duration;

use async_trait::async_trait;
use reqwest::header::RETRY_AFTER;
use reqwest::redirect::Policy;
use reqwest::{Client, Method, StatusCode, Url};
use serde_json::{Map, Value, json};

use crate::{ChatRequest, ChatResponse, Effort, LlmError, Provider, ProviderConfig, Usage, error_text, guard};

const MAX_RETRIES: u32 = 3;
const MAX_BACKOFF: Duration = Duration::from_secs(20);
const MAX_RETRY_AFTER: Duration = Duration::from_secs(60);
const NEW_LIMIT: &str = "max_completion_tokens";
const OLD_LIMIT: &str = "max_tokens";
const EFFORT: &str = "reasoning_effort";

pub(crate) struct OpenAi {
    http: Client,
    base: String,
    api_key: Option<String>,
    /// The token-limit parameter to try first.
    limit_param: &'static str,
    /// The wait before the first retry; it doubles from there.
    backoff: Duration,
}

/// A failed attempt, with the wait the server asked for.
const MAX_REPLY_BYTES: usize = 32 << 20;

struct Failure {
    error: LlmError,
    retry_after: Option<Duration>,
}

impl From<LlmError> for Failure {
    fn from(error: LlmError) -> Self {
        Self { error, retry_after: None }
    }
}

impl OpenAi {
    pub(crate) fn new(cfg: &ProviderConfig) -> Result<Self, LlmError> {
        let base = cfg.base_url.trim_end_matches('/').to_owned();
        let builder = Client::builder().timeout(cfg.timeout).redirect(Policy::none());
        let http = guard::harden(builder, cfg.allow_private_hosts)
            .build()
            .map_err(|error| LlmError::BadRequest(format!("could not set up the HTTP client: {error}")))?;
        let official = Url::parse(&base).is_ok_and(|url| url.host_str() == Some("api.openai.com"));
        let api_key = cfg.api_key.as_deref().map(str::trim);
        Ok(Self {
            http,
            base,
            api_key: api_key.filter(|key| !key.is_empty()).map(str::to_owned),
            limit_param: if official { NEW_LIMIT } else { OLD_LIMIT },
            backoff: Duration::from_secs(1),
        })
    }

    fn chat_body(&self, model: &str, req: &ChatRequest) -> Map<String, Value> {
        let mut messages = Vec::with_capacity(2);
        if !req.system.is_empty() {
            messages.push(json!({ "role": "system", "content": req.system }));
        }
        messages.push(json!({ "role": "user", "content": req.user }));
        let mut body = Map::new();
        body.insert("model".into(), model.into());
        body.insert("messages".into(), messages.into());
        body.insert(self.limit_param.into(), req.max_tokens.into());
        if let Some(effort) = effort_word(req.effort) {
            body.insert(EFFORT.into(), effort.into());
        }
        body
    }

    /// Sends a request, retrying transient failures, and returns the JSON of a successful reply.
    async fn send(&self, method: Method, path: &str, body: Option<&Map<String, Value>>) -> Result<Value, LlmError> {
        let mut attempt = 0;
        loop {
            let failure = match self.attempt(method.clone(), path, body).await {
                Ok(reply) => return Ok(reply),
                Err(failure) => failure,
            };
            if attempt == MAX_RETRIES || !failure.error.is_retryable() {
                return Err(failure.error);
            }
            let delay = retry_delay(failure.retry_after, attempt, self.backoff);
            tracing::debug!(attempt, ?delay, error = %failure.error, "retrying provider request");
            tokio::time::sleep(delay).await;
            attempt += 1;
        }
    }

    async fn attempt(&self, method: Method, path: &str, body: Option<&Map<String, Value>>) -> Result<Value, Failure> {
        let mut request = self.http.request(method, format!("{}/{path}", self.base));
        if let Some(key) = &self.api_key {
            request = request.bearer_auth(key);
        }
        if let Some(body) = body {
            request = request.json(body);
        }
        let response = request.send().await.map_err(transport_error)?;
        let status = response.status();
        let retry_after = response
            .headers()
            .get(RETRY_AFTER)
            .and_then(|value| value.to_str().ok()?.trim().parse().ok())
            .map(Duration::from_secs);
        let text = read_capped(response).await?;
        let reply = status.is_success().then(|| serde_json::from_str(&text).ok()).flatten();
        reply.ok_or_else(|| Failure { error: reply_error(status, &text, self.api_key.as_deref()), retry_after })
    }
}

#[async_trait]
impl Provider for OpenAi {
    async fn chat(&self, model: &str, req: &ChatRequest) -> Result<ChatResponse, LlmError> {
        let mut body = self.chat_body(model, req);
        let mut limit = self.limit_param;
        let mut renamed = false;
        loop {
            let complaint = match self.send(Method::POST, "chat/completions", Some(&body)).await {
                Ok(reply) => return parse_chat(&reply),
                Err(LlmError::BadRequest(complaint)) => complaint,
                Err(other) => return Err(other),
            };
            // Servers disagree on these two parameters, so adapt once to what this one accepts.
            if !renamed && rejects_param(&complaint, limit) {
                renamed = true;
                let other = if limit == OLD_LIMIT { NEW_LIMIT } else { OLD_LIMIT };
                tracing::debug!(from = limit, to = other, "renaming the token-limit parameter");
                if let Some(value) = body.remove(limit) {
                    body.insert(other.into(), value);
                }
                limit = other;
            } else if body.contains_key(EFFORT) && rejects_param(&complaint, EFFORT) {
                tracing::debug!("dropping reasoning_effort, which the server does not accept");
                body.remove(EFFORT);
            } else {
                return Err(LlmError::BadRequest(complaint));
            }
        }
    }

    async fn list_models(&self) -> Result<Vec<String>, LlmError> {
        let reply = self.send(Method::GET, "models", None).await?;
        let models = [&reply["data"], &reply["models"], &reply]
            .into_iter()
            .find_map(Value::as_array)
            .ok_or_else(|| invalid("the model list has an unexpected shape"))?;
        let mut ids: Vec<String> = models
            .iter()
            .filter_map(|model| {
                let named = model["id"].as_str().or_else(|| model["name"].as_str());
                named.or_else(|| model.as_str())
            })
            .map(str::to_owned)
            .collect();
        ids.sort_unstable();
        ids.dedup();
        Ok(ids)
    }
}

fn effort_word(effort: Effort) -> Option<&'static str> {
    match effort {
        Effort::Default => None,
        Effort::Low => Some("low"),
        Effort::Medium => Some("medium"),
        Effort::High | Effort::Max => Some("high"),
    }
}

fn invalid(reason: &str) -> LlmError {
    LlmError::InvalidResponse(reason.to_owned())
}

fn parse_chat(reply: &Value) -> Result<ChatResponse, LlmError> {
    let choice = reply["choices"].get(0).ok_or_else(|| invalid("the reply has no choices"))?;
    let finish = choice["finish_reason"].as_str();
    if finish == Some("content_filter") {
        return Err(LlmError::Refused("the provider's content filter stopped the reply".to_owned()));
    }
    let message = &choice["message"];
    let content = content_text(&message["content"]);
    let (text, inline) = split_thinking(&content);
    if text.is_empty()
        && let Some(refusal) = message["refusal"].as_str().filter(|text| !text.is_empty())
    {
        return Err(LlmError::Refused(error_text(refusal, None)));
    }
    let truncated = finish == Some("length");
    if text.is_empty() && !truncated {
        return Err(invalid("the reply has no text"));
    }

    let non_empty = |part: &&str| !part.is_empty();
    let reported = ["reasoning_content", "reasoning"]
        .into_iter()
        .filter_map(|key| message[key].as_str().map(str::trim))
        .find(non_empty);
    let thinking: Vec<&str> = reported.into_iter().chain(inline.into_iter().map(str::trim).filter(non_empty)).collect();
    let tokens = |key: &str| reply["usage"][key].as_u64().unwrap_or(0);
    Ok(ChatResponse {
        text,
        thinking: (!thinking.is_empty()).then(|| thinking.join("\n\n")),
        usage: Usage { input_tokens: tokens("prompt_tokens"), output_tokens: tokens("completion_tokens") },
        truncated,
    })
}

/// `content` is a string, null, or a list of parts, of which the text ones count.
fn content_text(content: &Value) -> String {
    match content {
        Value::String(text) => text.clone(),
        Value::Array(parts) => {
            parts.iter().filter(|part| part["type"] == "text").filter_map(|part| part["text"].as_str()).collect()
        }
        _ => String::new(),
    }
}

/// Moves the `<think>…</think>` blocks that local reasoning models write into their content out
/// of the text. A block left open by a cut-off reply runs to the end. A closing tag with no
/// opening one ends a block that the chat template opened before the reply began.
fn split_thinking(content: &str) -> (String, Vec<&str>) {
    const OPEN: &str = "<think>";
    const CLOSE: &str = "</think>";
    let (mut text, mut thoughts) = (String::new(), Vec::new());
    let mut rest = content;
    if let Some((thought, after)) = rest.split_once(CLOSE)
        && !thought.contains(OPEN)
    {
        thoughts.push(thought);
        rest = after;
    }
    while let Some((before, block)) = rest.split_once(OPEN) {
        text.push_str(before);
        let (thought, after) = block.split_once(CLOSE).unwrap_or((block, ""));
        thoughts.push(thought);
        rest = after;
    }
    text.push_str(rest);
    (text.trim().to_owned(), thoughts)
}

/// Whether a rejection says that the server does not take `param` at all, as opposed to
/// disliking its value. Compatible servers have no shared error code for this, so the wording
/// is all there is to go on.
fn rejects_param(complaint: &str, param: &str) -> bool {
    const REFUSALS: [&str; 9] = [
        "unsupported",
        "not supported",
        "does not support",
        "unknown",
        "unrecognized",
        "unrecognised",
        "unexpected",
        "not permitted",
        "not allowed",
    ];
    let complaint = complaint.to_ascii_lowercase();
    let named = complaint.contains(param) || complaint.contains(&param.replace('_', ""));
    named && REFUSALS.iter().any(|word| complaint.contains(word))
}

/// The wait before retry number `attempt` (from 0): what the server asked for, or else an
/// exponential backoff with a quarter of jitter either way.
fn retry_delay(retry_after: Option<Duration>, attempt: u32, backoff: Duration) -> Duration {
    if let Some(wait) = retry_after {
        return wait.min(MAX_RETRY_AFTER);
    }
    // The standard library's randomly keyed hasher is ample for jitter.
    let unit = (RandomState::new().hash_one(attempt) >> 11) as f64 / (1u64 << 53) as f64;
    let exponential = backoff.saturating_mul(1 << attempt.min(16));
    exponential.mul_f64(0.75 + unit / 2.0).min(MAX_BACKOFF)
}

/// Reads a reply into memory, up to a size no honest reply reaches. The address is the user's to choose, so
/// the server behind it is not trusted to stop sending.
async fn read_capped(mut response: reqwest::Response) -> Result<String, LlmError> {
    let mut body = Vec::new();
    while let Some(chunk) = response.chunk().await.map_err(transport_error)? {
        if body.len() + chunk.len() > MAX_REPLY_BYTES {
            return Err(LlmError::InvalidResponse("The provider sent more data than a reply can hold.".into()));
        }
        body.extend_from_slice(&chunk);
    }
    Ok(String::from_utf8_lossy(&body).into_owned())
}

fn transport_error(error: reqwest::Error) -> LlmError {
    // The URL adds nothing the caller does not know, and its query could hold a secret.
    let error = error.without_url();
    let mut causes = Vec::new();
    let mut next: Option<&(dyn Error + 'static)> = Some(&error);
    while let Some(cause) = next {
        // The guard's resolver refused the host; that is not a network fault.
        if let Some(blocked) = cause.downcast_ref::<LlmError>() {
            return blocked.clone();
        }
        causes.push(cause.to_string());
        next = cause.source();
    }
    let text = error_text(&causes.join(": "), None);
    if error.is_builder() { LlmError::BadRequest(text) } else { LlmError::Unavailable(text) }
}

fn reply_error(status: StatusCode, body: &str, api_key: Option<&str>) -> LlmError {
    let detail = error_text(&error_message(body), api_key);
    let text = if detail.is_empty() { format!("HTTP {status}") } else { format!("HTTP {status}: {detail}") };
    match status.as_u16() {
        401 | 403 => LlmError::Auth(text),
        429 => LlmError::RateLimited(text),
        408 | 500..=599 => LlmError::Unavailable(text),
        400..=499 => LlmError::BadRequest(text),
        _ => LlmError::InvalidResponse(text),
    }
}

/// The provider's own words for a failure: `error.message`, a string `error`, or else the body.
fn error_message(body: &str) -> String {
    let parsed: Option<Value> = serde_json::from_str(body).ok();
    // Gemini's compatible endpoint wraps the error object in a list.
    let root = parsed.as_ref().map(|value| value.get(0).unwrap_or(value));
    let message = root.and_then(|root| {
        let error = &root["error"];
        error["message"].as_str().or_else(|| error.as_str())
    });
    message.unwrap_or(body).trim().to_owned()
}

#[cfg(test)]
mod tests {
    use wiremock::matchers::{body_partial_json, header, method, path};
    use wiremock::{Mock, MockServer, ResponseTemplate};

    use super::*;
    use crate::Kind;

    const KEY: &str = "sk-test-0123456789";

    fn provider_at(base_url: &str, api_key: Option<&str>, allow_private_hosts: bool) -> OpenAi {
        let mut provider = OpenAi::new(&ProviderConfig {
            kind: Kind::OpenAi,
            base_url: base_url.to_owned(),
            api_key: api_key.map(str::to_owned),
            allow_private_hosts,
            timeout: Duration::from_secs(5),
        })
        .unwrap();
        provider.backoff = Duration::from_millis(1);
        provider
    }

    fn provider(server: &MockServer) -> OpenAi {
        provider_at(&format!("{}/v1/", server.uri()), Some(KEY), true)
    }

    fn request(effort: Effort) -> ChatRequest {
        ChatRequest {
            system: "You write LaTeX.".to_owned(),
            user: "Draft the abstract.".to_owned(),
            max_tokens: 64,
            effort,
        }
    }

    fn completion(message: Value, finish_reason: &str) -> Value {
        json!({
            "choices": [{ "index": 0, "message": message, "finish_reason": finish_reason }],
            "usage": { "prompt_tokens": 11, "completion_tokens": 7, "total_tokens": 18 },
        })
    }

    fn says(text: &str) -> Value {
        completion(json!({ "role": "assistant", "content": text }), "stop")
    }

    fn rejection(message: &str) -> ResponseTemplate {
        ResponseTemplate::new(400).set_body_json(json!({
            "error": { "message": message, "type": "invalid_request_error" }
        }))
    }

    async fn serve(server: &MockServer, status: u16, body: Value) {
        Mock::given(method("POST"))
            .and(path("/v1/chat/completions"))
            .respond_with(ResponseTemplate::new(status).set_body_json(body))
            .mount(server)
            .await;
    }

    #[tokio::test]
    async fn a_reply_that_never_stops_is_cut_off() {
        let server = MockServer::start().await;
        let endless = ResponseTemplate::new(200).set_body_bytes(vec![b' '; MAX_REPLY_BYTES + 1]);
        Mock::given(method("POST")).and(path("/v1/chat/completions")).respond_with(endless).mount(&server).await;
        let outcome = provider(&server).chat("m", &request(Effort::Default)).await;
        assert!(matches!(outcome, Err(LlmError::InvalidResponse(_))), "{outcome:?}");
    }

    async fn chat_with(status: u16, body: Value) -> Result<ChatResponse, LlmError> {
        let server = MockServer::start().await;
        serve(&server, status, body).await;
        provider(&server).chat("m", &request(Effort::Default)).await
    }

    async fn sent_bodies(server: &MockServer) -> Vec<Value> {
        let requests = server.received_requests().await.unwrap();
        requests.iter().map(|request| request.body_json().unwrap()).collect()
    }

    #[tokio::test]
    async fn success_sends_the_expected_request() {
        let server = MockServer::start().await;
        Mock::given(method("POST"))
            .and(path("/v1/chat/completions"))
            .and(header("authorization", format!("Bearer {KEY}").as_str()))
            .respond_with(ResponseTemplate::new(200).set_body_json(says("\\begin{abstract}")))
            .expect(1)
            .mount(&server)
            .await;

        let response = provider(&server).chat("some-model", &request(Effort::Max)).await.unwrap();

        assert_eq!(response.text, "\\begin{abstract}");
        assert_eq!(response.thinking, None);
        assert!(!response.truncated);
        assert_eq!(response.usage, Usage { input_tokens: 11, output_tokens: 7 });
        assert_eq!(
            sent_bodies(&server).await,
            [json!({
                "model": "some-model",
                "messages": [
                    { "role": "system", "content": "You write LaTeX." },
                    { "role": "user", "content": "Draft the abstract." },
                ],
                "max_tokens": 64,
                "reasoning_effort": "high",
            })]
        );
    }

    #[tokio::test]
    async fn default_effort_and_empty_system_are_left_out() {
        let server = MockServer::start().await;
        serve(&server, 200, says("ok")).await;
        let request = ChatRequest { system: String::new(), ..request(Effort::Default) };
        provider(&server).chat("m", &request).await.unwrap();
        assert_eq!(
            sent_bodies(&server).await,
            [json!({
                "model": "m",
                "messages": [{ "role": "user", "content": "Draft the abstract." }],
                "max_tokens": 64,
            })]
        );
    }

    #[test]
    fn effort_words() {
        assert_eq!(effort_word(Effort::Default), None);
        assert_eq!(effort_word(Effort::Low), Some("low"));
        assert_eq!(effort_word(Effort::Medium), Some("medium"));
        assert_eq!(effort_word(Effort::High), Some("high"));
        assert_eq!(effort_word(Effort::Max), Some("high"));
    }

    #[tokio::test]
    async fn no_authorization_header_without_a_key() {
        for key in [None, Some("  ")] {
            let server = MockServer::start().await;
            serve(&server, 200, says("ok")).await;
            let provider = provider_at(&format!("{}/v1", server.uri()), key, true);
            provider.chat("m", &request(Effort::Default)).await.unwrap();
            let requests = server.received_requests().await.unwrap();
            assert_eq!(requests.len(), 1);
            assert!(!requests[0].headers.contains_key("authorization"));
        }
    }

    #[tokio::test]
    async fn content_as_parts() {
        let message = json!({ "role": "assistant", "content": [
            { "type": "text", "text": "Hello, " },
            { "type": "image_url", "image_url": { "url": "data:," } },
            { "type": "text", "text": "world." },
        ]});
        let response = chat_with(200, completion(message, "stop")).await.unwrap();
        assert_eq!(response.text, "Hello, world.");
    }

    #[tokio::test]
    async fn reasoning_fields() {
        for field in ["reasoning_content", "reasoning"] {
            let message = json!({ "role": "assistant", "content": "42", field: " Six times seven. " });
            let response = chat_with(200, completion(message, "stop")).await.unwrap();
            assert_eq!(response.text, "42");
            assert_eq!(response.thinking.as_deref(), Some("Six times seven."));
        }
        let both = json!({ "content": "42", "reasoning_content": "", "reasoning": "Same." });
        let response = chat_with(200, completion(both, "stop")).await.unwrap();
        assert_eq!(response.thinking.as_deref(), Some("Same."));
    }

    #[test]
    fn inline_thinking_is_split_out() {
        let cases = [
            ("plain answer", "plain answer", vec![]),
            ("<think>plan</think>\n\nanswer", "answer", vec!["plan"]),
            ("<think>one</think>first <think>two</think>second", "first second", vec!["one", "two"]),
            ("answer so far <think>cut off mid", "answer so far", vec!["cut off mid"]),
            ("<think>only thinking, cut off", "", vec!["only thinking, cut off"]),
            ("opened by the template</think>answer", "answer", vec!["opened by the template"]),
            ("first</think>a<think>second</think>b", "ab", vec!["first", "second"]),
            ("<think></think>answer", "answer", vec![""]),
        ];
        for (content, text, thoughts) in cases {
            assert_eq!(split_thinking(content), (text.to_owned(), thoughts), "{content:?}");
        }
    }

    #[tokio::test]
    async fn inline_thinking_joins_the_reported_reasoning() {
        let message = json!({
            "content": "<think>\nfirst\n</think>\nAnswer.<think></think>",
            "reasoning_content": "reported",
        });
        let response = chat_with(200, completion(message, "stop")).await.unwrap();
        assert_eq!(response.text, "Answer.");
        assert_eq!(response.thinking.as_deref(), Some("reported\n\nfirst"));
    }

    #[tokio::test]
    async fn length_means_truncated() {
        let response = chat_with(200, completion(json!({ "content": "half a sen" }), "length")).await.unwrap();
        assert!(response.truncated);
        assert_eq!(response.text, "half a sen");

        let cut_while_thinking = json!({ "content": "<think>still working" });
        let response = chat_with(200, completion(cut_while_thinking, "length")).await.unwrap();
        assert!(response.truncated);
        assert_eq!(response.text, "");
        assert_eq!(response.thinking.as_deref(), Some("still working"));
    }

    #[tokio::test]
    async fn refusals() {
        let filtered = chat_with(200, completion(json!({ "content": null }), "content_filter")).await;
        assert!(matches!(filtered, Err(LlmError::Refused(_))), "{filtered:?}");

        let message = json!({ "content": null, "refusal": "I can't help with that." });
        let refused = chat_with(200, completion(message, "stop")).await;
        assert_eq!(refused.unwrap_err(), LlmError::Refused("I can't help with that.".to_owned()));
    }

    #[tokio::test]
    async fn unusable_replies() {
        let replies = [
            json!({ "choices": [] }),
            json!({ "object": "chat.completion" }),
            completion(json!({ "content": null }), "stop"),
            completion(json!({ "content": "  \n" }), "stop"),
            completion(json!({ "content": "<think>all thought</think>" }), "stop"),
        ];
        for reply in replies {
            let result = chat_with(200, reply.clone()).await;
            assert!(matches!(result, Err(LlmError::InvalidResponse(_))), "{reply}: {result:?}");
        }

        let server = MockServer::start().await;
        Mock::given(method("POST"))
            .respond_with(ResponseTemplate::new(200).set_body_string("<html>welcome</html>"))
            .mount(&server)
            .await;
        let error = provider(&server).chat("m", &request(Effort::Default)).await.unwrap_err();
        assert_eq!(error, LlmError::InvalidResponse("HTTP 200 OK: <html>welcome</html>".to_owned()));
    }

    #[tokio::test]
    async fn missing_usage_counts_as_zero() {
        let reply = json!({ "choices": [{ "message": { "content": "ok" } }] });
        let response = chat_with(200, reply).await.unwrap();
        assert_eq!(response.usage, Usage::default());
        assert!(!response.truncated);
    }

    #[tokio::test]
    async fn statuses_map_to_errors() {
        let error = |message: &str| json!({ "error": { "message": message } });
        type Check = fn(&LlmError) -> bool;
        let cases: [(u16, Check); 7] = [
            (401, |e| matches!(e, LlmError::Auth(_))),
            (403, |e| matches!(e, LlmError::Auth(_))),
            (400, |e| matches!(e, LlmError::BadRequest(_))),
            (404, |e| matches!(e, LlmError::BadRequest(_))),
            (422, |e| matches!(e, LlmError::BadRequest(_))),
            (302, |e| matches!(e, LlmError::InvalidResponse(_))),
            (503, |e| matches!(e, LlmError::Unavailable(_))),
        ];
        for (status, is_expected) in cases {
            let failure = chat_with(status, error("nope")).await.unwrap_err();
            assert!(is_expected(&failure), "{status}: {failure:?}");
            assert!(failure.to_string().contains("nope"), "{failure}");
        }
    }

    #[tokio::test]
    async fn unauthorized_is_not_retried_and_never_shows_the_key() {
        let server = MockServer::start().await;
        Mock::given(method("POST"))
            .respond_with(ResponseTemplate::new(401).set_body_json(json!({
                "error": { "message": format!("Incorrect API key provided: {KEY}.") }
            })))
            .expect(1)
            .mount(&server)
            .await;
        let error = provider(&server).chat("m", &request(Effort::Default)).await.unwrap_err();
        assert_eq!(error, LlmError::Auth("HTTP 401 Unauthorized: Incorrect API key provided: [redacted].".to_owned()));
    }

    #[test]
    fn error_messages() {
        let cases = [
            (r#"{"error":{"message":"bad model","code":404}}"#, "bad model"),
            (r#"{"error":"model not loaded"}"#, "model not loaded"),
            (r#"[{"error":{"code":400,"message":"API key not valid"}}]"#, "API key not valid"),
            (r#"{"detail":"Not Found"}"#, r#"{"detail":"Not Found"}"#),
            (" upstream timed out\n", "upstream timed out"),
            ("", ""),
        ];
        for (body, message) in cases {
            assert_eq!(error_message(body), message, "{body}");
        }

        let long = reply_error(StatusCode::BAD_GATEWAY, &"x".repeat(2000), None).to_string();
        assert!(long.chars().count() < 600, "{}", long.len());
        assert_eq!(
            reply_error(StatusCode::BAD_GATEWAY, "", None),
            LlmError::Unavailable("HTTP 502 Bad Gateway".to_owned())
        );
        assert!(matches!(reply_error(StatusCode::REQUEST_TIMEOUT, "", None), LlmError::Unavailable(_)));
    }

    #[tokio::test]
    async fn rate_limit_then_success() {
        let server = MockServer::start().await;
        Mock::given(method("POST"))
            .respond_with(ResponseTemplate::new(429).set_body_json(json!({
                "error": { "message": "slow down" }
            })))
            .up_to_n_times(1)
            .expect(1)
            .mount(&server)
            .await;
        Mock::given(method("POST"))
            .respond_with(ResponseTemplate::new(200).set_body_json(says("made it")))
            .expect(1)
            .mount(&server)
            .await;
        let response = provider(&server).chat("m", &request(Effort::Default)).await.unwrap();
        assert_eq!(response.text, "made it");
    }

    #[tokio::test]
    async fn persistent_failure_exhausts_the_retry_budget() {
        type Check = fn(&LlmError) -> bool;
        let cases: [(u16, Check); 2] =
            [(500, |e| matches!(e, LlmError::Unavailable(_))), (429, |e| matches!(e, LlmError::RateLimited(_)))];
        for (status, is_expected) in cases {
            let server = MockServer::start().await;
            Mock::given(method("POST"))
                .respond_with(ResponseTemplate::new(status).set_body_string("overloaded"))
                .expect(u64::from(MAX_RETRIES) + 1)
                .mount(&server)
                .await;
            let error = provider(&server).chat("m", &request(Effort::Default)).await.unwrap_err();
            assert!(is_expected(&error), "{status}: {error:?}");
            assert!(error.to_string().contains("overloaded"));
        }
    }

    #[test]
    fn retry_delays() {
        let second = Duration::from_secs(1);
        for (attempt, nominal) in [(0, 1.0), (1, 2.0), (2, 4.0)] {
            for _ in 0..50 {
                let delay = retry_delay(None, attempt, second).as_secs_f64();
                assert!((nominal * 0.75..=nominal * 1.25).contains(&delay), "attempt {attempt}: {delay}");
            }
        }
        assert_eq!(retry_delay(None, 10, second), MAX_BACKOFF);
        assert_eq!(retry_delay(None, u32::MAX, second), MAX_BACKOFF);
        assert_eq!(retry_delay(Some(Duration::from_secs(7)), 0, second), Duration::from_secs(7));
        assert_eq!(retry_delay(Some(Duration::from_secs(3600)), 0, second), MAX_RETRY_AFTER);
    }

    #[tokio::test]
    async fn retry_after_header_is_honoured() {
        let server = MockServer::start().await;
        Mock::given(method("POST"))
            .respond_with(ResponseTemplate::new(429).insert_header("retry-after", "1"))
            .up_to_n_times(1)
            .mount(&server)
            .await;
        Mock::given(method("POST"))
            .respond_with(ResponseTemplate::new(200).set_body_json(says("ok")))
            .mount(&server)
            .await;
        let started = std::time::Instant::now();
        provider(&server).chat("m", &request(Effort::Default)).await.unwrap();
        assert!(started.elapsed() >= Duration::from_secs(1));
    }

    #[tokio::test]
    async fn connection_failure_is_unavailable() {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let address = format!("http://{}", listener.local_addr().unwrap());
        drop(listener);
        let error = provider_at(&address, None, true).chat("m", &request(Effort::Default)).await.unwrap_err();
        assert!(matches!(error, LlmError::Unavailable(_)), "{error:?}");
        assert!(!error.to_string().contains(&address), "{error}");
    }

    #[tokio::test]
    async fn slow_server_is_unavailable() {
        let server = MockServer::start().await;
        Mock::given(method("POST"))
            .respond_with(ResponseTemplate::new(200).set_body_json(says("late")).set_delay(Duration::from_secs(5)))
            .mount(&server)
            .await;
        let mut provider = OpenAi::new(&ProviderConfig {
            kind: Kind::OpenAi,
            base_url: server.uri(),
            api_key: None,
            allow_private_hosts: true,
            timeout: Duration::from_millis(50),
        })
        .unwrap();
        provider.backoff = Duration::from_millis(1);
        let error = provider.chat("m", &request(Effort::Default)).await.unwrap_err();
        assert!(matches!(error, LlmError::Unavailable(_)), "{error:?}");
        let attempts = server.received_requests().await.unwrap().len();
        assert_eq!(attempts, MAX_RETRIES as usize + 1);
    }

    #[tokio::test]
    async fn token_limit_parameter_is_renamed_once() {
        let server = MockServer::start().await;
        Mock::given(body_partial_json(json!({ "max_tokens": 64 })))
            .respond_with(rejection(
                "Unsupported parameter: 'max_tokens' is not supported with this model. \
                 Use 'max_completion_tokens' instead.",
            ))
            .expect(1)
            .mount(&server)
            .await;
        Mock::given(body_partial_json(json!({ "max_completion_tokens": 64 })))
            .respond_with(ResponseTemplate::new(200).set_body_json(says("ok")))
            .expect(1)
            .mount(&server)
            .await;
        let response = provider(&server).chat("m", &request(Effort::Low)).await.unwrap();
        assert_eq!(response.text, "ok");
        let bodies = sent_bodies(&server).await;
        assert!(bodies[1].get("max_tokens").is_none());
        assert_eq!(bodies[1]["reasoning_effort"], "low");
    }

    #[tokio::test]
    async fn token_limit_parameter_is_renamed_the_other_way() {
        let server = MockServer::start().await;
        Mock::given(body_partial_json(json!({ "max_completion_tokens": 64 })))
            .respond_with(rejection("Unrecognized request argument supplied: max_completion_tokens"))
            .expect(1)
            .mount(&server)
            .await;
        Mock::given(body_partial_json(json!({ "max_tokens": 64 })))
            .respond_with(ResponseTemplate::new(200).set_body_json(says("ok")))
            .expect(1)
            .mount(&server)
            .await;
        let mut provider = provider(&server);
        provider.limit_param = NEW_LIMIT;
        provider.chat("m", &request(Effort::Default)).await.unwrap();
    }

    #[tokio::test]
    async fn a_server_that_rejects_both_limit_names_fails_after_one_rename() {
        let server = MockServer::start().await;
        Mock::given(method("POST"))
            .respond_with(rejection("unknown fields: max_tokens, max_completion_tokens"))
            .expect(2)
            .mount(&server)
            .await;
        let error = provider(&server).chat("m", &request(Effort::Default)).await.unwrap_err();
        assert!(matches!(error, LlmError::BadRequest(_)), "{error:?}");
    }

    #[tokio::test]
    async fn reasoning_effort_is_dropped_when_rejected() {
        let server = MockServer::start().await;
        Mock::given(body_partial_json(json!({ "reasoning_effort": "medium" })))
            .respond_with(rejection("Unrecognized request argument supplied: reasoning_effort"))
            .expect(1)
            .mount(&server)
            .await;
        Mock::given(method("POST"))
            .respond_with(ResponseTemplate::new(200).set_body_json(says("ok")))
            .expect(1)
            .mount(&server)
            .await;
        let response = provider(&server).chat("m", &request(Effort::Medium)).await.unwrap();
        assert_eq!(response.text, "ok");
        let bodies = sent_bodies(&server).await;
        assert!(bodies[1].get("reasoning_effort").is_none());
        assert_eq!(bodies[1]["max_tokens"], 64);
    }

    #[tokio::test]
    async fn both_parameters_can_be_adapted_in_one_call() {
        let server = MockServer::start().await;
        Mock::given(body_partial_json(json!({ "max_tokens": 64 })))
            .respond_with(rejection("'max_tokens' is not supported"))
            .expect(1)
            .mount(&server)
            .await;
        Mock::given(body_partial_json(json!({ "reasoning_effort": "high" })))
            .respond_with(rejection("this model does not support reasoningEffort"))
            .expect(1)
            .mount(&server)
            .await;
        Mock::given(method("POST"))
            .respond_with(ResponseTemplate::new(200).set_body_json(says("ok")))
            .expect(1)
            .mount(&server)
            .await;
        provider(&server).chat("m", &request(Effort::High)).await.unwrap();
        assert_eq!(
            sent_bodies(&server).await[2],
            json!({
                "model": "m",
                "messages": [
                    { "role": "system", "content": "You write LaTeX." },
                    { "role": "user", "content": "Draft the abstract." },
                ],
                "max_completion_tokens": 64,
            })
        );
    }

    #[tokio::test]
    async fn other_bad_requests_are_returned_as_they_are() {
        let server = MockServer::start().await;
        Mock::given(method("POST"))
            .respond_with(rejection("max_tokens is too large: 64. The limit is 32."))
            .expect(1)
            .mount(&server)
            .await;
        let error = provider(&server).chat("m", &request(Effort::High)).await.unwrap_err();
        assert_eq!(
            error,
            LlmError::BadRequest("HTTP 400 Bad Request: max_tokens is too large: 64. The limit is 32.".to_owned())
        );
    }

    #[test]
    fn parameter_rejections() {
        let rejected = [
            ("Unsupported parameter: 'max_tokens' is not supported with this model.", OLD_LIMIT),
            ("Unrecognized request argument supplied: max_completion_tokens", NEW_LIMIT),
            ("Unknown name \"reasoning_effort\": Cannot find field.", EFFORT),
            ("body.reasoning_effort: Extra inputs are not permitted", EFFORT),
            ("Model does not support parameter reasoningEffort.", EFFORT),
            ("property 'reasoning_effort' is unsupported", EFFORT),
        ];
        for (complaint, param) in rejected {
            assert!(rejects_param(complaint, param), "{complaint}");
        }
        let accepted = [
            ("max_tokens is too large: 100000", OLD_LIMIT),
            ("reasoning_effort must be one of low, medium, high", EFFORT),
            ("The model `m` does not exist", EFFORT),
        ];
        for (complaint, param) in accepted {
            assert!(!rejects_param(complaint, param), "{complaint}");
        }
    }

    #[test]
    fn first_limit_parameter_depends_on_the_host() {
        let limit = |base_url| provider_at(base_url, None, true).limit_param;
        assert_eq!(limit("https://api.openai.com/v1"), NEW_LIMIT);
        assert_eq!(limit("https://api.openai.com/v1/"), NEW_LIMIT);
        assert_eq!(limit("https://openrouter.ai/api/v1"), OLD_LIMIT);
        assert_eq!(limit("https://api.openai.com.example.org/v1"), OLD_LIMIT);
        assert_eq!(limit("http://localhost:11434/v1"), OLD_LIMIT);
    }

    #[tokio::test]
    async fn model_list_shapes() {
        let shapes = [
            json!({ "object": "list", "data": [{ "id": "b" }, { "id": "a" }, { "id": "b" }] }),
            json!([{ "id": "b", "type": "chat" }, { "id": "a" }]),
            json!({ "models": [{ "name": "b" }, { "id": "a" }] }),
            json!({ "data": ["b", "a"] }),
        ];
        for shape in shapes {
            let server = MockServer::start().await;
            Mock::given(method("GET"))
                .and(path("/v1/models"))
                .and(header("authorization", format!("Bearer {KEY}").as_str()))
                .respond_with(ResponseTemplate::new(200).set_body_json(shape.clone()))
                .mount(&server)
                .await;
            let models = provider(&server).list_models().await;
            assert_eq!(models, Ok(vec!["a".to_owned(), "b".to_owned()]), "{shape}");
        }

        let server = MockServer::start().await;
        Mock::given(method("GET"))
            .respond_with(ResponseTemplate::new(200).set_body_json(json!({ "object": "list" })))
            .mount(&server)
            .await;
        let odd = provider(&server).list_models().await;
        assert!(matches!(odd, Err(LlmError::InvalidResponse(_))), "{odd:?}");

        let server = MockServer::start().await;
        Mock::given(method("GET")).respond_with(ResponseTemplate::new(401)).mount(&server).await;
        let denied = provider(&server).list_models().await;
        assert_eq!(denied, Err(LlmError::Auth("HTTP 401 Unauthorized".to_owned())));
    }

    #[tokio::test]
    async fn redirects_are_not_followed() {
        let target = MockServer::start().await;
        serve(&target, 200, says("from elsewhere")).await;
        let server = MockServer::start().await;
        let location = format!("{}/v1/chat/completions", target.uri());
        Mock::given(method("POST"))
            .respond_with(ResponseTemplate::new(307).insert_header("location", location.as_str()))
            .mount(&server)
            .await;
        let error = provider(&server).chat("m", &request(Effort::Default)).await.unwrap_err();
        assert!(matches!(error, LlmError::InvalidResponse(_)), "{error:?}");
        assert!(target.received_requests().await.unwrap().is_empty());
    }

    #[tokio::test]
    async fn a_name_that_resolves_to_a_private_address_is_blocked() {
        let server = MockServer::start().await;
        serve(&server, 200, says("should not be reached")).await;
        let port = server.address().port();
        // `build` would refuse this name outright; going around it leaves the resolver to object.
        let guarded = provider_at(&format!("http://localhost:{port}/v1"), None, false);
        let error = guarded.chat("m", &request(Effort::Default)).await.unwrap_err();
        assert!(matches!(error, LlmError::Blocked(_)), "{error:?}");
        assert!(server.received_requests().await.unwrap().is_empty());

        let open = provider_at(&format!("http://localhost:{port}/v1"), None, true);
        assert!(open.chat("m", &request(Effort::Default)).await.is_ok());
    }
}
