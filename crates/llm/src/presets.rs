//! Providers the app offers with their address filled in.

use serde::Serialize;

use crate::Kind;

#[derive(Debug, Clone, Serialize)]
pub struct Preset {
    pub id: &'static str,
    pub name: &'static str,
    pub kind: Kind,
    pub base_url: &'static str,
    pub local: bool,
    pub needs_key: bool,
    /// Left empty where ids change often; the live list comes from `Provider::list_models`.
    pub suggested_models: &'static [&'static str],
    pub note: &'static str,
}

const fn hosted(id: &'static str, name: &'static str, base_url: &'static str, note: &'static str) -> Preset {
    Preset { id, name, kind: Kind::OpenAi, base_url, local: false, needs_key: true, suggested_models: &[], note }
}

const fn local(id: &'static str, name: &'static str, base_url: &'static str, note: &'static str) -> Preset {
    Preset { local: true, needs_key: false, ..hosted(id, name, base_url, note) }
}

static PRESETS: [Preset; 14] = [
    Preset {
        kind: Kind::Anthropic,
        suggested_models: &["claude-opus-5-6", "claude-sonnet-5-6", "claude-haiku-5-5"],
        ..hosted(
            "anthropic",
            "Anthropic",
            "https://api.anthropic.com",
            "API keys are created in the Claude Console at platform.claude.com.",
        )
    },
    hosted("openai", "OpenAI", "https://api.openai.com/v1", "API keys are created at platform.openai.com."),
    hosted(
        "gemini",
        "Google Gemini",
        "https://generativelanguage.googleapis.com/v1beta/openai",
        "API keys are created in Google AI Studio at aistudio.google.com; this is Gemini's OpenAI-compatible endpoint.",
    ),
    hosted(
        "openrouter",
        "OpenRouter",
        "https://openrouter.ai/api/v1",
        "API keys are created at openrouter.ai; model ids include the vendor, as in vendor/model.",
    ),
    hosted("mistral", "Mistral", "https://api.mistral.ai/v1", "API keys are created at console.mistral.ai."),
    hosted("groq", "Groq", "https://api.groq.com/openai/v1", "API keys are created at console.groq.com."),
    hosted("deepseek", "DeepSeek", "https://api.deepseek.com/v1", "API keys are created at platform.deepseek.com."),
    hosted("xai", "xAI", "https://api.x.ai/v1", "API keys are created at console.x.ai."),
    hosted(
        "together",
        "Together AI",
        "https://api.together.xyz/v1",
        "API keys are created in your Together AI account settings.",
    ),
    local(
        "ollama",
        "Ollama",
        "http://localhost:11434/v1",
        "Runs on your own machine; Ollama listens on port 11434 by default.",
    ),
    local(
        "lmstudio",
        "LM Studio",
        "http://localhost:1234/v1",
        "Runs on your own machine; start the local server in LM Studio first.",
    ),
    local(
        "llamacpp",
        "llama.cpp server",
        "http://localhost:8080/v1",
        "Runs on your own machine as llama-server, which listens on port 8080 by default.",
    ),
    local(
        "vllm",
        "vLLM",
        "http://localhost:8000/v1",
        "Runs on your own hardware; vLLM serves on port 8000 by default.",
    ),
    Preset {
        needs_key: false,
        ..hosted(
            "custom",
            "Custom (OpenAI-compatible)",
            "",
            "Any server that implements the OpenAI Chat Completions API; enter its base URL including the version path, such as /v1.",
        )
    },
];

pub fn presets() -> &'static [Preset] {
    &PRESETS
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::guard::check_url;

    #[test]
    fn order_and_identity() {
        let ids: Vec<_> = presets().iter().map(|preset| preset.id).collect();
        assert_eq!(
            ids,
            [
                "anthropic",
                "openai",
                "gemini",
                "openrouter",
                "mistral",
                "groq",
                "deepseek",
                "xai",
                "together",
                "ollama",
                "lmstudio",
                "llamacpp",
                "vllm",
                "custom"
            ]
        );
    }

    #[test]
    fn only_anthropic_suggests_models() {
        for preset in presets() {
            if preset.kind == Kind::Anthropic {
                assert_eq!(preset.suggested_models, ["claude-opus-5-6", "claude-sonnet-5-6", "claude-haiku-5-5"]);
            } else {
                assert!(preset.suggested_models.is_empty(), "{}", preset.id);
            }
        }
        let anthropic: Vec<_> = presets().iter().filter(|preset| preset.kind == Kind::Anthropic).collect();
        assert_eq!(anthropic.len(), 1);
    }

    #[test]
    fn addresses_match_the_url_policy() {
        for preset in presets().iter().filter(|preset| !preset.base_url.is_empty()) {
            assert_eq!(check_url(preset.base_url, true), Ok(()), "{}", preset.id);
            assert_eq!(
                check_url(preset.base_url, false).is_err(),
                preset.local,
                "{}: only local presets need private hosts",
                preset.id
            );
            assert!(!preset.base_url.ends_with('/'), "{}", preset.id);
            assert_eq!(preset.needs_key, !preset.local, "{}", preset.id);
        }
    }

    #[test]
    fn serializes_for_the_api() {
        let json = serde_json::to_value(&presets()[0]).unwrap();
        assert_eq!(json["id"], "anthropic");
        assert_eq!(json["kind"], "anthropic");
        assert_eq!(json["suggested_models"][0], "claude-opus-5-6");
        assert_eq!(serde_json::to_value(&presets()[9]).unwrap()["local"], true);
    }
}
