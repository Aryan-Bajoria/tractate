//! Claude models, through Anthropic's SDK.

use anthropic::error::{ApiErrorKind, RequestError};
use anthropic::transport::ReqwestClient;
use anthropic::types::messages::{
    ContentBlock, EffortLevel, Message, MessageCreateParams, MessageParam, OutputConfig, StopDetails, StopReason,
    ThinkingConfigAdaptive, ThinkingDisplayMode,
};
use anthropic::types::models::ModelListParams;
use anthropic::{Client, Error};
use async_trait::async_trait;
use std::fmt::Write;
use std::time::Duration;

use crate::{
    ChatRequest, ChatResponse, Effort, LlmError, MAX_REPLY_BYTES, Provider, ProviderConfig, Usage, error_text, guard,
};

/// A reply may take this many times the wait allowed for any one part of it.
const WHOLE_REPLY_FACTOR: u32 = 6;
/// A stream event carries a few words; one this large is not part of a reply.
const MAX_EVENT_BYTES: usize = 1 << 20;
/// The events of one reply, measured as their debug text, which is never shorter than what they add to the
/// reply. The longest honest reply comes to about a quarter of this.
const MAX_STREAM_CHARS: usize = 64 << 20;
/// More models than any account lists.
const MAX_LISTED_MODELS: usize = 5000;

/// The address is the user's to choose, so the server behind it is not trusted to finish or to stay small.
pub(crate) struct Anthropic {
    client: Client,
    /// The longest a model list, or one part of a reply, may take.
    timeout: Duration,
    max_stream_chars: usize,
}

/// Adds up the length of what is written to it.
struct Length(usize);

impl Write for Length {
    fn write_str(&mut self, text: &str) -> std::fmt::Result {
        self.0 += text.len();
        Ok(())
    }
}

impl Anthropic {
    pub(crate) fn new(cfg: &ProviderConfig) -> Result<Self, LlmError> {
        let http = ReqwestClient::configure(|builder| guard::harden(builder, cfg.allow_private_hosts))
            .map_err(|error| LlmError::BadRequest(error.to_string()))?;
        // `Client::builder()` reads no ANTHROPIC_* variables, unlike `Client::from_env()`.
        let mut builder = Client::builder()
            .base_url(cfg.base_url.as_str())
            .http_client(http)
            // Bounds the wait for the response to start and each wait for more of the stream.
            .timeout(cfg.timeout)
            .max_event_bytes(MAX_EVENT_BYTES)
            .max_response_bytes(MAX_REPLY_BYTES)
            // A redirect could lead to an address that the guard has not checked.
            .max_redirects(0);
        if let Some(key) = &cfg.api_key {
            builder = builder.api_key(key.as_str());
        }
        let client = builder.build().map_err(|error| LlmError::BadRequest(error.to_string()))?;
        Ok(Self { client, timeout: cfg.timeout, max_stream_chars: MAX_STREAM_CHARS })
    }

    fn error(&self, error: impl Into<Error>) -> LlmError {
        let error = error.into();
        // The guard's resolver refused the host; that is not a network fault.
        if let Some(blocked) = error.downcast_ref::<LlmError>() {
            return blocked.clone();
        }
        let variant: Variant = match &error {
            Error::Api(e) => by_status(e.kind(), e.is_server_error(), e.is_client_error()),
            Error::Event(e) => by_status(e.kind(), e.is_server_error(), e.is_client_error()),
            Error::Timeout(_) | Error::Connection(_) => LlmError::Unavailable,
            Error::Request(RequestError::MissingCredentials { .. }) => {
                return LlmError::Auth("no API key is configured".to_owned());
            }
            Error::Request(_) | Error::Config(_) => LlmError::BadRequest,
            _ => LlmError::InvalidResponse,
        };
        variant(error_text(&error.to_string(), self.client.api_key()))
    }
}

#[async_trait]
impl Provider for Anthropic {
    async fn chat(&self, model: &str, req: &ChatRequest) -> Result<ChatResponse, LlmError> {
        let user = MessageParam::user(req.user.as_str());
        let mut params = MessageCreateParams::new(model, [user], i64::from(req.max_tokens));
        if !req.system.is_empty() {
            params = params.system(req.system.as_str());
        }
        if takes_adaptive_thinking(model) {
            let thinking = ThinkingConfigAdaptive::new().display(ThinkingDisplayMode::Summarized);
            params = params.thinking(thinking);
            if let Some(level) = effort_level(req.effort) {
                params = params.output_config(OutputConfig::new().effort(level));
            }
        }
        // No server-side `fallbacks`: a silent model switch would falsify who wrote each sentence.
        let too_much = || LlmError::InvalidResponse("The provider sent more data than a reply can hold.".into());
        let reply = async {
            let stream = self.client.messages().create_stream(params).accumulate();
            let mut stream = stream.await.map_err(|error| self.error(error))?;
            let mut size = Length(0);
            while let Some(event) = stream.try_next().await.map_err(|error| self.error(error))? {
                let _ = write!(size, "{event:?}");
                if size.0 > self.max_stream_chars {
                    return Err(too_much());
                }
            }
            stream.final_message().await.map_err(|error| self.error(error))
        };
        to_response(&in_time(self.timeout * WHOLE_REPLY_FACTOR, reply).await?)
    }

    async fn list_models(&self) -> Result<Vec<String>, LlmError> {
        let listing = async {
            let params = ModelListParams::new().limit(1000);
            let mut models = self.client.models().list(params).auto_pager();
            let mut ids = Vec::new();
            while let Some(model) = models.try_next().await.map_err(|e| self.error(e))? {
                ids.push(model.id);
                if ids.len() == MAX_LISTED_MODELS {
                    break;
                }
            }
            Ok(ids)
        };
        in_time(self.timeout, listing).await
    }
}

async fn in_time<T>(limit: Duration, work: impl Future<Output = Result<T, LlmError>>) -> Result<T, LlmError> {
    let late = |_| LlmError::Unavailable("The provider did not finish its reply in time.".into());
    tokio::time::timeout(limit, work).await.map_err(late)?
}

type Variant = fn(String) -> LlmError;

/// The error for an HTTP status, or for an error that arrived inside a successful response.
fn by_status(kind: ApiErrorKind, is_server: bool, is_client: bool) -> Variant {
    match kind {
        ApiErrorKind::Authentication | ApiErrorKind::PermissionDenied => LlmError::Auth,
        ApiErrorKind::RateLimit => LlmError::RateLimited,
        ApiErrorKind::RequestTimeout => LlmError::Unavailable,
        _ if is_server => LlmError::Unavailable,
        _ if is_client => LlmError::BadRequest,
        _ => LlmError::InvalidResponse,
    }
}

/// Whether a model takes `thinking: {type: "adaptive"}` and `output_config.effort`, which is
/// Claude 4.6 and later. An id that cannot be read counts as current.
fn takes_adaptive_thinking(model: &str) -> bool {
    let Some((_, name)) = model.split_once("claude-") else {
        return true;
    };
    let mut parts = name.split('-');
    let family = parts.next().unwrap_or_default();
    if family.starts_with(|first: char| first.is_ascii_digit()) {
        return false; // the first generations: claude-3-5-sonnet-…, claude-2.1
    }
    // One or two digits are part of the version; a longer number is a snapshot date.
    let mut version = parts.map_while(|part| part.parse::<u32>().ok().filter(|_| part.len() <= 2));
    match version.next() {
        Some(major) => (major, version.next().unwrap_or(0)) >= (4, 6),
        None => true,
    }
}

fn effort_level(effort: Effort) -> Option<EffortLevel> {
    match effort {
        Effort::Default => None,
        Effort::Low => Some(EffortLevel::Low),
        Effort::Medium => Some(EffortLevel::Medium),
        Effort::High => Some(EffortLevel::High),
        Effort::Max => Some(EffortLevel::Max),
    }
}

fn to_response(message: &Message) -> Result<ChatResponse, LlmError> {
    if message.stop_reason == Some(StopReason::Refusal) {
        return Err(LlmError::Refused(refusal_reason(message.stop_details.as_ref())));
    }
    let text = message.text();
    // Running out of context window cuts the reply short just as the token limit does.
    let truncated = matches!(message.stop_reason, Some(StopReason::MaxTokens | StopReason::ModelContextWindowExceeded));
    if text.trim().is_empty() && !truncated {
        return Err(LlmError::InvalidResponse("the reply has no text".to_owned()));
    }
    let thinking: Vec<&str> = message
        .content
        .iter()
        .filter_map(|block| match block {
            ContentBlock::Thinking(block) => Some(block.thinking.trim()),
            _ => None,
        })
        .filter(|summary| !summary.is_empty())
        .collect();
    let usage = &message.usage;
    let cached = usage.cache_creation_input_tokens.unwrap_or(0) + usage.cache_read_input_tokens.unwrap_or(0);
    Ok(ChatResponse {
        text,
        thinking: (!thinking.is_empty()).then(|| thinking.join("\n\n")),
        usage: Usage {
            input_tokens: u64::try_from(usage.input_tokens + cached).unwrap_or(0),
            output_tokens: u64::try_from(usage.output_tokens).unwrap_or(0),
        },
        truncated,
    })
}

fn refusal_reason(details: Option<&StopDetails>) -> String {
    let Some(StopDetails::Refusal(details)) = details else {
        return "no reason given".to_owned();
    };
    let category = details.category.as_ref().map(|category| category.as_str());
    let parts: Vec<&str> = [category, details.explanation.as_deref()].into_iter().flatten().collect();
    if parts.is_empty() { "no reason given".to_owned() } else { error_text(&parts.join(": "), None) }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use serde_json::{Value, json};
    use wiremock::matchers::{header, method, path};
    use wiremock::{Mock, MockServer, ResponseTemplate};

    use super::*;
    use crate::Kind;

    const KEY: &str = "sk-ant-test-0123456789";

    #[test]
    fn adaptive_thinking_by_model_id() {
        let adaptive = [
            "claude-opus-5-6",
            "claude-sonnet-5-6",
            "claude-haiku-5-5",
            "claude-opus-5-5",
            "claude-sonnet-5-5",
            "claude-opus-5",
            "claude-sonnet-5",
            "claude-opus-4-8",
            "claude-opus-4-7",
            "claude-opus-4-6",
            "claude-sonnet-4-6",
            "claude-fable-5",
            "claude-fable-5-1",
            "claude-fable-5-2",
            "claude-mythos-5",
            "claude-mythos-5-2",
            "claude-mythos-preview",
            "claude-opus-6",
            "claude-opus-10-1",
            "claude-somethingnew-7-1",
            "claude-opus-5-6-20270101",
            "anthropic.claude-opus-5-5",
            "claude-",
            "my-gateway-alias",
            "",
        ];
        for model in adaptive {
            assert!(takes_adaptive_thinking(model), "{model:?}");
        }
        let older = [
            "claude-haiku-4-5",
            "claude-haiku-4-5-20251001",
            "claude-opus-4-5",
            "claude-opus-4-5-20251101",
            "claude-sonnet-4-5",
            "claude-sonnet-4-5-20250929",
            "claude-opus-4-1",
            "claude-opus-4-1-20250805",
            "claude-opus-4-0",
            "claude-sonnet-4-0",
            "claude-opus-4-20250514",
            "claude-sonnet-4-20250514",
            "claude-3-7-sonnet-20250219",
            "claude-3-7-sonnet-latest",
            "claude-3-5-sonnet-20241022",
            "claude-3-5-haiku-20241022",
            "claude-3-opus-20240229",
            "claude-3-haiku-20240307",
            "claude-2.1",
            "us.anthropic.claude-haiku-4-5-20251001-v1:0",
        ];
        for model in older {
            assert!(!takes_adaptive_thinking(model), "{model:?}");
        }
    }

    fn provider(server: &MockServer) -> Anthropic {
        Anthropic::new(&ProviderConfig {
            kind: Kind::Anthropic,
            base_url: server.uri(),
            api_key: Some(KEY.to_owned()),
            allow_private_hosts: true,
            timeout: Duration::from_secs(5),
        })
        .unwrap()
    }

    fn request(effort: Effort) -> ChatRequest {
        ChatRequest {
            system: "You write LaTeX.".to_owned(),
            user: "Draft the abstract.".to_owned(),
            max_tokens: 2048,
            effort,
        }
    }

    /// A Messages stream in the shape the API sends: the blocks, then the `message_delta` fields.
    fn stream(blocks: &[Value], end: Value) -> ResponseTemplate {
        let mut events = vec![json!({
            "type": "message_start",
            "message": {
                "id": "msg_test", "type": "message", "role": "assistant",
                "model": "claude-opus-5-6", "content": [],
                "stop_reason": null, "stop_sequence": null,
                "usage": { "input_tokens": 25, "output_tokens": 1 },
            },
        })];
        for (index, block) in blocks.iter().enumerate() {
            let (start, deltas) = match block["type"].as_str().unwrap() {
                "thinking" => (
                    json!({ "type": "thinking", "thinking": "", "signature": "" }),
                    vec![
                        json!({ "type": "thinking_delta", "thinking": block["thinking"] }),
                        json!({ "type": "signature_delta", "signature": "sig" }),
                    ],
                ),
                "text" => (
                    json!({ "type": "text", "text": "" }),
                    block["text"]
                        .as_str()
                        .unwrap()
                        .split_inclusive(' ')
                        .map(|word| json!({ "type": "text_delta", "text": word }))
                        .collect(),
                ),
                other => panic!("no stream shape for a {other} block"),
            };
            events.push(json!({ "type": "content_block_start", "index": index, "content_block": start }));
            events.extend(
                deltas
                    .into_iter()
                    .map(|delta| json!({ "type": "content_block_delta", "index": index, "delta": delta })),
            );
            events.push(json!({ "type": "content_block_stop", "index": index }));
        }
        events.push(end);
        events.push(json!({ "type": "message_stop" }));
        sse(&events)
    }

    fn sse(events: &[Value]) -> ResponseTemplate {
        let body: String = events
            .iter()
            .map(|event| format!("event: {}\ndata: {event}\n\n", event["type"].as_str().unwrap()))
            .collect();
        ResponseTemplate::new(200).set_body_raw(body, "text/event-stream")
    }

    fn end(stop_reason: &str, output_tokens: u64) -> Value {
        json!({
            "type": "message_delta",
            "delta": { "stop_reason": stop_reason, "stop_sequence": null },
            "usage": { "output_tokens": output_tokens },
        })
    }

    fn text(text: &str) -> Value {
        json!({ "type": "text", "text": text })
    }

    fn api_error(status: u16, kind: &str, message: &str) -> ResponseTemplate {
        ResponseTemplate::new(status).set_body_json(json!({
            "type": "error",
            "error": { "type": kind, "message": message },
            "request_id": "req_test",
        }))
    }

    async fn serve(server: &MockServer, response: ResponseTemplate) {
        Mock::given(method("POST")).and(path("/v1/messages")).respond_with(response).mount(server).await;
    }

    async fn chat_with(response: ResponseTemplate) -> Result<ChatResponse, LlmError> {
        let server = MockServer::start().await;
        serve(&server, response).await;
        provider(&server).chat("claude-opus-5-6", &request(Effort::Default)).await
    }

    async fn sent_body(server: &MockServer) -> Value {
        let requests = server.received_requests().await.unwrap();
        assert_eq!(requests.len(), 1);
        requests[0].body_json().unwrap()
    }

    #[tokio::test]
    async fn text_and_usage() {
        let server = MockServer::start().await;
        Mock::given(method("POST"))
            .and(path("/v1/messages"))
            .and(header("authorization", format!("Bearer {KEY}").as_str()))
            .respond_with(stream(&[text("\\section{Introduction} We study "), text("graphs.")], end("end_turn", 12)))
            .expect(1)
            .mount(&server)
            .await;

        let response = provider(&server).chat("claude-opus-5-6", &request(Effort::High)).await.unwrap();

        assert_eq!(response.text, "\\section{Introduction} We study graphs.");
        assert_eq!(response.thinking, None);
        assert!(!response.truncated);
        assert_eq!(response.usage, Usage { input_tokens: 25, output_tokens: 12 });
        assert_eq!(
            sent_body(&server).await,
            json!({
                "model": "claude-opus-5-6",
                "max_tokens": 2048,
                "system": "You write LaTeX.",
                "messages": [{ "role": "user", "content": "Draft the abstract." }],
                "thinking": { "type": "adaptive", "display": "summarized" },
                "output_config": { "effort": "high" },
                "stream": true,
            })
        );
    }

    #[tokio::test]
    async fn effort_and_thinking_follow_the_model() {
        let cases = [
            ("claude-sonnet-5-6", Effort::Default, true, None),
            ("claude-sonnet-5-6", Effort::Low, true, Some("low")),
            ("claude-opus-4-6", Effort::Medium, true, Some("medium")),
            ("claude-fable-5-2", Effort::Max, true, Some("max")),
            ("claude-haiku-4-5", Effort::High, false, None),
        ];
        for (model, effort, thinks, level) in cases {
            let server = MockServer::start().await;
            serve(&server, stream(&[text("ok")], end("end_turn", 1))).await;
            provider(&server).chat(model, &request(effort)).await.unwrap();
            let body = sent_body(&server).await;
            assert_eq!(body["model"], model);
            assert_eq!(body.get("thinking").is_some(), thinks, "{model}");
            let sent = body.pointer("/output_config/effort").and_then(Value::as_str);
            assert_eq!(sent, level, "{model}");
            for absent in ["temperature", "top_p", "top_k", "fallbacks"] {
                assert!(body.get(absent).is_none(), "{model} sent {absent}");
            }
        }
    }

    #[tokio::test]
    async fn empty_system_prompt_is_left_out() {
        let server = MockServer::start().await;
        serve(&server, stream(&[text("ok")], end("end_turn", 1))).await;
        let request = ChatRequest { system: String::new(), ..request(Effort::Default) };
        provider(&server).chat("claude-opus-5-6", &request).await.unwrap();
        assert!(sent_body(&server).await.get("system").is_none());
    }

    #[tokio::test]
    async fn thinking_summaries() {
        let blocks = [
            json!({ "type": "thinking", "thinking": "Outline the argument first." }),
            text("Part one. "),
            json!({ "type": "thinking", "thinking": "" }),
            json!({ "type": "thinking", "thinking": "Then the proof." }),
            text("Part two."),
        ];
        let response = chat_with(stream(&blocks, end("end_turn", 30))).await.unwrap();
        assert_eq!(response.text, "Part one. Part two.");
        assert_eq!(response.thinking.as_deref(), Some("Outline the argument first.\n\nThen the proof."));
    }

    #[tokio::test]
    async fn max_tokens_means_truncated() {
        let response = chat_with(stream(&[text("Half a sen")], end("max_tokens", 2048))).await.unwrap();
        assert!(response.truncated);
        assert_eq!(response.text, "Half a sen");
        assert_eq!(response.usage.output_tokens, 2048);

        let thinking_only = [json!({ "type": "thinking", "thinking": "Still planning." })];
        let response = chat_with(stream(&thinking_only, end("max_tokens", 2048))).await.unwrap();
        assert!(response.truncated);
        assert_eq!(response.text, "");
    }

    #[tokio::test]
    async fn refusal_stop_is_an_error() {
        let detailed = json!({
            "type": "message_delta",
            "delta": {
                "stop_reason": "refusal",
                "stop_sequence": null,
                "stop_details": {
                    "type": "refusal",
                    "category": "cyber",
                    "explanation": "The request asks for exploit code.",
                },
            },
            "usage": { "output_tokens": 3 },
        });
        let refused = chat_with(stream(&[text("I can't")], detailed)).await;
        assert_eq!(refused.unwrap_err(), LlmError::Refused("cyber: The request asks for exploit code.".to_owned()));
        let unexplained = chat_with(stream(&[], end("refusal", 0))).await;
        assert_eq!(unexplained.unwrap_err(), LlmError::Refused("no reason given".to_owned()));
    }

    #[tokio::test]
    async fn empty_reply_is_invalid() {
        let result = chat_with(stream(&[], end("end_turn", 0))).await;
        assert!(matches!(result, Err(LlmError::InvalidResponse(_))), "{result:?}");
    }

    #[tokio::test]
    async fn api_errors_map_by_kind() {
        type Check = fn(&LlmError) -> bool;
        let cases: [(u16, &str, Check); 6] = [
            (401, "authentication_error", |e| matches!(e, LlmError::Auth(_))),
            (403, "permission_error", |e| matches!(e, LlmError::Auth(_))),
            (400, "invalid_request_error", |e| matches!(e, LlmError::BadRequest(_))),
            (404, "not_found_error", |e| matches!(e, LlmError::BadRequest(_))),
            (402, "billing_error", |e| matches!(e, LlmError::BadRequest(_))),
            (413, "request_too_large", |e| matches!(e, LlmError::BadRequest(_))),
        ];
        for (status, kind, is_expected) in cases {
            let server = MockServer::start().await;
            Mock::given(method("POST"))
                .respond_with(api_error(status, kind, &format!("no: {KEY}")))
                .expect(1)
                .mount(&server)
                .await;
            let error = provider(&server).chat("claude-opus-5-6", &request(Effort::Default)).await.unwrap_err();
            assert!(is_expected(&error), "{status}: {error:?}");
            let shown = error.to_string();
            assert!(shown.contains("no: [redacted]"), "{shown}");
            assert!(!shown.contains(KEY), "{shown}");
        }
    }

    /// The error after the SDK's own retries, of which there must have been two.
    async fn after_retries(status: u16, kind: &str) -> LlmError {
        let server = MockServer::start().await;
        Mock::given(method("POST")).respond_with(api_error(status, kind, "later")).expect(3).mount(&server).await;
        provider(&server).chat("claude-opus-5-6", &request(Effort::Default)).await.unwrap_err()
    }

    #[tokio::test]
    async fn retried_failures_map_by_kind() {
        let (limited, failed, overloaded) = tokio::join!(
            after_retries(429, "rate_limit_error"),
            after_retries(500, "api_error"),
            after_retries(529, "overloaded_error"),
        );
        assert!(matches!(limited, LlmError::RateLimited(_)), "{limited:?}");
        assert!(matches!(failed, LlmError::Unavailable(_)), "{failed:?}");
        assert!(matches!(overloaded, LlmError::Unavailable(_)), "{overloaded:?}");
    }

    #[tokio::test]
    async fn error_event_in_the_stream() {
        let events = [
            json!({
                "type": "message_start",
                "message": {
                    "id": "msg_test", "type": "message", "role": "assistant",
                    "model": "claude-opus-5-6", "content": [],
                    "stop_reason": null, "stop_sequence": null,
                    "usage": { "input_tokens": 25, "output_tokens": 1 },
                },
            }),
            json!({
                "type": "error",
                "error": { "type": "overloaded_error", "message": "Overloaded" },
            }),
        ];
        let result = chat_with(sse(&events)).await;
        assert!(matches!(result, Err(LlmError::Unavailable(_))), "{result:?}");
    }

    #[tokio::test]
    async fn stream_cut_short_is_unavailable() {
        let events = [json!({
            "type": "message_start",
            "message": {
                "id": "msg_test", "type": "message", "role": "assistant",
                "model": "claude-opus-5-6", "content": [],
                "stop_reason": null, "stop_sequence": null,
                "usage": { "input_tokens": 25, "output_tokens": 1 },
            },
        })];
        let result = chat_with(sse(&events)).await;
        assert!(matches!(result, Err(LlmError::Unavailable(_))), "{result:?}");
    }

    #[tokio::test]
    async fn missing_key_fails_without_a_request() {
        let server = MockServer::start().await;
        serve(&server, stream(&[text("ok")], end("end_turn", 1))).await;
        let provider = Anthropic::new(&ProviderConfig {
            kind: Kind::Anthropic,
            base_url: server.uri(),
            api_key: None,
            allow_private_hosts: true,
            timeout: Duration::from_secs(5),
        })
        .unwrap();
        let error = provider.chat("claude-opus-5-6", &request(Effort::Default)).await.unwrap_err();
        assert_eq!(error, LlmError::Auth("no API key is configured".to_owned()));
        assert!(server.received_requests().await.unwrap().is_empty());
    }

    #[tokio::test]
    async fn a_reply_that_never_stops_is_cut_off() {
        let server = MockServer::start().await;
        serve(&server, stream(&[text(&"word ".repeat(4000))], end("end_turn", 4000))).await;
        let small = Anthropic { max_stream_chars: 100_000, ..provider(&server) };
        let outcome = small.chat("claude-opus-5-6", &request(Effort::Default)).await;
        assert!(matches!(&outcome, Err(LlmError::InvalidResponse(why)) if why.contains("more data")), "{outcome:?}");
        assert!(provider(&server).chat("claude-opus-5-6", &request(Effort::Default)).await.is_ok());

        let oversized = text(&"x".repeat(MAX_EVENT_BYTES));
        let outcome = chat_with(stream(&[oversized], end("end_turn", 1))).await;
        assert!(matches!(outcome, Err(LlmError::InvalidResponse(_))), "one event may not be this large: {outcome:?}");
    }

    #[tokio::test]
    async fn an_endless_model_list_is_cut_off() {
        let server = MockServer::start().await;
        let pages = std::sync::atomic::AtomicUsize::new(0);
        let next_page = move |_: &wiremock::Request| {
            let id = format!("m{}", pages.fetch_add(1, std::sync::atomic::Ordering::Relaxed));
            let model = json!({ "id": id, "type": "model", "display_name": id, "created_at": "2026-01-01T00:00:00Z" });
            let page = json!({ "data": [model], "has_more": true, "first_id": id, "last_id": id });
            ResponseTemplate::new(200).set_body_json(page).set_delay(Duration::from_millis(300))
        };
        Mock::given(method("GET")).and(path("/v1/models")).respond_with(next_page).mount(&server).await;
        let impatient = Anthropic { timeout: Duration::from_secs(1), ..provider(&server) };
        let outcome = impatient.list_models().await;
        assert!(matches!(outcome, Err(LlmError::Unavailable(_))), "{outcome:?}");
        assert!(server.received_requests().await.unwrap().len() <= 5);
    }

    #[tokio::test]
    async fn lists_models_across_pages() {
        let model = |id: &str| {
            json!({
                "id": id, "type": "model", "display_name": id,
                "created_at": "2026-01-01T00:00:00Z",
            })
        };
        let server = MockServer::start().await;
        Mock::given(method("GET"))
            .and(path("/v1/models"))
            .and(wiremock::matchers::query_param("after_id", "claude-sonnet-5-6"))
            .respond_with(ResponseTemplate::new(200).set_body_json(json!({
                "data": [model("claude-haiku-5-5")],
                "has_more": false,
                "first_id": "claude-haiku-5-5",
                "last_id": "claude-haiku-5-5",
            })))
            .expect(1)
            .mount(&server)
            .await;
        Mock::given(method("GET"))
            .and(path("/v1/models"))
            .respond_with(ResponseTemplate::new(200).set_body_json(json!({
                "data": [model("claude-opus-5-6"), model("claude-sonnet-5-6")],
                "has_more": true,
                "first_id": "claude-opus-5-6",
                "last_id": "claude-sonnet-5-6",
            })))
            .expect(1)
            .mount(&server)
            .await;
        assert_eq!(
            provider(&server).list_models().await,
            Ok(vec!["claude-opus-5-6".to_owned(), "claude-sonnet-5-6".to_owned(), "claude-haiku-5-5".to_owned()])
        );
    }

    #[tokio::test]
    async fn redirects_are_not_followed() {
        let target = MockServer::start().await;
        serve(&target, stream(&[text("from elsewhere")], end("end_turn", 1))).await;
        let server = MockServer::start().await;
        let location = format!("{}/v1/messages", target.uri());
        serve(&server, ResponseTemplate::new(307).insert_header("location", location.as_str())).await;
        let result = provider(&server).chat("claude-opus-5-6", &request(Effort::Default)).await;
        assert!(result.is_err(), "{result:?}");
        assert!(target.received_requests().await.unwrap().is_empty());
    }

    #[tokio::test]
    async fn a_name_that_resolves_to_a_private_address_is_blocked() {
        let server = MockServer::start().await;
        serve(&server, stream(&[text("unreachable")], end("end_turn", 1))).await;
        // `build` would refuse this name outright; going around it leaves the resolver to object.
        let guarded = Anthropic::new(&ProviderConfig {
            kind: Kind::Anthropic,
            base_url: format!("http://localhost:{}", server.address().port()),
            api_key: Some(KEY.to_owned()),
            allow_private_hosts: false,
            timeout: Duration::from_secs(5),
        })
        .unwrap();
        let error = guarded.chat("claude-opus-5-6", &request(Effort::Default)).await.unwrap_err();
        assert!(matches!(error, LlmError::Blocked(_)), "{error:?}");
        assert!(server.received_requests().await.unwrap().is_empty());
    }
}
