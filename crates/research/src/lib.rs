//! Scholarly literature search with real, verifiable metadata, and BibTeX output.

use std::time::Duration;

use serde::{Deserialize, Serialize};

mod arxiv;
mod bibtex;
mod crossref;
mod http;
mod merge;
mod openalex;
mod text;

pub use arxiv::set_arxiv_min_interval;
pub use bibtex::{assign_keys, to_bibtex};
pub use merge::dedupe;

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Source {
    /// BibTeX key; empty until `assign_keys` runs.
    pub key: String,
    pub title: String,
    /// "Given Family", in publication order.
    pub authors: Vec<String>,
    pub year: Option<i32>,
    pub venue: Option<String>,
    pub volume: Option<String>,
    pub issue: Option<String>,
    pub pages: Option<String>,
    /// Bare DOI, lowercase, without the https://doi.org/ prefix.
    pub doi: Option<String>,
    pub url: Option<String>,
    pub abstract_text: Option<String>,
    /// "article" | "preprint" | "book" | "chapter" | "proceedings" | "other"
    pub kind: String,
    /// Which index returned it: "openalex" | "crossref" | "arxiv".
    pub origin: String,
    pub cited_by: Option<u32>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Backend {
    OpenAlex,
    Crossref,
    Arxiv,
}

#[derive(Debug, Clone)]
pub struct ResearchConfig {
    pub backends: Vec<Backend>,
    /// Contact address sent to the indexes that ask for one.
    pub mailto: Option<String>,
    pub openalex_api_key: Option<String>,
    pub timeout: Duration,
    pub openalex_url: String,
    pub crossref_url: String,
    pub arxiv_url: String,
}

impl Default for ResearchConfig {
    fn default() -> Self {
        Self {
            backends: vec![Backend::OpenAlex, Backend::Crossref, Backend::Arxiv],
            mailto: None,
            openalex_api_key: None,
            timeout: Duration::from_secs(20),
            openalex_url: "https://api.openalex.org".into(),
            crossref_url: "https://api.crossref.org".into(),
            arxiv_url: "https://export.arxiv.org".into(),
        }
    }
}

#[derive(Debug, Default)]
pub struct SearchOutcome {
    /// Merged and de-duplicated, best matches first. Keys are not yet assigned.
    pub sources: Vec<Source>,
    /// One human-readable line per backend that failed.
    pub errors: Vec<String>,
}

pub struct Researcher {
    cfg: ResearchConfig,
    http: reqwest::Client,
}

impl Researcher {
    pub fn new(cfg: ResearchConfig) -> Self {
        let http = reqwest::Client::builder()
            .timeout(cfg.timeout)
            .user_agent(concat!("research/", env!("CARGO_PKG_VERSION")))
            .build()
            .expect("http client");
        Self { cfg, http }
    }

    /// Queries every configured backend concurrently. A failing backend is
    /// reported in `errors`; the others still contribute.
    pub async fn search(&self, query: &str, limit: usize) -> SearchOutcome {
        // An empty search would have the indexes return their whole catalogue as "matches".
        if query.trim().is_empty() || limit == 0 {
            return SearchOutcome::default();
        }
        let calls = self.cfg.backends.iter().map(|b| async move {
            let found = match b {
                Backend::OpenAlex => openalex::search(&self.http, &self.cfg, query, limit).await,
                Backend::Crossref => crossref::search(&self.http, &self.cfg, query, limit).await,
                Backend::Arxiv => arxiv::search(&self.http, &self.cfg, query, limit).await,
            };
            (*b, found)
        });
        let mut out = SearchOutcome::default();
        for (backend, found) in futures::future::join_all(calls).await {
            match found {
                Ok(sources) => out.sources.extend(sources),
                Err(e) => out.errors.push(format!("{backend:?}: {e}")),
            }
        }
        out.sources = dedupe(out.sources);
        out
    }
}
