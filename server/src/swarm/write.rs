//! Thesis in, paper out. The models deliberate, search the literature, agree
//! an outline, draft in parallel, review each other, and one edits the whole.

use std::collections::HashSet;

use futures::future::{join_all, try_join_all};
use futures::stream::{self, StreamExt};
use serde::{Deserialize, Serialize};
use tex::doc;
use tex::unicode::is_typesettable;

use super::parts::paper_block;
use super::prompts::{self, PartView, Said, SectionBrief};
use super::{Ctx, RunError, RunResult, Summary, Target};
use crate::models::{Depth, WriteConfig};
use crate::store::StoredSource;

const SEARCH_LIMIT: usize = 10;
const SEARCHES_AT_ONCE: usize = 3;
const SCREEN_BATCH: usize = 10;
const MAX_SECTIONS: usize = 10;
const MIN_SECTION_WORDS: u32 = 120;

/// How much work each depth buys.
struct Effort {
    critique: bool,
    queries: usize,
    candidates: usize,
    sources: usize,
    review_rounds: usize,
}

impl Depth {
    fn effort(self) -> Effort {
        match self {
            Self::Quick => Effort { critique: false, queries: 4, candidates: 20, sources: 14, review_rounds: 0 },
            Self::Standard => Effort { critique: true, queries: 6, candidates: 36, sources: 24, review_rounds: 1 },
            Self::Deep => Effort { critique: true, queries: 8, candidates: 50, sources: 32, review_rounds: 2 },
        }
    }
}

#[derive(Deserialize)]
struct Brief {
    #[serde(default)]
    title: String,
    brief: String,
    #[serde(default)]
    queries: Vec<String>,
}

#[derive(Deserialize)]
struct Screened {
    #[serde(default)]
    keep: Vec<Kept>,
}

#[derive(Deserialize)]
struct Kept {
    key: String,
    #[serde(default)]
    finding: String,
}

#[derive(Deserialize, Serialize, Clone)]
struct Outline {
    #[serde(default)]
    title: String,
    sections: Vec<Planned>,
}

#[derive(Deserialize, Serialize, Clone)]
struct Planned {
    title: String,
    #[serde(default)]
    goal: String,
    #[serde(default)]
    points: Vec<String>,
    #[serde(default)]
    sources: Vec<String>,
    #[serde(default)]
    words: u32,
}

#[derive(Deserialize)]
struct Editorial {
    #[serde(default)]
    memo: String,
    #[serde(default)]
    title: String,
    #[serde(default)]
    edits: Vec<SectionEdit>,
}

#[derive(Deserialize)]
pub struct SectionEdit {
    pub section: String,
    pub instruction: String,
}

/// A section as planned, and who is writing it.
struct Assignment {
    target: Target,
    plan: Planned,
    writer: usize,
}

impl Outline {
    /// Drops what the template supplies itself, bounds the size, and fills in word budgets.
    fn tidy(mut self, target_words: u32) -> Self {
        const SUPPLIED: [&str; 4] = ["abstract", "references", "bibliography", "works cited"];
        self.sections
            .retain(|s| !s.title.trim().is_empty() && !SUPPLIED.contains(&s.title.trim().to_lowercase().as_str()));
        self.sections.truncate(MAX_SECTIONS);
        let share = target_words / self.sections.len().max(1) as u32;
        for section in &mut self.sections {
            section.title = section.title.trim().to_owned();
            if section.words < MIN_SECTION_WORDS {
                section.words = share.max(MIN_SECTION_WORDS);
            }
        }
        self
    }

    /// One line per section, so each writer knows what the others cover.
    fn overview(&self) -> String {
        self.sections
            .iter()
            .enumerate()
            .map(|(i, s)| format!("{}. {}: {}", i + 1, s.title, s.goal))
            .collect::<Vec<_>>()
            .join("\n")
    }

    fn markdown(&self) -> String {
        let sections: Vec<String> = self
            .sections
            .iter()
            .map(|s| {
                let points: String = s.points.iter().map(|p| format!("\n- {p}")).collect();
                let sources =
                    if s.sources.is_empty() { String::new() } else { format!("\n\nSources: {}", s.sources.join(", ")) };
                format!("## {} (about {} words)\n{}{points}{sources}", s.title, s.words, s.goal)
            })
            .collect();
        format!("# {}\n\n{}", self.title, sections.join("\n\n"))
    }
}

impl Planned {
    fn plan(&self) -> String {
        let points: String = self.points.iter().map(|p| format!("\n- {p}")).collect();
        format!("Goal: {}{points}", self.goal)
    }
}

pub async fn run(ctx: &Ctx, config: &WriteConfig) -> RunResult<Summary> {
    let effort = config.depth.effort();
    let lead = config
        .lead
        .as_ref()
        .and_then(|id| config.models.iter().position(|m| m == id))
        .filter(|i| *i < ctx.agents.len())
        .unwrap_or(0);
    let thesis = ctx.paper.thesis.as_str();

    let brief = deliberate(ctx, lead, thesis, config.target_words, &effort).await?;
    let sources = if config.research { research(ctx, thesis, &brief, &effort).await? } else { Vec::new() };
    let (outline, assignments) = plan(ctx, lead, thesis, &brief, &sources, config.target_words, &effort).await?;
    let writers = draft(ctx, thesis, &brief, &outline, assignments, &sources, effort.review_rounds).await?;
    integrate(ctx, lead, thesis, &brief, &sources, &writers).await?;
    ctx.finalize(lead).await
}

/// Every model thinks alone, then reads and challenges the others; the lead settles the brief.
async fn deliberate(ctx: &Ctx, lead: usize, thesis: &str, words: u32, effort: &Effort) -> RunResult<Brief> {
    ctx.phase("deliberate", "Thinking through the thesis").await?;
    let positions = ctx.ask_all(prompts::POSITION, None, |_| Some(prompts::position(thesis, words))).await?;
    for p in &positions {
        ctx.note("position", p.agent, None, &p.text).await?;
    }
    let said = |replies: &'_ [super::Reply]| -> Vec<(usize, String)> {
        replies.iter().map(|r| (r.agent, r.text.clone())).collect()
    };
    let positions = said(&positions);

    let mut critiques = Vec::new();
    if effort.critique && positions.len() > 1 {
        let replies = ctx
            .ask_all(prompts::CRITIQUE, None, |i| {
                let own = positions.iter().find(|(agent, _)| *agent == i)?;
                Some(prompts::critique(thesis, &own.1, &as_said(ctx, &positions, Some(i))))
            })
            .await?;
        for c in &replies {
            ctx.note("critique", c.agent, None, &c.text).await?;
        }
        critiques = said(&replies);
    }

    let prompt = prompts::brief(thesis, &as_said(ctx, &positions, None), &as_said(ctx, &critiques, None));
    let (brief, by): (Brief, usize) = ctx.ask_json(lead, prompts::BRIEF, &prompt).await?;
    ctx.note("brief", by, None, &brief.brief).await?;
    Ok(brief)
}

/// Searches the scholarly indexes for the brief's queries and has the models screen what comes back.
async fn research(ctx: &Ctx, thesis: &str, brief: &Brief, effort: &Effort) -> RunResult<Vec<StoredSource>> {
    ctx.phase("research", "Searching the literature").await?;
    sqlx::query("DELETE FROM sources WHERE paper_id = ?")
        .bind(&ctx.paper.id)
        .execute(&ctx.store().db)
        .await
        .map_err(crate::error::AppError::from)?;
    if ctx.app.cfg.research.backends.is_empty() {
        ctx.warn("Literature search is turned off on this server, so the paper will have no references.").await?;
        return Ok(Vec::new());
    }

    let mut seen = HashSet::new();
    let mut queries: Vec<String> = brief
        .queries
        .iter()
        .map(|q| q.trim().to_owned())
        .filter(|q| !q.is_empty() && seen.insert(q.to_lowercase()))
        .take(effort.queries)
        .collect();
    if queries.is_empty() {
        queries.push(thesis.to_owned());
    }
    let search = |query: String| async move { ctx.app.researcher.search(&query, SEARCH_LIMIT).await };
    let found: Vec<research::SearchOutcome> =
        stream::iter(queries).map(search).buffered(SEARCHES_AT_ONCE).collect().await;
    ctx.check_cancelled()?;

    let mut problems = HashSet::new();
    let mut candidates = Vec::new();
    for outcome in found {
        candidates.extend(outcome.sources);
        problems.extend(outcome.errors);
    }
    for problem in problems {
        ctx.warn(format!("A literature index could not be searched ({problem}).")).await?;
    }
    // A record whose title or author names cannot be typeset would be cited with holes in it.
    candidates.retain(|s| {
        !s.title.trim().is_empty() && std::iter::once(&s.title).chain(&s.authors).all(|t| is_typesettable(t))
    });
    let mut candidates = research::dedupe(candidates);
    candidates.truncate(effort.candidates);
    research::assign_keys(&mut candidates);

    let screenings = candidates.chunks(SCREEN_BATCH).enumerate().map(|(i, batch)| async move {
        let prompt = prompts::screen(thesis, &brief.brief, batch);
        match ctx.ask_json::<Screened>(i % ctx.agents.len(), prompts::SCREEN, &prompt).await {
            Ok((screened, _)) => Ok(screened.keep),
            Err(RunError::Cancelled) => Err(RunError::Cancelled),
            // Screening is a refinement: if it fails, the batch is kept unjudged.
            Err(RunError::Failed(_)) => {
                Ok(batch.iter().map(|s| Kept { key: s.key.clone(), finding: String::new() }).collect())
            }
        }
    });
    let kept: Vec<Kept> = try_join_all(screenings).await?.into_iter().flatten().collect();

    let mut sources: Vec<StoredSource> = candidates
        .into_iter()
        .filter_map(|source| {
            let verdict = kept.iter().find(|k| k.key == source.key)?;
            let finding = Some(verdict.finding.trim().to_owned()).filter(|f| !f.is_empty());
            Some(StoredSource { source, finding })
        })
        .collect();
    sources.truncate(effort.sources);
    let added = ctx.store().add_sources(&ctx.paper.id, &sources).await?;
    ctx.emit("sources.added", None, serde_json::json!({ "added": added, "total": sources.len() })).await?;
    if sources.is_empty() {
        ctx.warn("The literature search returned nothing usable, so the paper will have no references.").await?;
    }
    Ok(sources)
}

/// The lead proposes an outline, the others criticise it, the lead revises; then the skeleton is committed.
async fn plan(
    ctx: &Ctx,
    lead: usize,
    thesis: &str,
    brief: &Brief,
    sources: &[StoredSource],
    words: u32,
    effort: &Effort,
) -> RunResult<(Outline, Vec<Assignment>)> {
    ctx.phase("outline", "Planning the structure").await?;
    let listing = prompts::sources(sources, &[]);
    let (mut outline, mut by): (Outline, usize) =
        ctx.ask_json(lead, prompts::OUTLINE, &prompts::outline(thesis, &brief.brief, &listing, words)).await?;

    if effort.critique && ctx.agents.len() > 1 {
        let proposed = serde_json::to_string_pretty(&outline).unwrap_or_default();
        let reviews = ctx
            .ask_all(prompts::OUTLINE_REVIEW, None, |i| {
                (i != by).then(|| prompts::outline_review(thesis, &brief.brief, &proposed, &listing))
            })
            .await?;
        for r in &reviews {
            ctx.note("critique", r.agent, None, &r.text).await?;
        }
        let said: Vec<Said> = reviews.iter().map(|r| Said { by: ctx.label(r.agent), text: &r.text }).collect();
        let prompt = prompts::outline_revise(thesis, &brief.brief, &proposed, &said, &listing, words);
        match ctx.ask_json::<Outline>(by, prompts::OUTLINE, &prompt).await {
            Ok((revised, reviser)) if !revised.sections.is_empty() => (outline, by) = (revised, reviser),
            Err(RunError::Cancelled) => return Err(RunError::Cancelled),
            _ => ctx.warn("The outline could not be revised after review, so the first outline is used.").await?,
        }
    }

    let mut outline = outline.tidy(words);
    if outline.sections.is_empty() {
        return Err(RunError::Failed("The outline step produced no sections.".into()));
    }
    if outline.title.trim().is_empty() {
        outline.title = if brief.title.trim().is_empty() { ctx.paper.title.clone() } else { brief.title.clone() };
    }
    ctx.note("plan", by, None, &outline.markdown()).await?;

    let mut slugs: Vec<String> = Vec::new();
    for section in &outline.sections {
        let base = doc::slugify(&section.title);
        let mut slug = base.clone();
        let mut n = 2;
        while slug == doc::ABSTRACT || slugs.contains(&slug) {
            slug = format!("{base}-{n}");
            n += 1;
        }
        slugs.push(slug);
    }
    let headings: Vec<(String, String)> =
        slugs.iter().cloned().zip(outline.sections.iter().map(|s| s.title.clone())).collect();
    let skeleton = doc::skeleton(&doc::Skeleton {
        title: &outline.title,
        brand: &ctx.app.cfg.brand,
        sections: &headings,
        ai_statement: "",
    });
    let bib = research::to_bibtex(&sources.iter().map(|s| s.source.clone()).collect::<Vec<_>>());
    ctx.commit(ctx.author(by), "Outline", |_| Some((skeleton.clone(), bib.clone()))).await?;
    ctx.label_as_ai_generated().await?;
    ctx.store().rename_paper(&ctx.paper.id, &outline.title).await?;

    let n = ctx.agents.len();
    let assignments = headings
        .into_iter()
        .zip(outline.sections.iter().cloned())
        .enumerate()
        .map(|(i, ((slug, title), plan))| Assignment { target: Target { slug, title }, plan, writer: i % n })
        .collect();
    Ok((outline, assignments))
}

/// Sections are drafted in parallel, each by one model, then peer-reviewed by another and revised.
async fn draft(
    ctx: &Ctx,
    thesis: &str,
    brief: &Brief,
    outline: &Outline,
    assignments: Vec<Assignment>,
    sources: &[StoredSource],
    review_rounds: usize,
) -> RunResult<Vec<(Target, usize)>> {
    ctx.phase("draft", "Drafting the sections").await?;
    let overview = outline.overview();
    let n = ctx.agents.len();

    let section_brief = |a: &Assignment, listing: &'_ str, plan: &'_ str| -> String {
        let s = SectionBrief {
            thesis,
            brief: &brief.brief,
            outline: &overview,
            title: &a.target.title,
            plan,
            sources: listing,
            words: a.plan.words,
        };
        prompts::draft(&s)
    };
    let drafts = assignments.iter().map(|a| {
        let listing = prompts::sources(sources, &a.plan.sources);
        let prompt = section_brief(a, &listing, &a.plan.plan());
        async move { ctx.write_part(a.writer, prompts::DRAFT, &prompt, &a.target, "Draft").await }
    });
    let mut writers: Vec<usize> = try_join_all(drafts).await?;

    for round in 0..review_rounds {
        let label = if round == 0 { "Reviewing each other's sections" } else { "Reviewing the revisions" };
        ctx.phase("review", label).await?;
        let head = ctx.head().await?;
        let reviews = assignments.iter().zip(&writers).map(|(a, &writer)| {
            let listing = prompts::sources(sources, &a.plan.sources);
            let body = doc::part(&head.tex, &a.target.slug).map(|p| head.tex[p.body].to_owned()).unwrap_or_default();
            let overview = &overview;
            async move {
                let plan = a.plan.plan();
                let s = SectionBrief {
                    thesis,
                    brief: &brief.brief,
                    outline: overview,
                    title: &a.target.title,
                    plan: &plan,
                    sources: &listing,
                    words: a.plan.words,
                };
                // With one model the review is a self-review; otherwise it rotates through the others.
                let reviewer = (writer + 1 + round % (n - 1).max(1)) % n;
                let prompt = prompts::review(&s, ctx.label(writer), &body);
                let review = ctx.ask(reviewer, prompts::REVIEW, Some(&a.target), &prompt).await?;
                ctx.note("review", review.agent, Some(&a.target.slug), &review.text).await?;
                let prompt = prompts::revise(&s, ctx.label(review.agent), &body, &review.text, None);
                ctx.write_part(writer, prompts::REVISE, &prompt, &a.target, "Revise").await
            }
        });
        writers = try_join_all(reviews).await?;
    }
    Ok(assignments.into_iter().map(|a| a.target).zip(writers).collect())
}

/// The lead reads the whole paper as its editor, directs changes, then writes the abstract and settles the title.
async fn integrate(
    ctx: &Ctx,
    lead: usize,
    thesis: &str,
    brief: &Brief,
    sources: &[StoredSource],
    writers: &[(Target, usize)],
) -> RunResult<()> {
    ctx.phase("integrate", "Editing the paper as a whole").await?;
    let listing = prompts::sources(sources, &[]);
    let head = ctx.head().await?;
    let prompt = prompts::editorial(thesis, &brief.brief, &paper_block(&head.tex, false), &listing);
    let editorial = match ctx.ask_json::<Editorial>(lead, prompts::EDITORIAL, &prompt).await {
        Ok((editorial, by)) => {
            ctx.note("editorial", by, None, &editorial.memo).await?;
            editorial
        }
        Err(RunError::Cancelled) => return Err(RunError::Cancelled),
        Err(RunError::Failed(why)) => {
            ctx.warn(format!("The editorial pass was skipped. {why}")).await?;
            Editorial { memo: String::new(), title: String::new(), edits: Vec::new() }
        }
    };

    // Each section's own writer makes the editor's change, so the text stays theirs.
    let edits = writers.iter().filter_map(|(target, writer)| {
        let edit = editorial.edits.iter().find(|e| e.section == target.slug)?;
        let body = doc::part(&head.tex, &target.slug).map(|p| head.tex[p.body].to_owned())?;
        let listing = &listing;
        Some(async move {
            let view = PartView { slug: &target.slug, title: &target.title, body: &body };
            let prompt = prompts::edit(thesis, &view, &edit.instruction, &[], listing);
            ctx.write_part(*writer, prompts::EDIT, &prompt, target, "Edit").await
        })
    });
    for outcome in join_all(edits).await {
        match outcome {
            Err(RunError::Cancelled) => return Err(RunError::Cancelled),
            Err(RunError::Failed(why)) => ctx.warn(format!("An editorial change was not applied. {why}")).await?,
            Ok(_) => {}
        }
    }

    let head = ctx.head().await?;
    let target = Target { slug: doc::ABSTRACT.into(), title: "Abstract".into() };
    let prompt = prompts::abstract_(thesis, &paper_block(&head.tex, false));
    ctx.write_part(lead, prompts::ABSTRACT, &prompt, &target, "Write").await?;

    let title = editorial.title.trim();
    if !title.is_empty() {
        ctx.commit(ctx.author(lead), "Title", |head| Some((doc::set_title(&head.tex, title), head.bib.clone())))
            .await?;
        ctx.store().rename_paper(&ctx.paper.id, title).await?;
    }
    Ok(())
}

/// What each agent said, optionally leaving one agent's own contribution out.
fn as_said<'a>(ctx: &'a Ctx, items: &'a [(usize, String)], skip: Option<usize>) -> Vec<Said<'a>> {
    items
        .iter()
        .filter(|(agent, _)| Some(*agent) != skip)
        .map(|(agent, text)| Said { by: ctx.label(*agent), text })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn planned(title: &str, words: u32) -> Planned {
        Planned { title: title.into(), goal: "G".into(), points: vec!["P".into()], sources: vec!["k1".into()], words }
    }

    #[test]
    fn outline_is_tidied_and_rendered() {
        let outline = Outline {
            title: "T".into(),
            sections: vec![
                planned(" Introduction ", 0),
                planned("Abstract", 100),
                planned("References", 0),
                planned("Method", 900),
            ],
        }
        .tidy(1000);
        let titles: Vec<&str> = outline.sections.iter().map(|s| s.title.as_str()).collect();
        assert_eq!(titles, ["Introduction", "Method"]);
        assert_eq!((outline.sections[0].words, outline.sections[1].words), (500, 900));
        assert_eq!(outline.overview(), "1. Introduction: G\n2. Method: G");
        assert!(outline.markdown().starts_with("# T\n\n## Introduction (about 500 words)\nG\n- P\n\nSources: k1"));
        assert_eq!(outline.sections[0].plan(), "Goal: G\n- P");

        let many = Outline { title: String::new(), sections: (0..15).map(|i| planned(&format!("S{i}"), 0)).collect() };
        let many = many.tidy(600);
        assert_eq!(many.sections.len(), MAX_SECTIONS);
        assert_eq!(many.sections[0].words, MIN_SECTION_WORDS);
    }

    #[test]
    fn deeper_runs_do_more() {
        let (quick, deep) = (Depth::Quick.effort(), Depth::Deep.effort());
        assert!(!quick.critique && deep.critique);
        assert!(
            quick.review_rounds < deep.review_rounds && quick.sources < deep.sources && quick.queries < deep.queries
        );
    }

    #[test]
    fn model_json_is_read_leniently() {
        let brief: Brief = serde_json::from_str(r#"{"brief": "B"}"#).unwrap();
        assert!(brief.title.is_empty() && brief.queries.is_empty());
        let outline: Outline = serde_json::from_str(r#"{"sections": [{"title": "A"}]}"#).unwrap();
        assert_eq!(outline.sections[0].words, 0);
        assert!(serde_json::from_str::<Outline>(r#"{"title": "no sections"}"#).is_err());
    }
}
