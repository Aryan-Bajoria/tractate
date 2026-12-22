//! arXiv search (`GET /api/query`), answered as an Atom feed.

use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use reqwest::Client;
use roxmltree::{Document, Node};
use tokio::sync::{Mutex, MutexGuard};
use tokio::time::Instant;

use crate::http::{self, MAX_RESULTS};
use crate::text::{collapse_ws, normalize_doi};
use crate::{ResearchConfig, Source};

const ATOM: &str = "http://www.w3.org/2005/Atom";
const ARXIV: &str = "http://arxiv.org/schemas/atom";

static GATE: Gate = Gate(Mutex::const_new(None));
static MIN_INTERVAL_MS: AtomicU64 = AtomicU64::new(3_000);

/// Sets the minimum spacing between arXiv requests for the whole process.
/// The default of three seconds is what arXiv's terms of use ask for; shorten
/// it only to test against a mock server.
pub fn set_arxiv_min_interval(interval: Duration) {
    let millis = u64::try_from(interval.as_millis()).unwrap_or(u64::MAX);
    MIN_INTERVAL_MS.store(millis, Ordering::Relaxed);
}

/// Lets one request through at a time, each starting no sooner than
/// `interval` after the previous one ended.
struct Gate(Mutex<Option<Instant>>);

/// Held for the duration of a request; dropping it starts the interval.
struct Slot<'a>(MutexGuard<'a, Option<Instant>>);

impl Gate {
    async fn enter(&self, interval: Duration) -> Slot<'_> {
        let last = self.0.lock().await;
        if let Some(previous) = *last {
            tokio::time::sleep_until(previous + interval).await;
        }
        Slot(last)
    }
}

impl Drop for Slot<'_> {
    fn drop(&mut self) {
        *self.0 = Some(Instant::now());
    }
}

pub(crate) async fn search(
    http: &Client,
    cfg: &ResearchConfig,
    query: &str,
    limit: usize,
) -> Result<Vec<Source>, String> {
    let terms = plain_terms(query);
    if terms.is_empty() {
        return Ok(Vec::new());
    }
    let url = format!("{}/api/query", cfg.arxiv_url.trim_end_matches('/'));
    let params = [
        ("search_query", format!("all:{terms}")),
        ("start", "0".to_owned()),
        ("max_results", limit.min(MAX_RESULTS).to_string()),
        ("sortBy", "relevance".to_owned()),
    ];
    let interval = Duration::from_millis(MIN_INTERVAL_MS.load(Ordering::Relaxed));
    let _slot = tokio::time::timeout(cfg.timeout, GATE.enter(interval))
        .await
        .map_err(|_| "too many searches are waiting for arXiv's rate limit".to_owned())?;
    let response = http::get(http, &url, &params, None).await?;
    // arXiv explains a rejected query in a feed of its own, sent with the error status.
    let report = Document::parse(&response.body).ok().filter(|_| !response.status.is_success());
    match report.and_then(|feed| rejection(feed.root_element())) {
        Some(reason) => Err(response.failure(&reason)),
        None => parse(&response.success()?),
    }
}

/// The query as bare words. `all:<query>` is an expression in arXiv's query
/// language, where `:` selects a field, quotes and parentheses group, and
/// capitalised AND, OR and ANDNOT are operators; a paper title pasted in as a
/// query must not be read as any of that.
fn plain_terms(query: &str) -> String {
    let words = query.replace(|c: char| !(c.is_alphanumeric() || "-.'".contains(c)), " ");
    let words = words.split_whitespace().map(|word| word.trim_matches(['-', '.', '\'']));
    let words = words.filter(|word| !word.is_empty()).map(|word| match word {
        "AND" | "OR" | "ANDNOT" => word.to_lowercase(),
        _ => word.to_owned(),
    });
    words.collect::<Vec<_>>().join(" ")
}

fn parse(xml: &str) -> Result<Vec<Source>, String> {
    let document = Document::parse(xml).map_err(|e| format!("invalid Atom feed: {e}"))?;
    let feed = document.root_element();
    if !feed.has_tag_name((ATOM, "feed")) {
        let found = feed.tag_name().name();
        return Err(format!("unexpected response: <{found}> is not an Atom feed"));
    }
    match rejection(feed) {
        Some(reason) => Err(reason),
        None => Ok(entries(feed).filter_map(source).collect()),
    }
}

/// arXiv's explanation when the feed is an error report: a single entry whose
/// id is under `/api/errors`.
fn rejection(feed: Node) -> Option<String> {
    let is_error = |id: String| id.contains("/api/errors");
    let error = entries(feed).find(|entry| child_text(*entry, ATOM, "id").is_some_and(is_error))?;
    child_text(error, ATOM, "summary").or_else(|| Some("arXiv rejected the query".to_owned()))
}

fn entries<'a>(feed: Node<'a, 'a>) -> impl Iterator<Item = Node<'a, 'a>> {
    feed.children().filter(|node| node.has_tag_name((ATOM, "entry")))
}

fn source(entry: Node) -> Option<Source> {
    let text = |namespace, name| child_text(entry, namespace, name);
    let id = arxiv_id(&text(ATOM, "id")?)?;
    let journal_ref = text(ARXIV, "journal_ref");
    let published_doi = text(ARXIV, "doi").and_then(|doi| normalize_doi(&doi));
    let authors = entry.children().filter(|node| node.has_tag_name((ATOM, "author")));
    Some(Source {
        title: text(ATOM, "title")?,
        authors: authors.filter_map(|author| child_text(author, ATOM, "name")).collect(),
        // The date version 1 was submitted.
        year: text(ATOM, "published").and_then(|date| date.get(..4)?.parse().ok()),
        kind: journal_ref.as_ref().map_or("preprint", |_| "article").to_owned(),
        venue: journal_ref.or_else(|| Some(format!("arXiv preprint arXiv:{id}"))),
        doi: published_doi.or_else(|| Some(format!("10.48550/arxiv.{}", id.to_lowercase()))),
        url: Some(format!("https://arxiv.org/abs/{id}")),
        abstract_text: text(ATOM, "summary"),
        origin: "arxiv".to_owned(),
        ..Source::default()
    })
}

/// `http://arxiv.org/abs/2202.12139v1` gives `2202.12139`, and the pre-2007
/// form `…/abs/astro-ph/0601001v1` gives `astro-ph/0601001`.
fn arxiv_id(entry_id: &str) -> Option<String> {
    let versioned = entry_id.split_once("/abs/")?.1.trim();
    let is_number = |text: &str| !text.is_empty() && text.bytes().all(|b| b.is_ascii_digit());
    let id = match versioned.rsplit_once('v') {
        Some((id, version)) if is_number(version) => id,
        _ => versioned,
    };
    (!id.is_empty()).then(|| id.to_owned())
}

fn child_text(node: Node, namespace: &str, name: &str) -> Option<String> {
    let child = node.children().find(|child| child.has_tag_name((namespace, name)))?;
    Some(collapse_ws(child.text()?)).filter(|text| !text.is_empty())
}

#[cfg(test)]
mod tests {
    use wiremock::matchers::{method, path, query_param};
    use wiremock::{Mock, MockServer, ResponseTemplate};

    use super::*;

    const SEARCH: &str = include_str!("../tests/fixtures/arxiv_search.xml");
    const OLD_ID: &str = include_str!("../tests/fixtures/arxiv_old_id.xml");
    const ERROR: &str = include_str!("../tests/fixtures/arxiv_error.xml");
    const EMPTY: &str = include_str!("../tests/fixtures/arxiv_empty.xml");
    const ICSTW: &str =
        "IEEE International Conference on Software Testing, Verification and Validation Workshops (ICSTW)";

    async fn serve(status: u16, body: &str) -> MockServer {
        let server = MockServer::start().await;
        Mock::given(method("GET"))
            .and(path("/api/query"))
            .respond_with(ResponseTemplate::new(status).set_body_string(body))
            .mount(&server)
            .await;
        server
    }

    async fn run(server: &MockServer, query: &str, limit: usize) -> Result<Vec<Source>, String> {
        set_arxiv_min_interval(Duration::from_millis(1));
        let cfg =
            ResearchConfig { arxiv_url: server.uri(), timeout: Duration::from_secs(5), ..ResearchConfig::default() };
        search(&Client::new(), &cfg, query, limit).await
    }

    fn some(text: &str) -> Option<String> {
        Some(text.to_owned())
    }

    #[tokio::test]
    async fn sends_documented_parameters() {
        let server = MockServer::start().await;
        Mock::given(method("GET"))
            .and(path("/api/query"))
            .and(query_param("search_query", "all:Testing Deep-Learning models a first study and more"))
            .and(query_param("start", "0"))
            .and(query_param("max_results", "50"))
            .and(query_param("sortBy", "relevance"))
            .respond_with(ResponseTemplate::new(200).set_body_string(SEARCH))
            .expect(1)
            .mount(&server)
            .await;
        let query = "Testing \"Deep-Learning\" models: a (first) study AND more?";
        assert_eq!(run(&server, query, 80).await.unwrap().len(), 5);
    }

    #[tokio::test]
    async fn a_query_without_words_is_not_sent() {
        let server = serve(200, SEARCH).await;
        assert_eq!(run(&server, " :() \"\" - ", 5).await.unwrap(), []);
        assert!(server.received_requests().await.unwrap().is_empty());
    }

    #[tokio::test]
    async fn maps_published_and_unpublished_entries() {
        let found = run(&serve(200, SEARCH).await, "testing", 10).await.unwrap();

        let published = Source {
            title: "Testing Deep Learning Models: A First Comparative Study of Multiple Testing Techniques".into(),
            authors: ["Mohit Kumar Ahuja", "Arnaud Gotlieb", "Helge Spieker"].map(str::to_owned).to_vec(),
            year: Some(2022),
            venue: Some(format!("Artificial Intelligence in Software Testing @ 2022 {ICSTW}")),
            // `arxiv:doi` is 10.1109/ICSTW55395.2022.00035.
            doi: some("10.1109/icstw55395.2022.00035"),
            url: some("https://arxiv.org/abs/2202.12139"),
            abstract_text: found[0].abstract_text.clone(),
            kind: "article".into(),
            origin: "arxiv".into(),
            ..Source::default()
        };
        assert_eq!(found[0], published);
        let summary = published.abstract_text.as_deref().unwrap();
        assert!(summary.starts_with("Deep Learning (DL) has revolutionized the capabilities of vision-based"));
        assert!(summary.ends_with("on a classical benchmark used in VBS and discuss its results."));
        // The feed wraps the summary over several indented lines.
        assert_eq!(summary.split(' ').count(), 163);
        assert!(!summary.contains(char::is_control) && !summary.contains("  "));

        let preprint = Source {
            title: "A Survey on Web Testing: On the Rise of AI and Applications in Industry".into(),
            authors: ["Iva Kertusha", "Gebremariem Assress", "Onur Duman", "Andrea Arcuri"].map(str::to_owned).to_vec(),
            year: Some(2025),
            venue: some("arXiv preprint arXiv:2503.05378"),
            doi: some("10.48550/arxiv.2503.05378"),
            url: some("https://arxiv.org/abs/2503.05378"),
            abstract_text: found[4].abstract_text.clone(),
            kind: "preprint".into(),
            origin: "arxiv".into(),
            ..Source::default()
        };
        assert_eq!(found[4], preprint);
        let summary = preprint.abstract_text.as_deref().unwrap();
        assert!(summary.starts_with("Web application testing is an essential practice to ensure"));
        assert_eq!(summary.split(' ').count(), 192);

        // (year, venue, doi, url); all three carry a journal reference.
        let between = [
            (
                2024,
                format!("Proc. 2023 {ICSTW}, pp. 66-69"),
                "10.1109/icstw58534.2023.00023",
                "https://arxiv.org/abs/2405.13786",
            ),
            (2023, format!("2023 {ICSTW}"), "10.1109/icstw58534.2023.00078", "https://arxiv.org/abs/2302.03287"),
            // A journal reference but no publisher DOI: the arXiv DOI stands in.
            (
                2012,
                "International Journal of Software Engineering & Applications (IJSEA), Vol.3, No.1, January 2012"
                    .to_owned(),
                "10.48550/arxiv.1202.4527",
                "https://arxiv.org/abs/1202.4527",
            ),
        ];
        for (source, (year, venue, doi, url)) in found[1..4].iter().zip(between) {
            assert_eq!(source.year, Some(year), "{doi}");
            assert_eq!([&source.venue, &source.doi, &source.url], [&Some(venue), &some(doi), &some(url)]);
            assert_eq!(source.kind, "article", "{doi}");
        }
        assert_eq!(found[1].authors, ["Aurora Ramírez", "Mario Berrios", "José Raúl Romero", "Robert Feldt"]);
        assert_eq!(found[2].title, "ChatGPT and Software Testing Education: Promises & Perils");
    }

    #[tokio::test]
    async fn maps_identifiers_from_before_2007() {
        let found = run(&serve(200, OLD_ID).await, "hot jupiters", 10).await.unwrap();
        assert_eq!(found.len(), 1);
        let old = &found[0];
        assert_eq!(old.authors, ["Andrew Gould", "Susan Dorsher", "B. Scott Gaudi", "Andrzej Udalski"]);
        assert_eq!((old.year, old.kind.as_str()), (Some(2006), "article"));
        assert_eq!(old.venue, some("ActaAstron.56:1-50,2006"));
        assert_eq!(old.doi, some("10.48550/arxiv.astro-ph/0601001"));
        assert_eq!(old.url, some("https://arxiv.org/abs/astro-ph/0601001"));
        assert!(old.abstract_text.as_deref().unwrap().contains("limit of V_max<17.5. Hence"));
    }

    #[test]
    fn identifiers_lose_only_a_version_suffix() {
        for (entry_id, expected) in [
            ("http://arxiv.org/abs/2202.12139v12", Some("2202.12139")),
            ("https://arxiv.org/abs/2202.12139", Some("2202.12139")),
            ("http://arxiv.org/abs/solv-int/9901001", Some("solv-int/9901001")),
            ("http://arxiv.org/abs/math.GT/0309136v2", Some("math.GT/0309136")),
            ("https://arxiv.org/api/errors#incorrect_id_format_for_abc", None),
            ("http://arxiv.org/abs/", None),
        ] {
            assert_eq!(arxiv_id(entry_id).as_deref(), expected, "{entry_id}");
        }
    }

    #[test]
    fn queries_are_reduced_to_words() {
        for (query, expected) in [
            ("BERT: Pre-training of (Deep) \"Transformers\"", "BERT Pre-training of Deep Transformers"),
            ("supply AND demand OR price ANDNOT tax", "supply and demand or price andnot tax"),
            ("  -x  au:smith ti:O'Neil's 3.5 C++ ", "x au smith ti O'Neil's 3.5 C"),
            ("Schrödinger 方程", "Schrödinger 方程"),
            ("?!", ""),
        ] {
            assert_eq!(plain_terms(query), expected);
        }
    }

    #[tokio::test]
    async fn a_rejected_query_reports_arxivs_explanation() {
        let error = run(&serve(400, ERROR).await, "q", 5).await.unwrap_err();
        assert_eq!(error, "HTTP 400 Bad Request: incorrect id format for abc");
        // The same report is recognised if it ever arrives with a success status.
        let error = run(&serve(200, ERROR).await, "q", 5).await.unwrap_err();
        assert_eq!(error, "incorrect id format for abc");
    }

    #[tokio::test]
    async fn empty_feeds_server_errors_and_malformed_bodies() {
        assert_eq!(run(&serve(200, EMPTY).await, "q", 5).await.unwrap(), []);

        let page = "<html><body>Internal Server Error</body></html>";
        let error = run(&serve(500, page).await, "q", 5).await.unwrap_err();
        assert_eq!(error, "HTTP 500 Internal Server Error: Internal Server Error");

        for body in [
            r#"<feed xmlns="http://www.w3.org/2005/Atom"><entry>"#,
            "not xml at all",
            "<html><body>Rate exceeded.</body></html>",
            "",
        ] {
            assert!(run(&serve(200, body).await, "q", 5).await.is_err(), "{body}");
        }
    }

    #[tokio::test]
    async fn the_gate_spaces_requests_and_runs_one_at_a_time() {
        let gate = Gate(Mutex::const_new(None));
        let interval = Duration::from_millis(120);
        let started = Instant::now();
        let request = || async {
            let _slot = gate.enter(interval).await;
            let entered = started.elapsed();
            tokio::time::sleep(Duration::from_millis(30)).await;
            (entered, started.elapsed())
        };
        let mut spans = futures::future::join_all([request(), request(), request()]).await;
        spans.sort();
        assert!(spans[0].0 < Duration::from_millis(100), "the first request waited: {spans:?}");
        for pair in spans.windows(2) {
            assert!(pair[1].0 >= pair[0].1 + interval, "a request entered early: {spans:?}");
        }
    }

    #[tokio::test]
    async fn an_abandoned_wait_does_not_hold_the_gate() {
        let gate = Gate(Mutex::const_new(None));
        drop(gate.enter(Duration::ZERO).await);
        let within = |millis, interval| tokio::time::timeout(Duration::from_millis(millis), gate.enter(interval));
        assert!(within(20, Duration::from_secs(3600)).await.is_err());
        assert!(within(500, Duration::ZERO).await.is_ok());
    }
}
