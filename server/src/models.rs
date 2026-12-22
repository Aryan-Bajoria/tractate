//! Wire types. Mirrors `web/src/lib/types.ts`; keep both in step.

use serde::{Deserialize, Serialize};
use serde_json::Value;
use sqlx::FromRow;
use tex::blame::{Segment, Span};
use tex::compile::CompileError;

/// A closed set of strings, as stored in the database and sent over the wire.
macro_rules! text_enum {
    ($name:ident { $($variant:ident => $text:literal),+ $(,)? }) => {
        #[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
        pub enum $name { $(#[serde(rename = $text)] $variant),+ }

        impl $name {
            pub fn as_str(self) -> &'static str {
                match self { $(Self::$variant => $text),+ }
            }

            pub fn parse(text: &str) -> Option<Self> {
                match text { $($text => Some(Self::$variant),)+ _ => None }
            }
        }
    };
}

text_enum!(ProviderKind { Anthropic => "anthropic", OpenAi => "openai", Demo => "demo" });
text_enum!(Depth { Quick => "quick", Standard => "standard", Deep => "deep" });
text_enum!(Strategy { Edit => "edit", Critique => "critique", Debate => "debate" });
text_enum!(RunStatus {
    Queued => "queued", Running => "running", Succeeded => "succeeded", Failed => "failed", Cancelled => "cancelled",
});

#[derive(Debug, Clone, Serialize, FromRow)]
pub struct User {
    pub id: String,
    pub email: String,
    pub created_at: String,
    pub marketing_opt_in: bool,
}

/// What the signed-in person's browser is told about them.
#[derive(Debug, Serialize)]
pub struct Profile {
    #[serde(flatten)]
    pub user: User,
    /// Legal documents whose current version this person has not accepted yet.
    pub must_accept: Vec<&'static str>,
}

#[derive(Debug, Deserialize)]
pub struct RegisterRequest {
    pub email: String,
    pub password: String,
    #[serde(default)]
    pub accept_terms: bool,
    #[serde(default)]
    pub confirm_age: bool,
    #[serde(default)]
    pub marketing_opt_in: bool,
}

#[derive(Debug, Clone, Serialize, FromRow)]
pub struct ModelEntry {
    pub id: String,
    pub provider_id: String,
    pub model: String,
    pub label: String,
    pub effort: String,
    pub enabled: bool,
}

#[derive(Debug, Serialize)]
pub struct Provider {
    pub id: String,
    pub name: String,
    pub kind: String,
    pub base_url: String,
    pub has_key: bool,
    pub key_hint: Option<String>,
    pub max_concurrency: i64,
    pub models: Vec<ModelEntry>,
}

#[derive(Debug, Serialize)]
pub struct ProviderTest {
    pub ok: bool,
    pub models: Vec<String>,
    pub error: Option<String>,
}

#[derive(Debug, Clone, Serialize, FromRow)]
pub struct PaperSummary {
    pub id: String,
    pub title: String,
    pub thesis: String,
    pub status: String,
    pub created_at: String,
    pub updated_at: String,
    pub head_seq: i64,
    pub final_seq: Option<i64>,
}

#[derive(Debug, Clone, Serialize, FromRow)]
pub struct Author {
    pub idx: i64,
    pub kind: String,
    pub label: String,
    pub model: Option<String>,
}

#[derive(Debug, Clone, Serialize, FromRow)]
pub struct Version {
    pub seq: i64,
    pub author: i64,
    pub message: String,
    pub kind: String,
    pub run_id: Option<String>,
    pub created_at: String,
    pub words: i64,
    /// How many times a later save by the same person replaced this version's text.
    pub rev: i64,
}

#[derive(Debug, Clone, Serialize)]
pub struct VersionFull {
    #[serde(flatten)]
    pub version: Version,
    pub tex: String,
    pub bib: String,
    pub spans: Vec<Span>,
}

#[derive(Debug, Serialize)]
pub struct Section {
    pub slug: String,
    pub title: String,
    pub words: usize,
    pub line: usize,
}

impl Section {
    pub fn list(tex: &str) -> Vec<Self> {
        tex::doc::outline(tex)
            .into_iter()
            .map(|p| Self {
                words: tex::doc::word_count(&tex[p.body.clone()]),
                line: tex::doc::line_of(tex, p.start),
                slug: p.slug,
                title: p.title,
            })
            .collect()
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WriteConfig {
    pub models: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub lead: Option<String>,
    pub depth: Depth,
    pub target_words: u32,
    pub research: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct IterateConfig {
    pub target: String,
    pub instruction: String,
    pub strategy: Strategy,
    pub models: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub enum RunRequest {
    Write(WriteConfig),
    Iterate(IterateConfig),
}

impl RunRequest {
    pub fn kind(&self) -> &'static str {
        match self {
            Self::Write(_) => "write",
            Self::Iterate(_) => "iterate",
        }
    }

    pub fn models(&self) -> &[String] {
        match self {
            Self::Write(c) => &c.models,
            Self::Iterate(c) => &c.models,
        }
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct Run {
    pub id: String,
    pub paper_id: String,
    pub kind: String,
    pub status: String,
    pub phase: Option<String>,
    pub error: Option<String>,
    pub config: Value,
    pub usage: llm::Usage,
    pub created_at: String,
    pub started_at: Option<String>,
    pub finished_at: Option<String>,
}

#[derive(Debug, Serialize)]
pub struct PaperDetail {
    pub paper: PaperSummary,
    pub authors: Vec<Author>,
    pub head: VersionFull,
    pub sections: Vec<Section>,
    pub active_run: Option<Run>,
}

#[derive(Debug, Clone, Serialize)]
pub struct RunEvent {
    pub id: i64,
    pub run_id: String,
    pub ts: String,
    pub kind: String,
    pub author: Option<i64>,
    pub data: Value,
}

#[derive(Debug, Clone, Serialize, FromRow)]
pub struct Note {
    pub id: i64,
    pub run_id: String,
    pub kind: String,
    pub author: i64,
    pub section: Option<String>,
    pub content: String,
    pub created_at: String,
}

#[derive(Debug, Serialize)]
pub struct Source {
    pub key: String,
    pub title: String,
    pub authors: Vec<String>,
    pub year: Option<i32>,
    pub venue: Option<String>,
    pub doi: Option<String>,
    pub url: Option<String>,
    #[serde(rename = "abstract")]
    pub abstract_text: Option<String>,
    pub origin: String,
    pub cited: bool,
}

#[derive(Debug, Serialize)]
pub struct Diff {
    pub from: i64,
    pub to: i64,
    pub segments: Vec<Segment>,
}

#[derive(Debug, Serialize)]
pub struct CompileResult {
    pub ok: bool,
    pub seq: i64,
    pub errors: Vec<CompileError>,
    pub log: String,
    pub ms: u64,
}

#[derive(Debug, Deserialize)]
pub struct SaveVersionRequest {
    pub tex: String,
    pub bib: Option<String>,
    pub base_seq: i64,
    /// The `rev` of that version when it was loaded. Two windows saving over each other differ here.
    pub base_rev: Option<i64>,
    pub message: Option<String>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn run_requests_round_trip_in_the_wire_shape() {
        let write: RunRequest = serde_json::from_str(
            r#"{"kind":"write","models":["m1","m2"],"depth":"standard","target_words":3000,"research":true}"#,
        )
        .unwrap();
        assert_eq!((write.kind(), write.models().len()), ("write", 2));
        let json = serde_json::to_value(&write).unwrap();
        assert_eq!(json["kind"], "write");
        assert!(json.get("lead").is_none());

        let iterate: RunRequest = serde_json::from_str(
            r#"{"kind":"iterate","target":"methods","instruction":"Tighten","strategy":"debate","models":["m1"]}"#,
        )
        .unwrap();
        assert!(matches!(&iterate, RunRequest::Iterate(c) if c.strategy == Strategy::Debate));
        assert!(serde_json::from_str::<RunRequest>(r#"{"kind":"write","models":[],"depth":"epic"}"#).is_err());
    }

    #[test]
    fn text_enums_parse_what_they_print() {
        for kind in [ProviderKind::Anthropic, ProviderKind::OpenAi, ProviderKind::Demo] {
            assert_eq!(ProviderKind::parse(kind.as_str()), Some(kind));
        }
        assert_eq!(RunStatus::parse("done"), None);
        assert_eq!(serde_json::to_string(&Depth::Deep).unwrap(), r#""deep""#);
    }
}
