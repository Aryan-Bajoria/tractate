//! Merges the backends' ranked lists into one list with one record per work.

use std::collections::HashMap;

use crate::Source;
use crate::text::{arxiv_id, match_key, name_parts};

/// Interleaves the per-backend lists round-robin, then folds records of the
/// same work into the earliest one. Deterministic for a given input.
pub fn dedupe(sources: Vec<Source>) -> Vec<Source> {
    let mut merged: Vec<Source> = Vec::new();
    let mut by_doi: HashMap<String, usize> = HashMap::new();
    let mut by_title: HashMap<String, Vec<usize>> = HashMap::new();
    for source in interleave(sources) {
        let doi = source.doi.as_ref().map(|doi| doi.to_lowercase());
        let title = Some(match_key(&source.title)).filter(|key| !key.is_empty());
        let known = doi.as_ref().and_then(|doi| by_doi.get(doi).copied()).or_else(|| {
            let candidates = by_title.get(title.as_ref()?)?;
            candidates.iter().copied().find(|&slot| same_title_same_work(&merged[slot], &source))
        });
        let slot = known.unwrap_or(merged.len());
        match known {
            Some(slot) => merged[slot] = merge(std::mem::take(&mut merged[slot]), source),
            None => merged.push(source),
        }
        // Both records' identifiers now lead to the slot, so a third copy finds it through either.
        if let Some(doi) = doi {
            by_doi.entry(doi).or_insert(slot);
        }
        if let Some(title) = title {
            let slots = by_title.entry(title).or_default();
            if !slots.contains(&slot) {
                slots.push(slot);
            }
        }
    }
    merged
}

/// The input arrives grouped by backend, each group in that backend's
/// relevance order; taking one from each in turn keeps any single backend
/// from filling the top of the list.
fn interleave(sources: Vec<Source>) -> Vec<Source> {
    let mut lists: Vec<Vec<Source>> = Vec::new();
    for source in sources {
        match lists.iter_mut().find(|list| list[0].origin == source.origin) {
            Some(list) => list.push(source),
            None => lists.push(vec![source]),
        }
    }
    let longest = lists.iter().map(Vec::len).max().unwrap_or(0);
    let mut lists: Vec<_> = lists.into_iter().map(Vec::into_iter).collect();
    (0..longest).flat_map(|_| lists.iter_mut().filter_map(Iterator::next).collect::<Vec<_>>()).collect()
}

/// Whether two records with the same normalised title describe one work.
/// A title alone is weak evidence ("Introduction", a conference paper and its
/// journal version), and a wrong merge would cite one work with another's
/// details, so the years, the first authors and the DOIs must not disagree.
fn same_title_same_work(a: &Source, b: &Source) -> bool {
    let years_agree = match (a.year, b.year) {
        (Some(a), Some(b)) => a.abs_diff(b) <= 1,
        _ => true,
    };
    // Two publisher DOIs are two publications; a preprint DOI beside a publisher DOI is one work twice.
    let dois_agree = match (&a.doi, &b.doi) {
        (Some(a_doi), Some(b_doi)) => a_doi.eq_ignore_ascii_case(b_doi) || is_preprint(a) || is_preprint(b),
        _ => true,
    };
    years_agree && dois_agree && first_authors_agree(a, b)
}

/// Indexes disagree on name order and middle names, so it is enough that one
/// record's first-author family name occurs in the other's first author.
fn first_authors_agree(a: &Source, b: &Source) -> bool {
    let (Some(a), Some(b)) = (a.authors.first(), b.authors.first()) else {
        return false;
    };
    let family = |name: &str| Some(match_key(name_parts(name).1)).filter(|key| !key.is_empty());
    let names =
        |name: &str, family: Option<String>| family.is_some_and(|f| name.split_whitespace().any(|w| match_key(w) == f));
    names(b, family(a)) || names(a, family(b))
}

fn is_preprint(source: &Source) -> bool {
    source.kind == "preprint" || source.doi.as_deref().is_some_and(|doi| arxiv_id(doi).is_some())
}

/// How far a record's bibliographic details can be trusted when two describe
/// the same work.
fn rank(source: &Source) -> u8 {
    match (source.kind.as_str(), source.origin.as_str()) {
        ("preprint", _) => 0,
        // Published, but arXiv gives the venue as free text and the year of submission.
        (_, "arxiv") => 1,
        _ => 2,
    }
}

/// The better record with its gaps filled from the other. `kept` came first
/// and wins a tie.
fn merge(kept: Source, incoming: Source) -> Source {
    let (mut winner, loser) = if rank(&incoming) > rank(&kept) { (incoming, kept) } else { (kept, incoming) };
    // A preprint server is not where the published version appeared.
    if rank(&loser) > 0 || rank(&winner) == 0 {
        fill(&mut winner.venue, loser.venue);
        fill(&mut winner.volume, loser.volume);
        fill(&mut winner.issue, loser.issue);
        fill(&mut winner.pages, loser.pages);
    }
    fill(&mut winner.year, loser.year);
    fill(&mut winner.doi, loser.doi);
    fill(&mut winner.url, loser.url);
    fill(&mut winner.abstract_text, loser.abstract_text);
    fill(&mut winner.cited_by, loser.cited_by);
    if winner.authors.is_empty() {
        winner.authors = loser.authors;
    }
    if winner.key.is_empty() {
        winner.key = loser.key;
    }
    winner
}

fn fill<T>(slot: &mut Option<T>, other: Option<T>) {
    if slot.is_none() {
        *slot = other;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn source(origin: &str, title: &str, first_author: &str, year: Option<i32>, doi: Option<&str>) -> Source {
        Source {
            title: title.into(),
            authors: vec![first_author.into(), "Sam Cox".into()],
            year,
            doi: doi.map(str::to_owned),
            kind: "article".into(),
            origin: origin.into(),
            ..Source::default()
        }
    }

    fn titles(sources: &[Source]) -> Vec<&str> {
        sources.iter().map(|s| s.title.as_str()).collect()
    }

    #[test]
    fn backends_are_interleaved_round_robin() {
        let input = vec![
            source("openalex", "A1", "Ann Lee", Some(2001), None),
            source("openalex", "A2", "Ann Lee", Some(2002), None),
            source("openalex", "A3", "Ann Lee", Some(2003), None),
            source("crossref", "B1", "Bo Chen", Some(2004), None),
            source("arxiv", "C1", "Cy Diaz", Some(2005), None),
            source("arxiv", "C2", "Cy Diaz", Some(2006), None),
        ];
        assert_eq!(titles(&dedupe(input)), ["A1", "B1", "C1", "A2", "C2", "A3"]);
        assert_eq!(dedupe(Vec::new()), []);
    }

    #[test]
    fn records_with_the_same_doi_merge_and_fill_each_others_gaps() {
        let openalex = Source {
            volume: Some("6".into()),
            cited_by: Some(236),
            url: Some("https://doi.org/10.1038/s42256-024-00832-8".into()),
            ..source(
                "openalex",
                "Augmenting large language models with chemistry tools",
                "Andres M. Bran",
                Some(2024),
                Some("10.1038/s42256-024-00832-8"),
            )
        };
        let crossref = Source {
            venue: Some("Nature Machine Intelligence".into()),
            volume: Some("06".into()),
            issue: Some("5".into()),
            pages: Some("525--535".into()),
            abstract_text: Some("Large language models…".into()),
            cited_by: Some(232),
            ..source(
                "crossref",
                "Augmenting Large Language Models With Chemistry Tools",
                "Andres M. Bran",
                None,
                Some("10.1038/S42256-024-00832-8"),
            )
        };
        let merged = dedupe(vec![openalex.clone(), crossref.clone()]);
        assert_eq!(
            merged,
            [Source {
                venue: crossref.venue,
                issue: crossref.issue,
                pages: crossref.pages,
                abstract_text: crossref.abstract_text,
                ..openalex
            }]
        );
    }

    #[test]
    fn a_published_version_replaces_its_preprint_in_the_preprints_position() {
        let preprint = Source {
            kind: "preprint".into(),
            venue: Some("arXiv preprint arXiv:2304.05376".into()),
            url: Some("https://arxiv.org/abs/2304.05376".into()),
            abstract_text: Some("Over the last decades…".into()),
            ..source(
                "arxiv",
                "Augmenting large-language models with chemistry tools",
                "Andres M Bran",
                Some(2023),
                Some("10.48550/arxiv.2304.05376"),
            )
        };
        let other = source("arxiv", "Something else", "Cy Diaz", Some(2020), Some("10.48550/arxiv.2001.00001"));
        let published = Source {
            pages: Some("525--535".into()),
            ..source(
                "crossref",
                "Augmenting large language models with chemistry tools",
                "Andres M. Bran",
                Some(2024),
                Some("10.1038/s42256-024-00832-8"),
            )
        };
        let unrelated = source("crossref", "Unrelated", "Bo Chen", Some(2019), Some("10.1/unrelated"));

        let merged = dedupe(vec![preprint.clone(), other, unrelated, published.clone()]);
        assert_eq!(
            titles(&merged),
            ["Augmenting large language models with chemistry tools", "Unrelated", "Something else"]
        );
        // The publisher's record wins; it takes the abstract but not the preprint server as its venue.
        assert_eq!(
            merged[0],
            Source { abstract_text: preprint.abstract_text.clone(), url: preprint.url.clone(), ..published.clone() }
        );

        // A later copy of the preprint still finds the merged record through the preprint's DOI.
        let again = Source { origin: "openalex".into(), cited_by: Some(106), ..preprint.clone() };
        let merged = dedupe(vec![preprint, published, again]);
        assert_eq!(merged.len(), 1);
        assert_eq!((merged[0].origin.as_str(), merged[0].cited_by), ("crossref", Some(106)));
        assert_eq!(merged[0].venue, None);
    }

    #[test]
    fn arxivs_own_record_of_a_published_paper_yields_to_the_publishers() {
        let arxiv = Source {
            venue: Some("Proc. 2023 IEEE ICSTW, pp. 66-69".into()),
            ..source(
                "arxiv",
                "Towards Explainable Test Case Prioritisation",
                "Aurora Ramírez",
                Some(2024),
                Some("10.1109/icstw58534.2023.00023"),
            )
        };
        let crossref = Source {
            kind: "proceedings".into(),
            pages: Some("66--69".into()),
            ..source(
                "crossref",
                "Towards Explainable Test Case Prioritisation",
                "Aurora Ramirez",
                Some(2023),
                Some("10.1109/icstw58534.2023.00023"),
            )
        };
        let merged = dedupe(vec![arxiv.clone(), crossref.clone()]);
        assert_eq!(merged, [Source { venue: arxiv.venue.clone(), ..crossref.clone() }]);
        assert_eq!(dedupe(vec![crossref.clone(), arxiv.clone()]), merged);
    }

    #[test]
    fn titles_match_only_when_year_and_first_author_agree() {
        let base = source("openalex", "Deep Learning", "Yann LeCun", Some(2015), None);
        let same = |other: Source| dedupe(vec![base.clone(), other]).len() == 1;

        assert!(same(source("crossref", "deep learning.", "Y. LeCun", Some(2015), None)));
        assert!(same(source("crossref", "Deep learning", "LeCun Yann", Some(2016), None)));
        assert!(same(source("crossref", "Deep-Learning", "Yann Lecun", None, None)));
        assert!(same(source("crossref", "Deep Learning", "Yann LeCun", Some(2014), Some("10.1/x"))));

        assert!(!same(source("crossref", "Deep Learning", "Yann LeCun", Some(2017), None)));
        assert!(!same(source("crossref", "Deep Learning", "Ian Goodfellow", Some(2015), None)));
        assert!(!same(source("crossref", "Deep Learning II", "Yann LeCun", Some(2015), None)));
        assert!(!same(Source { authors: Vec::new(), ..source("crossref", "Deep Learning", "", Some(2015), None) }));
    }

    #[test]
    fn two_publisher_dois_are_two_works_even_with_one_title() {
        let conference = source("crossref", "Attention Models", "Ann Lee", Some(2019), Some("10.1109/conf.2019.1"));
        let journal = source("openalex", "Attention Models", "Ann Lee", Some(2020), Some("10.1016/j.journal.2020.1"));
        assert_eq!(dedupe(vec![conference, journal]).len(), 2);
    }

    #[test]
    fn untitled_records_never_match_each_other_by_title() {
        let blank = |origin| source(origin, "?!", "Ann Lee", Some(2020), None);
        assert_eq!(dedupe(vec![blank("openalex"), blank("crossref")]).len(), 2);
    }

    #[test]
    fn non_latin_titles_and_names_are_compared_as_written() {
        let a = source("openalex", "深度学习综述", "王伟", Some(2020), None);
        let b = source("crossref", "深度学习综述", "王伟", Some(2020), None);
        let c = source("crossref", "机器学习综述", "王伟", Some(2020), None);
        assert_eq!(dedupe(vec![a, b, c]).len(), 2);
    }

    #[test]
    fn an_assigned_key_survives_a_merge() {
        let cited = Source {
            key: "bran2023chemcrow".into(),
            kind: "preprint".into(),
            ..source("arxiv", "ChemCrow", "Andres M Bran", Some(2023), Some("10.48550/arxiv.2304.05376"))
        };
        let published =
            source("crossref", "ChemCrow", "Andres M. Bran", Some(2024), Some("10.1038/s42256-024-00832-8"));
        let merged = dedupe(vec![cited, published]);
        assert_eq!((merged[0].key.as_str(), merged[0].origin.as_str()), ("bran2023chemcrow", "crossref"));
    }

    #[test]
    fn the_result_does_not_depend_on_anything_but_the_input() {
        let input: Vec<Source> = (0..40)
            .map(|i| {
                let origin = ["openalex", "crossref", "arxiv"][i % 3];
                source(origin, &format!("Title {}", i % 7), "Ann Lee", Some(2000 + (i % 5) as i32), None)
            })
            .collect();
        let first = dedupe(input.clone());
        assert!(first.len() < input.len());
        assert!((0..20).all(|_| dedupe(input.clone()) == first));
    }
}
