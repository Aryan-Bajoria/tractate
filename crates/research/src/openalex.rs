//! OpenAlex works search (`GET /works?search=`).

use std::collections::HashMap;

use reqwest::Client;
use serde::Deserialize;

use crate::http::{self, MAX_RESULTS};
use crate::text::{
    collapse_ws, doi_url, listed, normalize_doi, page_range, strip_abstract_heading, strip_markup, web_link,
};
use crate::{ResearchConfig, Source};

/// Root-level fields only: OpenAlex rejects dotted paths in `select`.
const SELECT: &str = "id,doi,display_name,publication_year,type,authorships,primary_location,\
    biblio,cited_by_count,is_retracted,is_paratext,abstract_inverted_index";

/// Front matter, notices and attachments rather than citable works.
const SKIPPED_TYPES: &str = "paratext erratum editorial retraction peer-review supplementary-materials";

#[derive(Deserialize)]
struct Work {
    id: Option<String>,
    doi: Option<String>,
    display_name: Option<String>,
    publication_year: Option<i32>,
    #[serde(rename = "type")]
    work_type: Option<String>,
    authorships: Option<Vec<Authorship>>,
    primary_location: Option<Location>,
    biblio: Option<Biblio>,
    cited_by_count: Option<u32>,
    is_retracted: Option<bool>,
    is_paratext: Option<bool>,
    abstract_inverted_index: Option<HashMap<String, Vec<usize>>>,
}

#[derive(Deserialize)]
struct Authorship {
    author: Option<Author>,
    raw_author_name: Option<String>,
}

#[derive(Deserialize)]
struct Author {
    display_name: Option<String>,
}

#[derive(Deserialize, Default)]
struct Location {
    landing_page_url: Option<String>,
    source: Option<Venue>,
}

#[derive(Deserialize)]
struct Venue {
    display_name: Option<String>,
    host_organization_name: Option<String>,
    #[serde(rename = "type")]
    source_type: Option<String>,
}

#[derive(Deserialize, Default)]
struct Biblio {
    volume: Option<String>,
    issue: Option<String>,
    first_page: Option<String>,
    last_page: Option<String>,
}

/// The polite pool is retired: `mailto` no longer raises any limit, and on a
/// keyless request it adds a second budget shared by every network sending
/// that address, so the contact address is not sent. A key travels as a
/// bearer token rather than `api_key=` to stay out of URLs and logs.
pub(crate) async fn search(
    http: &Client,
    cfg: &ResearchConfig,
    query: &str,
    limit: usize,
) -> Result<Vec<Source>, String> {
    let url = format!("{}/works", cfg.openalex_url.trim_end_matches('/'));
    let params =
        [("search", query.to_owned()), ("per-page", limit.min(MAX_RESULTS).to_string()), ("select", SELECT.to_owned())];
    let key = cfg.openalex_api_key.as_deref().map(str::trim).filter(|key| !key.is_empty());
    let page = http::get_json(http, &url, &params, key).await?;
    let works: Vec<Work> = http::records(page, "/results")?;
    Ok(works.into_iter().filter_map(Work::into_source).collect())
}

impl Work {
    fn into_source(self) -> Option<Source> {
        let work_type = self.work_type.as_deref().unwrap_or_default();
        let withdrawn = self.is_retracted == Some(true) || self.is_paratext == Some(true);
        if withdrawn || listed(SKIPPED_TYPES, work_type) {
            return None;
        }
        let title = present(strip_markup(self.display_name.as_deref()?))?;
        let location = self.primary_location.unwrap_or_default();
        let biblio = self.biblio.unwrap_or_default();
        let venue = location.source.as_ref();
        let kind = kind(work_type, venue.and_then(|v| v.source_type.as_deref()));
        let doi = self.doi.as_deref().and_then(normalize_doi);
        let first_page = clean(biblio.first_page.as_deref());
        Some(Source {
            key: String::new(),
            title,
            authors: self.authorships.into_iter().flatten().filter_map(Authorship::name).collect(),
            year: self.publication_year,
            venue: venue.and_then(|v| v.name(kind)),
            volume: clean(biblio.volume.as_deref()),
            issue: clean(biblio.issue.as_deref()),
            pages: first_page.map(|first| page_range(&first, biblio.last_page.as_deref())),
            url: doi
                .as_deref()
                .map(doi_url)
                .or_else(|| web_link(location.landing_page_url))
                .or_else(|| web_link(self.id)),
            doi,
            abstract_text: self.abstract_inverted_index.as_ref().and_then(abstract_text),
            kind: kind.to_owned(),
            origin: "openalex".to_owned(),
            cited_by: self.cited_by_count,
        })
    }
}

impl Authorship {
    /// The disambiguated profile name, else the name as printed on the work.
    fn name(self) -> Option<String> {
        let profile = self.author.and_then(|author| clean(author.display_name.as_deref()));
        profile.or_else(|| clean(self.raw_author_name.as_deref()))
    }
}

impl Venue {
    /// An ebook platform ("Springer eBooks") is where a book is hosted, not
    /// what it appeared in: a book takes the platform's publisher, a chapter
    /// gets no venue rather than a wrong book title.
    fn name(&self, kind: &str) -> Option<String> {
        match (self.source_type.as_deref(), kind) {
            (Some("ebook platform"), "book") => clean(self.host_organization_name.as_deref()),
            (Some("ebook platform"), _) => None,
            _ => clean(self.display_name.as_deref()),
        }
    }
}

fn kind(work_type: &str, source_type: Option<&str>) -> &'static str {
    match work_type {
        // Before `conference-paper` existed, a proceedings paper was an article at a conference.
        "article" if source_type == Some("conference") => "proceedings",
        "article" | "review" | "letter" | "book-review" | "data-paper" | "software-paper" => "article",
        "preprint" => "preprint",
        "book" => "book",
        "book-chapter" | "reference-entry" => "chapter",
        "conference-paper" | "conference-abstract" => "proceedings",
        _ => "other",
    }
}

/// Rebuilds the abstract from `word -> positions`.
fn abstract_text(index: &HashMap<String, Vec<usize>>) -> Option<String> {
    let mut words: Vec<(usize, &str)> =
        index.iter().flat_map(|(word, positions)| positions.iter().map(move |&at| (at, word.as_str()))).collect();
    words.sort_unstable();
    let text = words.iter().map(|&(_, word)| word).collect::<Vec<_>>().join(" ");
    present(strip_abstract_heading(&collapse_ws(&text)).to_owned())
}

fn clean(value: Option<&str>) -> Option<String> {
    present(collapse_ws(value?))
}

fn present(value: String) -> Option<String> {
    (!value.is_empty()).then_some(value)
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use wiremock::matchers::{header, method, path, query_param, query_param_is_missing};
    use wiremock::{Mock, MockServer, ResponseTemplate};

    use super::*;

    const WORKS: &str = include_str!("../tests/fixtures/openalex_works.json");
    const EDGE_CASES: &str = include_str!("../tests/fixtures/openalex_edge_cases.json");

    fn config(server: &MockServer) -> ResearchConfig {
        ResearchConfig { openalex_url: server.uri(), timeout: Duration::from_secs(5), ..ResearchConfig::default() }
    }

    async fn serve(status: u16, body: &str) -> MockServer {
        let server = MockServer::start().await;
        Mock::given(method("GET"))
            .and(path("/works"))
            .respond_with(ResponseTemplate::new(status).set_body_string(body))
            .mount(&server)
            .await;
        server
    }

    async fn run(server: &MockServer) -> Result<Vec<Source>, String> {
        search(&Client::new(), &config(server), "chemistry tools", 10).await
    }

    fn some(text: &str) -> Option<String> {
        Some(text.to_owned())
    }

    #[tokio::test]
    async fn sends_documented_parameters_and_bearer_key_but_no_contact_address() {
        let query = "large language models: chemistry & tools";
        let server = MockServer::start().await;
        Mock::given(method("GET"))
            .and(path("/works"))
            .and(query_param("search", query))
            .and(query_param("per-page", "50"))
            .and(query_param("select", SELECT))
            .and(query_param_is_missing("mailto"))
            .and(query_param_is_missing("api_key"))
            .and(header("authorization", "Bearer secret-key"))
            .respond_with(ResponseTemplate::new(200).set_body_string(WORKS))
            .expect(1)
            .mount(&server)
            .await;
        let cfg = ResearchConfig {
            mailto: some("someone@university.edu"),
            openalex_api_key: some(" secret-key "),
            ..config(&server)
        };
        assert_eq!(search(&Client::new(), &cfg, query, 500).await.unwrap().len(), 2);
    }

    #[tokio::test]
    async fn keyless_requests_carry_no_authorization() {
        let server = serve(200, WORKS).await;
        run(&server).await.unwrap();
        let request = &server.received_requests().await.unwrap()[0];
        assert!(!request.headers.contains_key("authorization"));
        assert!(request.url.query().unwrap().contains("per-page=10"));
    }

    #[tokio::test]
    async fn maps_a_journal_article_and_its_preprint() {
        let found = run(&serve(200, WORKS).await).await.unwrap();
        assert_eq!(found.len(), 2);

        let article = Source {
            key: String::new(),
            title: "Augmenting large language models with chemistry tools".into(),
            authors: [
                "Andres M. Bran",
                "Sam Cox",
                "Oliver Schilter",
                "Carlo Baldassari",
                "Andrew Dickson White",
                "Philippe Schwaller",
            ]
            .map(str::to_owned)
            .to_vec(),
            year: Some(2024),
            venue: some("Nature Machine Intelligence"),
            volume: some("6"),
            issue: some("5"),
            pages: some("525--535"),
            doi: some("10.1038/s42256-024-00832-8"),
            url: some("https://doi.org/10.1038/s42256-024-00832-8"),
            abstract_text: found[0].abstract_text.clone(),
            kind: "article".into(),
            origin: "openalex".into(),
            cited_by: Some(236),
        };
        assert_eq!(found[0], article);
        // Rebuilt from the inverted index, without the "Abstract" heading it starts with.
        let text = article.abstract_text.as_deref().unwrap();
        assert!(text.starts_with(
            "Large language models (LLMs) have shown strong performance in tasks across domains \
             but struggle with chemistry-related problems. These models also lack access to"
        ));
        assert!(text.ends_with("bridging the gap between experimental and computational chemistry."));
        assert_eq!(text.split(' ').count(), 141);

        let preprint = Source {
            key: String::new(),
            title: "ChemCrow: Augmenting large-language models with chemistry tools".into(),
            authors: ["Andres M Bran", "Sam Cox", "Andrew Dickson White", "Philippe Schwaller"]
                .map(str::to_owned)
                .to_vec(),
            year: Some(2023),
            venue: some("arXiv (Cornell University)"),
            volume: None,
            issue: None,
            pages: None,
            doi: some("10.48550/arxiv.2304.05376"),
            url: some("https://doi.org/10.48550/arxiv.2304.05376"),
            abstract_text: found[1].abstract_text.clone(),
            kind: "preprint".into(),
            origin: "openalex".into(),
            cited_by: Some(106),
        };
        assert_eq!(found[1], preprint);
        let text = preprint.abstract_text.as_deref().unwrap();
        assert!(text.starts_with("Over the last decades, excellent computational chemistry tools"));
        assert_eq!(text.split(' ').count(), 186);
    }

    #[tokio::test]
    async fn maps_sparse_records_and_skips_unusable_ones() {
        let found = run(&serve(200, EDGE_CASES).await).await.unwrap();

        // (doi, kind, venue, volume, issue, pages)
        let expected = [
            ("10.1063/1.4938384", "article", Some("Journal of Applied Physics"), Some("118"), Some("23"), None),
            (
                "10.1016/j.addr.2015.01.008",
                "article",
                Some("Advanced Drug Delivery Reviews"),
                Some("87"),
                None,
                Some("46--51"),
            ),
            ("10.1016/j.xgen.2025.100814", "article", Some("Cell Genomics"), None, None, Some("100814")),
            ("10.1007/s40278-023-41815-2", "article", Some("Reactions Weekly"), Some("1962"), Some("1"), Some("145")),
            // On an ebook platform: a chapter gets no venue, a book its publisher.
            ("10.1007/978-94-017-1406-8_2", "chapter", None, None, None, Some("7--48")),
            ("10.1215/9780822377009", "book", Some("Duke University Press"), None, None, None),
            ("10.18130/v3v002", "other", None, None, None, None),
            // No DOI; typed `article` at a conference source.
            ("", "proceedings", Some("Neural Information Processing Systems"), Some("31"), None, Some("5334--5344")),
        ];
        // The retracted, untitled, paratext and erratum copies of the PNAS record are dropped.
        assert_eq!(found.len(), expected.len());
        for (source, (doi, kind, venue, volume, issue, pages)) in found.iter().zip(expected) {
            assert_eq!(source.doi.as_deref().unwrap_or_default(), doi);
            assert_eq!(source.kind, kind, "{doi}");
            let details = [&source.venue, &source.volume, &source.issue, &source.pages];
            assert_eq!(details.map(|d| d.as_deref()), [venue, volume, issue, pages], "{doi}");
        }

        assert!(found[3].authors.is_empty());
        assert_eq!(found[2].abstract_text, None);
        assert_eq!(found[7].authors, ["Riccardo Volpi", "Hongseok Namkoong", "Ozan Şener"]);
        assert_eq!(
            found[7].url.as_deref(),
            Some(
                "https://papers.nips.cc/paper/7779-generalizing-to-unseen-domains-via-adversarial-data-augmentation.pdf"
            )
        );
    }

    #[test]
    fn work_types_map_to_kinds() {
        for (work_type, source_type, expected) in [
            ("article", Some("journal"), "article"),
            ("article", Some("conference"), "proceedings"),
            ("review", None, "article"),
            ("preprint", Some("repository"), "preprint"),
            ("book", Some("ebook platform"), "book"),
            ("book-chapter", Some("ebook platform"), "chapter"),
            ("conference-paper", None, "proceedings"),
            ("dissertation", None, "other"),
            ("dataset", None, "other"),
            ("", None, "other"),
        ] {
            assert_eq!(kind(work_type, source_type), expected, "{work_type}");
        }
    }

    #[test]
    fn abstract_positions_may_be_sparse_or_repeated() {
        let index = [("the", vec![0, 3]), ("cat", vec![1]), ("saw", vec![2]), ("dog", vec![40])];
        let index = index.map(|(word, positions)| (word.to_owned(), positions)).into();
        assert_eq!(abstract_text(&index), some("the cat saw the dog"));
        assert_eq!(abstract_text(&HashMap::new()), None);
    }

    #[tokio::test]
    async fn server_errors_and_malformed_bodies_are_reported() {
        let page = "<html><body><h1>Internal  Server Error</h1></body></html>";
        let error = run(&serve(500, page).await).await.unwrap_err();
        assert_eq!(error, "HTTP 500 Internal Server Error: Internal Server Error");

        let budget = r#"{"error": "Rate limit exceeded", "message": "Insufficient budget.", "retryAfter": 3600}"#;
        let error = run(&serve(429, budget).await).await.unwrap_err();
        assert!(error.starts_with("HTTP 429 Too Many Requests: ") && error.contains("Insufficient budget."));

        for body in [
            r#"{"meta": {"#,
            "<html>maintenance</html>",
            r#"{"error": "nope"}"#,
            r#"{"results": [{"cited_by_count": "many"}]}"#,
        ] {
            assert!(run(&serve(200, body).await).await.is_err(), "{body}");
        }
    }

    #[tokio::test]
    async fn one_malformed_record_does_not_lose_the_page() {
        let mut page: serde_json::Value = serde_json::from_str(WORKS).unwrap();
        page["results"][0]["publication_year"] = "next year".into();
        let found = run(&serve(200, &page.to_string()).await).await.unwrap();
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].doi, some("10.48550/arxiv.2304.05376"));
    }

    #[tokio::test]
    async fn a_rejected_select_is_retried_without_it() {
        let server = MockServer::start().await;
        Mock::given(method("GET"))
            .and(query_param_is_missing("select"))
            .respond_with(ResponseTemplate::new(200).set_body_string(WORKS))
            .expect(1)
            .mount(&server)
            .await;
        Mock::given(method("GET"))
            .and(query_param("select", SELECT))
            .respond_with(ResponseTemplate::new(400).set_body_string(r#"{"error": "bad select"}"#))
            .expect(1)
            .mount(&server)
            .await;
        assert_eq!(run(&server).await.unwrap().len(), 2);
    }

    #[tokio::test]
    async fn an_unreachable_server_is_an_error_without_the_url() {
        let cfg = ResearchConfig { openalex_url: "http://127.0.0.1:9".into(), ..ResearchConfig::default() };
        let error = search(&Client::new(), &cfg, "private question", 5).await.unwrap_err();
        assert!(!error.contains("127.0.0.1") && !error.contains("private"), "{error}");
    }
}
