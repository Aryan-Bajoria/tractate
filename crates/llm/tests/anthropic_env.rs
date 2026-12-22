//! The Anthropic client must take its address and key from `ProviderConfig` alone. This lives in
//! its own test binary because it changes the process environment.

use std::time::Duration;

use llm::{ChatRequest, Effort, Kind, ProviderConfig};
use serde_json::{Value, json};
use wiremock::matchers::{method, path};
use wiremock::{Mock, MockServer, ResponseTemplate};

fn stream(text: &str) -> ResponseTemplate {
    let events = [
        json!({
            "type": "message_start",
            "message": {
                "id": "msg_test", "type": "message", "role": "assistant",
                "model": "claude-opus-5-6", "content": [],
                "stop_reason": null, "stop_sequence": null,
                "usage": { "input_tokens": 9, "output_tokens": 1 },
            },
        }),
        json!({
            "type": "content_block_start", "index": 0,
            "content_block": { "type": "text", "text": "" },
        }),
        json!({
            "type": "content_block_delta", "index": 0,
            "delta": { "type": "text_delta", "text": text },
        }),
        json!({ "type": "content_block_stop", "index": 0 }),
        json!({
            "type": "message_delta",
            "delta": { "stop_reason": "end_turn", "stop_sequence": null },
            "usage": { "output_tokens": 4 },
        }),
        json!({ "type": "message_stop" }),
    ];
    let body: String = events
        .iter()
        .map(|event: &Value| format!("event: {}\ndata: {event}\n\n", event["type"].as_str().unwrap()))
        .collect();
    ResponseTemplate::new(200).set_body_raw(body, "text/event-stream")
}

#[test]
fn anthropic_client_ignores_the_environment() {
    let decoy = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let decoy_url = format!("http://{}", decoy.local_addr().unwrap());
    // SAFETY: this is the only test in the binary, and no other thread has been started yet.
    unsafe {
        std::env::set_var("ANTHROPIC_BASE_URL", &decoy_url);
        std::env::set_var("ANTHROPIC_API_KEY", "key-from-env");
        std::env::set_var("ANTHROPIC_AUTH_TOKEN", "token-from-env");
        std::env::set_var("ANTHROPIC_CUSTOM_HEADERS", "x-from-env: yes\nx-api-key: key-from-env");
    }
    decoy.set_nonblocking(true).unwrap();

    let runtime = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
    runtime.block_on(async {
        let server = MockServer::start().await;
        Mock::given(method("POST")).and(path("/v1/messages")).respond_with(stream("Configured.")).mount(&server).await;
        Mock::given(method("GET"))
            .and(path("/v1/models"))
            .respond_with(ResponseTemplate::new(200).set_body_json(json!({
                "data": [], "has_more": false, "first_id": null, "last_id": null,
            })))
            .mount(&server)
            .await;

        let provider = llm::build(&ProviderConfig {
            kind: Kind::Anthropic,
            base_url: server.uri(),
            api_key: Some("key-from-config".to_owned()),
            allow_private_hosts: true,
            timeout: Duration::from_secs(5),
        })
        .unwrap();
        let request =
            ChatRequest { system: String::new(), user: "Hello".to_owned(), max_tokens: 64, effort: Effort::Default };
        let response = provider.chat("claude-opus-5-6", &request).await.unwrap();
        assert_eq!(response.text, "Configured.");
        assert_eq!(provider.list_models().await, Ok(Vec::new()));

        let requests = server.received_requests().await.unwrap();
        assert_eq!(requests.len(), 2);
        for request in &requests {
            let header = |name: &str| request.headers.get(name).map(|value| value.to_str().unwrap());
            assert_eq!(header("authorization"), Some("Bearer key-from-config"));
            assert_eq!(header("x-api-key"), None);
            assert_eq!(header("x-from-env"), None);
        }
    });

    assert!(decoy.accept().is_err(), "a request went to the address in ANTHROPIC_BASE_URL");
}
