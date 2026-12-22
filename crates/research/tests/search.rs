//! `Researcher::search` end to end, against mock indexes serving recorded responses.

use std::time::{Duration, Instant};

use research::{Backend, ResearchConfig, Researcher, Source, set_arxiv_min_interval};
use wiremock::matchers::{method, path, query_param};
use wiremock::{Mock, MockServer, ResponseTemplate};

const OPENALEX: &str = include_str!("fixtures/openalex_works.json");
const CROSSREF: &str = include_str!("fixtures/crossref_works.json");
const ARXIV: &str = include_str!("fixtures/arxiv_search.xml");

/// Every test in this file shares the process-wide arXiv gate, so all use one interval.
const ARXIV_INTERVAL: Duration = Duration::from_millis(150);

async fn index(route: &str, status: u16, body: &str) -> MockServer {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path(route))
        .respond_with(ResponseTemplate::new(status).set_body_string(body))
        .mount(&server)
        .await;
    server
}

fn researcher(openalex: &MockServer, crossref: &MockServer, arxiv: &MockServer) -> Researcher {
    set_arxiv_min_interval(ARXIV_INTERVAL);
    Researcher::new(ResearchConfig {
        openalex_url: openalex.uri(),
        crossref_url: crossref.uri(),
        arxiv_url: arxiv.uri(),
        timeout: Duration::from_secs(10),
        ..ResearchConfig::default()
    })
}

fn with_doi<'a>(sources: &'a [Source], doi: &str) -> Vec<&'a Source> {
    sources.iter().filter(|s| s.doi.as_deref() == Some(doi)).collect()
}

#[tokio::test]
async fn merges_the_three_indexes_into_one_ranked_list() {
    let (openalex, crossref, arxiv) = (
        index("/works", 200, OPENALEX).await,
        index("/works", 200, CROSSREF).await,
        index("/api/query", 200, ARXIV).await,
    );
    let outcome = researcher(&openalex, &crossref, &arxiv).search("chemistry tools", 10).await;

    assert_eq!(outcome.errors, Vec::<String>::new());
    // 2 from OpenAlex, 10 from Crossref and 5 from arXiv; OpenAlex and Crossref share one article.
    assert_eq!(outcome.sources.len(), 16);
    assert!(outcome.sources.iter().all(|s| s.key.is_empty() && !s.title.is_empty()));

    // One from each index in turn: the first backend's best match leads.
    let origins: Vec<&str> = outcome.sources.iter().map(|s| s.origin.as_str()).collect();
    assert_eq!(origins[..7], ["openalex", "arxiv", "openalex", "crossref", "arxiv", "crossref", "arxiv"]);

    let shared = with_doi(&outcome.sources, "10.1038/s42256-024-00832-8");
    assert_eq!(shared.len(), 1);
    assert!(std::ptr::eq(shared[0], &outcome.sources[0]));
    assert_eq!(shared[0].title, "Augmenting large language models with chemistry tools");
    assert_eq!(shared[0].authors.len(), 6);
    assert_eq!(shared[0].venue.as_deref(), Some("Nature Machine Intelligence"));
    assert_eq!(
        (shared[0].year, shared[0].pages.as_deref(), shared[0].cited_by),
        (Some(2024), Some("525--535"), Some(236))
    );

    assert_eq!(outcome.sources[1].doi.as_deref(), Some("10.1109/icstw55395.2022.00035"));
    assert_eq!(outcome.sources[2].doi.as_deref(), Some("10.48550/arxiv.2304.05376"));
    assert_eq!(outcome.sources[3].doi.as_deref(), Some("10.1101/2024.04.01.587366"));

    for (server, parameter) in [(&openalex, "search"), (&crossref, "query.bibliographic"), (&arxiv, "search_query")] {
        let requests = server.received_requests().await.unwrap();
        assert_eq!(requests.len(), 1);
        let sent = requests[0].url.query_pairs().find(|(name, _)| name == parameter).unwrap().1.into_owned();
        assert_eq!(sent.trim_start_matches("all:"), "chemistry tools");
        assert_eq!(
            requests[0].headers["user-agent"].to_str().unwrap(),
            concat!("research/", env!("CARGO_PKG_VERSION"))
        );
    }
}

#[tokio::test]
async fn a_failing_index_is_reported_and_the_others_still_answer() {
    let (openalex, crossref, arxiv) = (
        index("/works", 200, OPENALEX).await,
        index("/works", 500, r#"{"status":"error","message":"upstream down"}"#).await,
        index("/api/query", 200, ARXIV).await,
    );
    let outcome = researcher(&openalex, &crossref, &arxiv).search("chemistry tools", 10).await;

    assert_eq!(outcome.errors.len(), 1);
    assert!(outcome.errors[0].starts_with("Crossref: HTTP 500 Internal Server Error"), "{:?}", outcome.errors);
    assert!(outcome.errors[0].contains("upstream down"));
    assert_eq!(outcome.sources.len(), 7);
    assert!(outcome.sources.iter().all(|s| s.origin != "crossref"));
}

#[tokio::test]
async fn every_index_failing_leaves_no_sources_and_three_errors() {
    let (openalex, crossref, arxiv) =
        (index("/works", 503, "").await, index("/works", 200, "<html>").await, index("/api/query", 200, "{}").await);
    let outcome = researcher(&openalex, &crossref, &arxiv).search("chemistry tools", 10).await;

    assert_eq!(outcome.sources, []);
    assert_eq!(outcome.errors.len(), 3);
    assert_eq!(outcome.errors[0], "OpenAlex: HTTP 503 Service Unavailable");
    assert!(outcome.errors[1].starts_with("Crossref: invalid JSON"), "{:?}", outcome.errors);
    assert!(outcome.errors[2].starts_with("Arxiv: invalid Atom feed"), "{:?}", outcome.errors);
}

#[tokio::test]
async fn only_configured_backends_are_asked_and_empty_searches_ask_no_one() {
    let (openalex, crossref, arxiv) = (
        index("/works", 200, OPENALEX).await,
        index("/works", 200, CROSSREF).await,
        index("/api/query", 200, ARXIV).await,
    );
    set_arxiv_min_interval(ARXIV_INTERVAL);
    let only_crossref = Researcher::new(ResearchConfig {
        backends: vec![Backend::Crossref],
        openalex_url: openalex.uri(),
        crossref_url: crossref.uri(),
        arxiv_url: arxiv.uri(),
        mailto: Some("someone@university.edu".into()),
        ..ResearchConfig::default()
    });

    for (query, limit) in [("", 10), ("  \n", 10), ("chemistry", 0)] {
        let outcome = only_crossref.search(query, limit).await;
        assert!(outcome.sources.is_empty() && outcome.errors.is_empty());
    }
    assert!(crossref.received_requests().await.unwrap().is_empty());

    let outcome = only_crossref.search("chemistry", 3).await;
    assert_eq!(outcome.sources.len(), 10);
    assert!(openalex.received_requests().await.unwrap().is_empty());
    assert!(arxiv.received_requests().await.unwrap().is_empty());
    let requests = crossref.received_requests().await.unwrap();
    assert!(requests[0].url.query_pairs().any(|(name, value)| name == "rows" && value == "3"));
}

#[tokio::test]
async fn arxiv_requests_keep_their_distance() {
    let arxiv = MockServer::start().await;
    Mock::given(method("GET"))
        .and(query_param("sortBy", "relevance"))
        .respond_with(ResponseTemplate::new(200).set_body_string(ARXIV))
        .expect(2)
        .mount(&arxiv)
        .await;
    set_arxiv_min_interval(ARXIV_INTERVAL);
    let researcher = Researcher::new(ResearchConfig {
        backends: vec![Backend::Arxiv],
        arxiv_url: arxiv.uri(),
        ..ResearchConfig::default()
    });

    let started = Instant::now();
    let (first, second) = tokio::join!(researcher.search("testing", 5), researcher.search("testing", 5));
    assert!(started.elapsed() >= ARXIV_INTERVAL, "{:?}", started.elapsed());
    assert_eq!((first.sources.len(), second.sources.len()), (5, 5));
}
