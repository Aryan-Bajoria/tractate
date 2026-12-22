//! Getting a model's text into the paper: cleaning it, making sure it
//! compiles, committing it under the model's name, and the final PDF check.

use std::collections::BTreeMap;

use serde_json::json;
use tex::compile::CompileError;
use tex::{cite, doc};

use super::prompts::{self, PartView, REPAIR, Task};
use super::{Ctx, RunError, RunResult, Summary, Target};
use crate::models::VersionFull;
use crate::store::{Commit, SYSTEM};

const MAX_REPAIRS: usize = 2;

/// How far to go when the assembled paper does not compile.
#[derive(Clone, Copy, PartialEq)]
enum Fix {
    /// Ask a model to correct the parts the errors point at.
    Repair,
    /// Reduce those parts to plain text.
    Flatten,
    /// Reduce every part to plain text.
    FlattenAll,
}

/// Every part of the paper with its current text.
pub fn views(tex: &str) -> Vec<(Target, String)> {
    doc::outline(tex).into_iter().map(|p| (Target { slug: p.slug, title: p.title }, tex[p.body].to_owned())).collect()
}

/// The `<paper>` block for a prompt. The abstract is left out unless `with_abstract`.
pub fn paper_block(tex: &str, with_abstract: bool) -> String {
    let parts = views(tex);
    let shown: Vec<PartView> = parts
        .iter()
        .filter(|(t, _)| with_abstract || t.slug != doc::ABSTRACT)
        .map(|(t, body)| PartView { slug: &t.slug, title: &t.title, body })
        .collect();
    prompts::paper(&shown)
}

/// Compile errors grouped by the part they fall in, with lines counted from the part's start.
fn locate(tex: &str, errors: &[CompileError]) -> BTreeMap<String, Vec<String>> {
    let parts = doc::outline(tex);
    let mut located: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for error in errors {
        let Some(line) = error.line.map(|l| l as usize) else { continue };
        let part =
            parts.iter().find(|p| (doc::line_of(tex, p.body.start)..=doc::line_of(tex, p.body.end)).contains(&line));
        if let Some(p) = part {
            let relative = line - doc::line_of(tex, p.body.start) + 1;
            located.entry(p.slug.clone()).or_default().push(format!("line {relative}: {}", error.message));
        }
    }
    located
}

fn describe(e: &CompileError) -> String {
    match e.line {
        Some(line) => format!("line {line}: {}", e.message),
        None => e.message.clone(),
    }
}

impl Ctx {
    pub async fn head(&self) -> RunResult<VersionFull> {
        Ok(self.store().head(&self.paper.id).await?)
    }

    /// Commits a change to the whole source and announces the new version.
    pub async fn commit<F>(&self, author: i64, message: &str, change: F) -> RunResult<()>
    where
        F: Fn(&VersionFull) -> Option<(String, String)>,
    {
        let kind = if author == SYSTEM { "template" } else { "agent" };
        let commit = Commit { author, kind, message, run_id: Some(&self.run.id) };
        if let Some(v) = self.store().edit(&self.paper.id, commit, change).await? {
            self.emit("version.committed", Some(author), json!({ "seq": v.version.seq, "message": message })).await?;
        }
        Ok(())
    }

    /// Replaces one part's text, leaving every other part as its author wrote it.
    pub async fn commit_part(&self, author: i64, target: &Target, body: &str, verb: &str) -> RunResult<()> {
        let message = format!("{verb}: {}", target.title);
        self.commit(author, &message, |head| {
            doc::replace_body(&head.tex, &target.slug, body).map(|tex| (tex, head.bib.clone()))
        })
        .await
    }

    /// A model's reply as a section body: no wrapper, and no citation of anything outside the bibliography.
    async fn clean(&self, raw: &str, head: &VersionFull, target: &Target) -> RunResult<String> {
        let (body, dropped) = cite::strip_unknown(&doc::clean_fragment(raw), &cite::bib_keys(&head.bib));
        if !dropped.is_empty() {
            let message = format!(
                "Removed {} citation(s) from {} that matched no retrieved source: {}.",
                dropped.len(),
                target.title,
                dropped.join(", ")
            );
            self.warn(message).await?;
        }
        Ok(body)
    }

    /// Turns a reply into text that compiles. The model gets chances to repair its own LaTeX; if it cannot,
    /// the text is kept and the markup is dropped. Returns the text and the model that last wrote it, which
    /// is another one if the first stopped answering.
    pub async fn gate(&self, agent: usize, target: &Target, raw: &str) -> RunResult<(usize, String)> {
        let mut writer = agent;
        let head = self.head().await?;
        let preamble = doc::preamble(&head.tex);
        let mut body = self.clean(raw, &head, target).await?;
        for attempt in 0..=MAX_REPAIRS {
            if body.trim().is_empty() {
                return Err(RunError::Failed(format!("{} returned no text for {}.", self.label(writer), target.title)));
            }
            let mut problems = doc::lint(&body);
            if problems.is_empty() {
                problems = self.app.compiler.check_body(preamble, &body).await.iter().map(describe).collect();
            }
            if problems.is_empty() {
                return Ok((writer, body));
            }
            if attempt == MAX_REPAIRS {
                break;
            }
            let view = PartView { slug: &target.slug, title: &target.title, body: &body };
            let reply = self.ask(writer, REPAIR, Some(target), &prompts::repair(&view, &problems)).await?;
            writer = reply.agent;
            body = self.clean(&reply.text, &head, target).await?;
        }
        self.warn(format!("{} was reduced to plain text because its LaTeX would not compile.", target.title)).await?;
        Ok((writer, doc::flatten(&body)))
    }

    /// Asks for a part, checks it and commits it. Returns the model that wrote it.
    pub async fn write_part(
        &self,
        agent: usize,
        task: Task,
        prompt: &str,
        target: &Target,
        verb: &str,
    ) -> RunResult<usize> {
        let mut failure = RunError::Cancelled;
        // A model that answers with nothing usable gets one substitute.
        for k in 0..self.agents.len().min(2) {
            let reply = self.ask((agent + k) % self.agents.len(), task, Some(target), prompt).await?;
            match self.gate(reply.agent, target, &reply.text).await {
                Ok((writer, body)) => {
                    self.commit_part(self.author(writer), target, &body, verb).await?;
                    return Ok(writer);
                }
                Err(RunError::Cancelled) => return Err(RunError::Cancelled),
                Err(e) => failure = e,
            }
        }
        Err(failure)
    }

    /// States in the paper itself that models wrote it, and which. Called as soon as the paper holds model
    /// text and again at the end, so a run that stops early still leaves a labelled paper.
    pub async fn label_as_ai_generated(&self) -> RunResult<()> {
        let authors = self.store().authors(&self.paper.id).await?;
        let models: Vec<&str> = authors.iter().filter(|a| a.kind == "agent").map(|a| a.label.as_str()).collect();
        let sources = self.store().sources(&self.paper.id).await?.len();
        let references = if sources == 0 {
            "No literature search results were available, so the paper cites no sources.".to_owned()
        } else {
            format!(
                "Its references are records retrieved from scholarly indexes ({sources} were made available to the \
                 models); what the models say about a source rests on its abstract, not its full text."
            )
        };
        let statement = format!(
            "This paper was generated by AI models ({}) working together in {}, from a thesis supplied by a person. \
             The models planned, drafted, reviewed and revised the text. {references} No person has verified the \
             paper's claims: check them against the cited sources before relying on it.",
            models.join(", "),
            self.app.cfg.brand
        );
        self.commit(SYSTEM, "AI-generation statement", |head| {
            Some((doc::set_ai_statement(&head.tex, &statement), head.bib.clone()))
        })
        .await
    }

    async fn compile(&self) -> RunResult<(VersionFull, bool, Vec<CompileError>)> {
        self.check_cancelled()?;
        let head = self.head().await?;
        let out = self.app.compiler.compile(&head.tex, &head.bib).await;
        let ok = out.pdf.is_some();
        self.emit("compile.completed", None, json!({ "ok": ok, "errors": out.errors.len() })).await?;
        Ok((head, ok, out.errors))
    }

    /// Labels the paper, makes sure it compiles to PDF, and marks the result final.
    pub async fn finalize(&self, fixer: usize) -> RunResult<Summary> {
        self.phase("finalize", "Compiling the PDF").await?;
        self.label_as_ai_generated().await?;
        if let Some(problem) = self.app.compiler.problem() {
            self.warn(format!("The PDF could not be built or checked. {problem}")).await?;
            return self.summarize().await;
        }
        for step in [Fix::Repair, Fix::Repair, Fix::Flatten, Fix::FlattenAll] {
            let (head, ok, errors) = self.compile().await?;
            if ok {
                return self.summarize().await;
            }
            let located = locate(&head.tex, &errors);
            let parts = views(&head.tex);
            if step == Fix::Repair && !located.is_empty() {
                let repairs =
                    parts.iter().filter_map(|(target, body)| Some((target, body, located.get(&target.slug)?)));
                let repairs = repairs.map(|(target, body, errors)| async move {
                    let view = PartView { slug: &target.slug, title: &target.title, body };
                    self.write_part(fixer, REPAIR, &prompts::repair(&view, errors), target, "Fix").await
                });
                futures::future::try_join_all(repairs).await?;
            } else {
                let everything = step == Fix::FlattenAll || located.is_empty();
                self.warn("Some parts were reduced to plain text so that the paper compiles.").await?;
                self.commit(SYSTEM, "Simplify parts that would not compile", |head| {
                    let tex = views(&head.tex)
                        .iter()
                        .filter(|(target, _)| everything || located.contains_key(&target.slug))
                        .try_fold(head.tex.clone(), |tex, (target, body)| {
                            doc::replace_body(&tex, &target.slug, &doc::flatten(body))
                        })?;
                    Some((tex, head.bib.clone()))
                })
                .await?;
            }
        }
        let (_, ok, errors) = self.compile().await?;
        if !ok {
            let first = errors.first().map(describe).unwrap_or_else(|| "no error was reported".to_owned());
            return Err(RunError::Failed(format!("The paper could not be compiled to PDF: {first}")));
        }
        self.summarize().await
    }

    async fn summarize(&self) -> RunResult<Summary> {
        let head = self.head().await?;
        self.store().mark_final(&self.paper.id, head.version.seq).await?;
        let versions: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM versions WHERE paper_id = ? AND run_id = ?")
            .bind(&self.paper.id)
            .bind(&self.run.id)
            .fetch_one(&self.store().db)
            .await
            .map_err(crate::error::AppError::from)?;
        Ok(Summary {
            seq: head.version.seq,
            words: head.version.words,
            citations: cite::cited_keys(&head.tex).len(),
            versions,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample() -> String {
        let sections = [("intro".to_owned(), "Introduction".to_owned()), ("method".to_owned(), "Method".to_owned())];
        let tex = doc::skeleton(&doc::Skeleton { title: "T", brand: "B", sections: &sections, ai_statement: "" });
        let tex = doc::replace_body(&tex, "intro", "First line.\n\nSecond \\bad line.").unwrap();
        doc::replace_body(&tex, "method", "Only line.").unwrap()
    }

    #[test]
    fn errors_are_grouped_by_part_with_relative_lines() {
        let tex = sample();
        let line_of = |needle: &str| doc::line_of(&tex, tex.find(needle).unwrap()) as u32;
        let errors = [
            CompileError { line: Some(line_of("Second")), message: "Undefined control sequence.".into() },
            CompileError { line: Some(line_of("Only line")), message: "Oops.".into() },
            CompileError { line: Some(2), message: "In the preamble.".into() },
            CompileError { line: None, message: "Emergency stop.".into() },
        ];
        let located = locate(&tex, &errors);
        assert_eq!(located.len(), 2);
        assert_eq!(located["intro"], vec!["line 3: Undefined control sequence."]);
        assert_eq!(located["method"], vec!["line 1: Oops."]);
    }

    #[test]
    fn paper_block_shows_sections_and_optionally_the_abstract() {
        let tex = sample();
        let without = paper_block(&tex, false);
        assert!(without.contains("<section slug=\"intro\" title=\"Introduction\">\nFirst line."));
        assert!(!without.contains("slug=\"abstract\""));
        assert!(paper_block(&tex, true).contains("slug=\"abstract\""));
        assert_eq!(views(&tex).len(), 3);
    }
}
