//! Changing a finished paper: one part or all of it, by one of three strategies.

use futures::future::try_join_all;
use serde::Deserialize;
use tex::doc;

use super::parts::{paper_block, views};
use super::prompts::{self, PartView, Said};
use super::write::SectionEdit;
use super::{Ctx, RunError, RunResult, Summary, Target};
use crate::models::{IterateConfig, Strategy};

pub const WHOLE_PAPER: &str = "paper";

#[derive(Deserialize)]
struct Plan {
    #[serde(default)]
    edits: Vec<SectionEdit>,
}

/// One part to change, its current text, and what to do to it.
struct Job {
    target: Target,
    body: String,
    instruction: String,
}

pub async fn run(ctx: &Ctx, config: &IterateConfig) -> RunResult<Summary> {
    let thesis = ctx.paper.thesis.as_str();
    let head = ctx.head().await?;
    let parts = views(&head.tex);
    let job = |slug: &str, instruction: &str| {
        let (target, body) = parts.iter().find(|(t, _)| t.slug == slug)?;
        Some(Job { target: target.clone(), body: body.clone(), instruction: instruction.to_owned() })
    };

    let jobs: Vec<Job> = if config.target == WHOLE_PAPER {
        ctx.phase("plan", "Deciding what to change").await?;
        let prompt = prompts::plan(thesis, &config.instruction, &paper_block(&head.tex, true));
        let (plan, _): (Plan, usize) = ctx.ask_json(0, prompts::PLAN, &prompt).await?;
        plan.edits.iter().filter_map(|e| job(&e.section, &e.instruction)).collect()
    } else {
        job(&config.target, &config.instruction).into_iter().collect()
    };
    if jobs.is_empty() {
        return Err(RunError::Failed("Nothing in the paper matched the part to change.".into()));
    }

    let label = match config.strategy {
        Strategy::Edit => "Rewriting",
        Strategy::Critique => "Reviewing, then revising",
        Strategy::Debate => "Comparing proposals, then rewriting",
    };
    ctx.phase("revise", label).await?;
    let stored = ctx.store().sources(&ctx.paper.id).await?;
    let sources = prompts::sources(&stored, &[]);
    let n = ctx.agents.len();
    let work = jobs.iter().enumerate().map(|(i, job)| {
        let sources = &sources;
        async move {
            let writer = i % n;
            let view = PartView { slug: &job.target.slug, title: &job.target.title, body: &job.body };
            match config.strategy {
                Strategy::Edit => {
                    let prompt = prompts::edit(thesis, &view, &job.instruction, &[], sources);
                    ctx.write_part(writer, prompts::EDIT, &prompt, &job.target, "Edit").await
                }
                Strategy::Critique => {
                    let prompt = prompts::assess(thesis, &view, &job.instruction, sources);
                    let review = ctx.ask((writer + 1) % n, prompts::REVIEW, Some(&job.target), &prompt).await?;
                    ctx.note("review", review.agent, Some(&job.target.slug), &review.text).await?;
                    let instruction = format!(
                        "{}\n\nA review by {} follows. Fix what it lists under \"Must fix\".\n\n{}",
                        job.instruction,
                        ctx.label(review.agent),
                        review.text
                    );
                    let prompt = prompts::edit(thesis, &view, &instruction, &[], sources);
                    ctx.write_part(writer, prompts::EDIT, &prompt, &job.target, "Revise").await
                }
                Strategy::Debate => {
                    let prompt = prompts::propose(thesis, &view, &job.instruction, sources);
                    let proposals = ctx.ask_all(prompts::PROPOSE, Some(&job.target), |_| Some(prompt.clone())).await?;
                    for p in &proposals {
                        ctx.note("position", p.agent, Some(&job.target.slug), &p.text).await?;
                    }
                    let said: Vec<Said> =
                        proposals.iter().map(|p| Said { by: ctx.label(p.agent), text: &p.text }).collect();
                    let prompt = prompts::edit(thesis, &view, &job.instruction, &said, sources);
                    ctx.write_part(writer, prompts::EDIT, &prompt, &job.target, "Rewrite").await
                }
            }
        }
    });
    try_join_all(work).await?;
    if ctx.head().await?.version.seq == head.version.seq {
        ctx.warn("The models returned the text as it already was, so the paper is unchanged.").await?;
    }
    ctx.finalize(0).await
}

/// Whether `target` names something an iterate run can work on in this source.
pub fn is_valid_target(tex: &str, target: &str) -> bool {
    target == WHOLE_PAPER || doc::part(tex, target).is_some()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn targets_are_the_paper_the_abstract_or_a_section() {
        let sections = [("intro".to_owned(), "Introduction".to_owned())];
        let tex = doc::skeleton(&doc::Skeleton { title: "T", brand: "B", sections: &sections, ai_statement: "" });
        assert!(is_valid_target(&tex, "paper"));
        assert!(is_valid_target(&tex, "abstract"));
        assert!(is_valid_target(&tex, "intro"));
        assert!(!is_valid_target(&tex, "methods"));
    }
}
