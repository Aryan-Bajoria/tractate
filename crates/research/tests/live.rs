//! Asks each real index one question. The normal test run never leaves the machine, so this one is opt-in:
//! `cargo test -p research --test live -- --ignored`

use research::{Backend, ResearchConfig, Researcher};

#[tokio::test]
#[ignore = "calls the real OpenAlex, Crossref and arXiv APIs"]
async fn every_index_answers_a_real_search() {
    for backend in [Backend::OpenAlex, Backend::Crossref, Backend::Arxiv] {
        let researcher = Researcher::new(ResearchConfig { backends: vec![backend], ..ResearchConfig::default() });
        let found = researcher.search("retrieval augmented generation factual accuracy", 5).await;
        assert!(found.errors.is_empty(), "{backend:?}: {:?}", found.errors);
        assert!(!found.sources.is_empty(), "{backend:?} found nothing");
        assert!(found.sources.iter().all(|s| !s.title.trim().is_empty()), "{backend:?} sent a record without a title");
        let mut sources = found.sources;
        research::assign_keys(&mut sources);
        assert!(research::to_bibtex(&sources).contains('@'), "{backend:?}: no BibTeX entry was written");
    }
}
