//! Crossref works search (`GET /works?query.bibliographic=`).

use reqwest::Client;
use serde::Deserialize;

use crate::http::{self, MAX_RESULTS};
use crate::text::{collapse_ws, doi_url, listed, normalize_doi, page_range, strip_abstract_heading, strip_markup};
use crate::{ResearchConfig, Source};

const SELECT: &str = "DOI,title,author,issued,published-print,published-online,container-title,\
    volume,issue,page,article-number,type,abstract,is-referenced-by-count,update-to,updated-by";

/// Containers, attachments and non-works rather than citable works.
const SKIPPED_TYPES: &str = "component peer-review journal-issue journal-volume journal \
    book-series book-set proceedings-series report-series grant";

/// Editorial updates that take a work, or mark a notice about one, out of the record.
const PULLED: &str = "retraction withdrawal removal";

#[derive(Deserialize)]
#[serde(rename_all = "kebab-case")]
struct Item {
    #[serde(rename = "DOI")]
    doi: Option<String>,
    title: Option<Vec<String>>,
    author: Option<Vec<Author>>,
    issued: Option<Date>,
    published_print: Option<Date>,
    published_online: Option<Date>,
    container_title: Option<Vec<String>>,
    volume: Option<String>,
    issue: Option<String>,
    page: Option<String>,
    article_number: Option<String>,
    #[serde(rename = "type")]
    work_type: Option<String>,
    #[serde(rename = "abstract")]
    abstract_xml: Option<String>,
    is_referenced_by_count: Option<u32>,
    update_to: Option<Vec<Update>>,
    updated_by: Option<Vec<Update>>,
}

#[derive(Deserialize)]
struct Author {
    given: Option<String>,
    family: Option<String>,
    /// Set instead of given/family for an organisation.
    name: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "kebab-case")]
struct Date {
    /// `[[year, month, day]]` with trailing parts optional; `[[null]]` when unknown.
    date_parts: Vec<Vec<Option<i32>>>,
}

#[derive(Deserialize)]
struct Update {
    #[serde(rename = "type")]
    update_type: Option<String>,
}

pub(crate) async fn search(
    http: &Client,
    cfg: &ResearchConfig,
    query: &str,
    limit: usize,
) -> Result<Vec<Source>, String> {
    let url = format!("{}/works", cfg.crossref_url.trim_end_matches('/'));
    let mut params = vec![
        ("query.bibliographic", query.to_owned()),
        ("rows", limit.min(MAX_RESULTS).to_string()),
        ("select", SELECT.to_owned()),
    ];
    // Crossref routes requests that name a contact to its "polite" pool.
    if let Some(mailto) = clean(cfg.mailto.as_deref()) {
        params.push(("mailto", mailto));
    }
    let page = http::get_json(http, &url, &params, None).await?;
    let items: Vec<Item> = http::records(page, "/message/items")?;
    Ok(items.into_iter().filter_map(Item::into_source).collect())
}

impl Item {
    fn into_source(self) -> Option<Source> {
        let work_type = self.work_type.as_deref().unwrap_or_default();
        let mut updates = self.update_to.iter().chain(&self.updated_by).flatten();
        let pulled = updates.any(|update| update.update_type.as_deref().is_some_and(|t| listed(PULLED, t)));
        if pulled || listed(SKIPPED_TYPES, work_type) {
            return None;
        }
        let title = plain(&self.title).next()?;
        let authors: Vec<String> = self.author.into_iter().flatten().filter_map(Author::name).collect();
        if authors.is_empty() {
            return None;
        }
        let kind = kind(work_type);
        let mut containers = plain(&self.container_title);
        // A chapter lists its series before its book; an article's first title is its journal.
        let in_book = matches!(kind, "chapter" | "proceedings");
        let venue = if in_book { containers.last() } else { containers.next() };
        let dates = [&self.issued, &self.published_print, &self.published_online];
        let doi = self.doi.as_deref().and_then(normalize_doi);
        let page = clean(self.page.as_deref()).map(|page| pages(&page));
        Some(Source {
            key: String::new(),
            title,
            authors,
            year: dates.into_iter().flatten().find_map(Date::year),
            venue,
            volume: clean(self.volume.as_deref()),
            issue: clean(self.issue.as_deref()),
            pages: page.or_else(|| clean(self.article_number.as_deref())),
            url: doi.as_deref().map(doi_url),
            doi,
            abstract_text: self.abstract_xml.as_deref().and_then(plain_abstract),
            kind: kind.to_owned(),
            origin: "crossref".to_owned(),
            cited_by: self.is_referenced_by_count,
        })
    }
}

impl Author {
    fn name(self) -> Option<String> {
        let (given, family) = (self.given.unwrap_or_default(), self.family.unwrap_or_default());
        clean(Some(&format!("{given} {family}"))).or_else(|| clean(self.name.as_deref()))
    }
}

impl Date {
    fn year(&self) -> Option<i32> {
        self.date_parts.first()?.first().copied().flatten()
    }
}

fn kind(work_type: &str) -> &'static str {
    match work_type {
        "journal-article" => "article",
        "posted-content" => "preprint",
        "proceedings-article" => "proceedings",
        "book-chapter" | "book-section" | "book-part" | "reference-entry" => "chapter",
        "book" | "monograph" | "edited-book" | "reference-book" => "book",
        _ => "other",
    }
}

/// The non-empty entries of a title list, without their markup.
fn plain(titles: &Option<Vec<String>>) -> impl Iterator<Item = String> {
    let stripped = titles.iter().flatten().map(|title| strip_markup(title));
    stripped.filter(|title| !title.is_empty())
}

fn plain_abstract(xml: &str) -> Option<String> {
    clean(Some(strip_abstract_heading(&strip_markup(xml))))
}

/// `525-535` becomes `525--535`; anything that is not a simple range is kept.
fn pages(page: &str) -> String {
    let simple = |part: &str| !part.is_empty() && part.chars().all(char::is_alphanumeric);
    match page.replace(['–', '—'], "-").split_once('-') {
        Some((first, last)) if simple(first) && simple(last) => page_range(first, Some(last)),
        _ => page.to_owned(),
    }
}

fn clean(value: Option<&str>) -> Option<String> {
    Some(collapse_ws(value?)).filter(|v| !v.is_empty())
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use wiremock::matchers::{method, path, query_param, query_param_is_missing};
    use wiremock::{Mock, MockServer, ResponseTemplate};

    use super::*;

    const WORKS: &str = include_str!("../tests/fixtures/crossref_works.json");
    const QUERY: &str = "room at the bottom, feynman & co";

    fn config(server: &MockServer) -> ResearchConfig {
        ResearchConfig { crossref_url: server.uri(), timeout: Duration::from_secs(5), ..ResearchConfig::default() }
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
        search(&Client::new(), &config(server), QUERY, 20).await
    }

    fn some(text: &str) -> Option<String> {
        Some(text.to_owned())
    }

    #[tokio::test]
    async fn sends_documented_parameters() {
        let server = MockServer::start().await;
        Mock::given(method("GET"))
            .and(path("/works"))
            .and(query_param("query.bibliographic", QUERY))
            .and(query_param("rows", "50"))
            .and(query_param("select", SELECT))
            .and(query_param("mailto", "someone@university.edu"))
            .respond_with(ResponseTemplate::new(200).set_body_string(WORKS))
            .expect(1)
            .mount(&server)
            .await;
        let cfg = ResearchConfig { mailto: some(" someone@university.edu "), ..config(&server) };
        search(&Client::new(), &cfg, QUERY, 51).await.unwrap();
    }

    #[tokio::test]
    async fn no_contact_address_is_sent_unless_configured() {
        let server = MockServer::start().await;
        Mock::given(method("GET"))
            .and(query_param("rows", "7"))
            .and(query_param_is_missing("mailto"))
            .respond_with(ResponseTemplate::new(200).set_body_string(WORKS))
            .expect(2)
            .mount(&server)
            .await;
        for mailto in [None, some("  ")] {
            let cfg = ResearchConfig { mailto, ..config(&server) };
            search(&Client::new(), &cfg, QUERY, 7).await.unwrap();
        }
    }

    #[tokio::test]
    async fn maps_a_journal_article_and_a_preprint() {
        let found = run(&serve(200, WORKS).await).await.unwrap();

        let article = Source {
            key: String::new(),
            title: "Augmenting large language models with chemistry tools".into(),
            authors: [
                "Andres M. Bran",
                "Sam Cox",
                "Oliver Schilter",
                "Carlo Baldassari",
                "Andrew D. White",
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
            origin: "crossref".into(),
            cited_by: Some(232),
        };
        assert_eq!(found[0], article);
        // Deposited as JATS with an "Abstract" title.
        let text = article.abstract_text.as_deref().unwrap();
        assert!(text.starts_with("Large language models (LLMs) have shown strong performance in tasks"));
        assert!(text.ends_with("bridging the gap between experimental and computational chemistry."));
        assert!(!text.contains('<') && text.split(' ').count() == 141, "{text}");

        let preprint = Source {
            key: String::new(),
            title: "High-throughput screening of human genetic variants by pooled prime editing".into(),
            authors: [
                "Michael Herger",
                "Christina M. Kajba",
                "Megan Buckley",
                "Ana Cunha",
                "Molly Strom",
                "Gregory M. Findlay",
            ]
            .map(str::to_owned)
            .to_vec(),
            year: Some(2024),
            venue: None,
            volume: None,
            issue: None,
            pages: None,
            doi: some("10.1101/2024.04.01.587366"),
            url: some("https://doi.org/10.1101/2024.04.01.587366"),
            abstract_text: found[1].abstract_text.clone(),
            kind: "preprint".into(),
            origin: "crossref".into(),
            cited_by: Some(2),
        };
        assert_eq!(found[1], preprint);
        let text = preprint.abstract_text.as_deref().unwrap();
        assert!(text.starts_with("Understanding the effects of rare genetic variants remains"));
        assert!(text.ends_with("constraints of genome editing.") && !text.contains('<'), "{text}");
    }

    #[tokio::test]
    async fn the_abstract_agrees_with_openalex_for_the_same_doi() {
        let server = MockServer::start().await;
        let works = include_str!("../tests/fixtures/openalex_works.json");
        Mock::given(method("GET")).respond_with(ResponseTemplate::new(200).set_body_string(works)).mount(&server).await;
        let cfg = ResearchConfig { openalex_url: server.uri(), ..ResearchConfig::default() };
        let openalex = crate::openalex::search(&Client::new(), &cfg, "q", 5).await.unwrap();
        let crossref = run(&serve(200, WORKS).await).await.unwrap();
        assert_eq!(openalex[0].doi, crossref[0].doi);
        assert_eq!(openalex[0].abstract_text, crossref[0].abstract_text);
    }

    #[tokio::test]
    async fn maps_chapters_proceedings_and_irregular_records() {
        let found = run(&serve(200, WORKS).await).await.unwrap();

        // (doi, kind, year, venue, volume, issue, pages)
        let expected = [
            // Two container titles, series then book.
            (
                "10.1007/11551362_21",
                "chapter",
                Some(2005),
                "Research and Advanced Technology for Digital Libraries",
                None,
                None,
                Some("230--241"),
            ),
            // `issued` is `[[null]]`.
            (
                "10.1109/icdcsw.2003.1203662",
                "proceedings",
                None,
                "23rd International Conference on Distributed Computing Systems Workshops, 2003. Proceedings.",
                None,
                None,
                Some("877--882"),
            ),
            ("10.31168/2305-6754.2023.1.05", "article", Some(2023), "Slovene", Some("12"), Some("1"), Some("155--224")),
            // No `page`, only `article-number`.
            (
                "10.1002/fee.70021",
                "article",
                Some(2025),
                "Frontiers in Ecology and the Environment",
                Some("24"),
                Some("1"),
                Some("e70021"),
            ),
            ("10.1038/srep16696", "article", Some(2015), "Scientific Reports", Some("5"), Some("1"), Some("16696")),
            (
                "10.5902/1980509867978",
                "article",
                Some(2022),
                "Ciência Florestal",
                Some("32"),
                Some("4"),
                Some("2263--2287"),
            ),
            ("10.3892/ijo_00000353", "article", Some(2009), "International Journal of Oncology", None, None, None),
            // Carries a correction, which unlike a retraction does not remove it.
            ("10.1371/journal.pone.0033693", "article", Some(2012), "PLoS ONE", Some("7"), Some("3"), Some("e33693")),
        ];
        let rest = &found[2..];
        assert_eq!(rest.len(), expected.len());
        for (source, (doi, kind, year, venue, volume, issue, pages)) in rest.iter().zip(expected) {
            assert_eq!(source.doi.as_deref(), Some(doi));
            assert_eq!((source.kind.as_str(), source.year), (kind, year), "{doi}");
            let details = [&source.venue, &source.volume, &source.issue, &source.pages];
            assert_eq!(details.map(|d| d.as_deref()), [Some(venue), volume, issue, pages], "{doi}");
            assert_eq!(source.url, Some(format!("https://doi.org/{doi}")));
        }

        let institute = "Vinogradov Russian Language Institute, Russian Academy of Sciences";
        assert_eq!(rest[2].authors, [institute, "Sergey Knyazev", "Svetlana Dyachenko", institute]);
        assert_eq!(rest[1].authors, ["V. Arya", "T. Turletti"]);
        assert_eq!(rest[6].authors, ["Stravopodis"]);
        // `<scp>AI</scp>` over three lines, and entity-escaped `&lt;i&gt;`.
        assert_eq!(rest[3].title, "The role of AI in ecology’s computational carbon footprint");
        assert!(rest[5].title.contains("em povoamentos de Tectona grandis L. na região"));
        let text = rest[4].abstract_text.as_deref().unwrap();
        assert!(text.starts_with("Oligomers of alpha-synuclein are toxic to cells") && !text.contains("  "));
    }

    #[tokio::test]
    async fn skips_authorless_untitled_container_and_retracted_records() {
        let found = run(&serve(200, WORKS).await).await.unwrap();
        assert_eq!(found.len(), 10);
        for skipped in [
            "10.1007/s40278-023-41815-2",
            "10.1371/journal.pone.0046532.t001",
            "10.1002/(sici)1098-1004(1996)8:3<>1.0.co;2-z",
            "10.1371/journal.pone.0033693.derived-retraction",
        ] {
            assert!(found.iter().all(|s| s.doi.as_deref() != Some(skipped)), "{skipped}");
        }
    }

    #[test]
    fn work_types_map_to_kinds() {
        for (work_type, expected) in [
            ("journal-article", "article"),
            ("posted-content", "preprint"),
            ("proceedings-article", "proceedings"),
            ("book-chapter", "chapter"),
            ("reference-entry", "chapter"),
            ("book", "book"),
            ("monograph", "book"),
            ("edited-book", "book"),
            ("dissertation", "other"),
            ("report", "other"),
            ("", "other"),
        ] {
            assert_eq!(kind(work_type), expected, "{work_type}");
        }
    }

    #[test]
    fn page_ranges_are_normalised() {
        for (page, expected) in [
            ("525-535", "525--535"),
            ("145-145", "145"),
            ("S12–S15", "S12--S15"),
            ("e33693", "e33693"),
            ("525--535", "525--535"),
            ("1-2, 5-6", "1-2, 5-6"),
        ] {
            assert_eq!(pages(page), expected);
        }
    }

    #[tokio::test]
    async fn server_errors_and_malformed_bodies_are_reported() {
        let error = run(&serve(500, r#"{"status":"error","message":"boom"}"#).await).await.unwrap_err();
        assert!(error.starts_with("HTTP 500 Internal Server Error: ") && error.contains("boom"), "{error}");

        for body in [r#"{"status":"ok","message":{"items":"#, "Service unavailable", r#"{"message": {"items": 3}}"#] {
            assert!(run(&serve(200, body).await).await.is_err(), "{body}");
        }

        let empty = r#"{"status":"ok","message-type":"work-list","message":{"total-results":0,"items":[]}}"#;
        assert_eq!(run(&serve(200, empty).await).await.unwrap(), []);
    }
}
