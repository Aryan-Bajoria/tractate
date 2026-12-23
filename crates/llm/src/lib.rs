//! Provider-neutral chat interface. One request in, one completed response out.

use std::sync::Arc;
use std::time::Duration;

use async_trait::async_trait;
use serde::{Deserialize, Serialize};

mod anthropic;
mod guard;
mod openai;
mod presets;

pub use presets::{Preset, presets};

/// The most a provider may send in answer to one request that is read whole: far more than a reply or a model
/// list holds, and little enough to parse without straining the server.
pub(crate) const MAX_REPLY_BYTES: usize = 8 << 20;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    Anthropic,
    #[default]
    OpenAi,
}

/// How hard the model should think. `Default` sends no reasoning parameter.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum Effort {
    #[default]
    Default,
    Low,
    Medium,
    High,
    Max,
}

#[derive(Debug, Clone)]
pub struct ChatRequest {
    pub system: String,
    pub user: String,
    pub max_tokens: u32,
    pub effort: Effort,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Usage {
    pub input_tokens: u64,
    pub output_tokens: u64,
}

#[derive(Debug, Clone, Default)]
pub struct ChatResponse {
    pub text: String,
    /// Reasoning the provider chose to expose (a summary or the raw trace), if any.
    pub thinking: Option<String>,
    pub usage: Usage,
    /// True when generation stopped at `max_tokens`.
    pub truncated: bool,
}

#[derive(Debug, Clone, thiserror::Error, PartialEq, Eq)]
pub enum LlmError {
    #[error("authentication failed: {0}")]
    Auth(String),
    #[error("rate limited: {0}")]
    RateLimited(String),
    #[error("the model declined the request: {0}")]
    Refused(String),
    #[error("invalid request: {0}")]
    BadRequest(String),
    #[error("provider unavailable: {0}")]
    Unavailable(String),
    #[error("unexpected provider response: {0}")]
    InvalidResponse(String),
    #[error("provider address not allowed: {0}")]
    Blocked(String),
}

impl LlmError {
    /// Whether the same request may succeed if sent again later.
    pub fn is_retryable(&self) -> bool {
        matches!(self, Self::RateLimited(_) | Self::Unavailable(_))
    }
}

#[derive(Debug, Clone)]
pub struct ProviderConfig {
    pub kind: Kind,
    pub base_url: String,
    pub api_key: Option<String>,
    /// When false, loopback, private and link-local addresses are refused.
    pub allow_private_hosts: bool,
    pub timeout: Duration,
}

#[async_trait]
pub trait Provider: Send + Sync {
    async fn chat(&self, model: &str, req: &ChatRequest) -> Result<ChatResponse, LlmError>;
    async fn list_models(&self) -> Result<Vec<String>, LlmError>;
}

pub fn build(cfg: &ProviderConfig) -> Result<Arc<dyn Provider>, LlmError> {
    guard::check_url(&cfg.base_url, cfg.allow_private_hosts)?;
    Ok(match cfg.kind {
        Kind::Anthropic => Arc::new(anthropic::Anthropic::new(cfg)?),
        Kind::OpenAi => Arc::new(openai::OpenAi::new(cfg)?),
    })
}

/// Provider-supplied text made fit for an error message: bounded in length, and with the API key
/// removed in case a server echoes it back.
fn error_text(text: &str, api_key: Option<&str>) -> String {
    const MAX_CHARS: usize = 500;
    let text = match api_key {
        Some(key) if !key.is_empty() => text.replace(key, "[redacted]"),
        _ => text.to_owned(),
    };
    match text.char_indices().nth(MAX_CHARS) {
        Some((end, _)) => format!("{}…", &text[..end]),
        None => text,
    }
}
