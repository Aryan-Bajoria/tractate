//! An offline stand-in for a model. It answers every task in the right
//! format with text that says plainly it is a placeholder, so the whole flow
//! can be tried without a provider account.

use std::time::Duration;

use async_trait::async_trait;
use llm::{ChatRequest, ChatResponse, LlmError, Provider, Usage};
use serde_json::json;

use super::prompts::TASK_HEADER;

pub const MODELS: [&str; 3] = ["demo-a", "demo-b", "demo-c"];
const WORDS_PER_PARAGRAPH: usize = 70;
const MAX_PARAGRAPHS: usize = 6;
const MAX_HEADLINE_WORDS: usize = 20;
const HEADLINE_WORDS: usize = 12;

pub struct Demo {
    pub delay: Duration,
}

#[async_trait]
impl Provider for Demo {
    async fn chat(&self, model: &str, req: &ChatRequest) -> Result<ChatResponse, LlmError> {
        tokio::time::sleep(self.delay).await;
        reply(model, req)
    }

    async fn list_models(&self) -> Result<Vec<String>, LlmError> {
        Ok(MODELS.iter().map(|m| (*m).to_owned()).collect())
    }
}

/// The placeholder answer to one of this app's task prompts.
pub fn reply(model: &str, req: &ChatRequest) -> Result<ChatResponse, LlmError> {
    let task = req
        .user
        .strip_prefix(TASK_HEADER)
        .and_then(|rest| rest.lines().next())
        .ok_or_else(|| LlmError::BadRequest("the demo provider only answers this app's own tasks".into()))?;
    let text = answer(model, task.trim(), &req.user);
    let usage = Usage { input_tokens: tokens(&req.system) + tokens(&req.user), output_tokens: tokens(&text) };
    Ok(ChatResponse {
        thinking: Some(format!("Placeholder reasoning from {model} for the {task} step.")),
        text,
        usage,
        truncated: false,
    })
}

fn tokens(text: &str) -> u64 {
    text.len().div_ceil(4) as u64
}

/// The text between `<name>` and `</name>`, trimmed.
fn tagged<'a>(prompt: &'a str, name: &str) -> Option<&'a str> {
    let open = format!("<{name}>");
    let start = prompt.find(&open)? + open.len();
    let end = prompt[start..].find(&format!("</{name}>"))?;
    Some(prompt[start..start + end].trim())
}

/// Keys of the `[key] ...` lines in the sources block; starred ones only when `starred`.
fn source_keys(prompt: &str, starred: bool) -> Vec<String> {
    tagged(prompt, "sources")
        .unwrap_or("")
        .lines()
        .filter_map(|line| {
            let (key, rest) = line.strip_prefix('[')?.split_once(']')?;
            (!starred || rest.trim_start().starts_with('*')).then(|| key.to_owned())
        })
        .collect()
}

/// The slug of the first section shown in `<paper>`, the abstract aside.
fn first_section(prompt: &str) -> Option<&str> {
    prompt
        .split("<section slug=\"")
        .skip(1)
        .filter_map(|rest| rest.split('"').next())
        .find(|slug| *slug != tex::doc::ABSTRACT)
}

/// The thesis as a title: whole when short, otherwise cut with a visible ellipsis.
fn headline(thesis: &str) -> String {
    let words: Vec<&str> = thesis.split_whitespace().collect();
    let (shown, cut) =
        if words.len() > MAX_HEADLINE_WORDS { (&words[..HEADLINE_WORDS], "…") } else { (&words[..], "") };
    shown.join(" ").trim_end_matches(['.', ',', ';', ':']).to_owned() + cut
}

fn answer(model: &str, task: &str, prompt: &str) -> String {
    let thesis = tagged(prompt, "thesis").unwrap_or("the thesis");
    let topic = headline(thesis);
    match task {
        "position" => format!(
            "## Reading\n{model} (demo placeholder) reads the thesis as: {topic}.\n\n## Strongest case\n1. A placeholder \
             claim a real model would develop.\n2. A second placeholder claim.\n\n## Objections\n- A placeholder \
             objection.\n\n## Scope\nA short paper on the thesis.\n\n## Search queries\n- {topic}\n- {topic} evidence\n- {topic} critique"
        ),
        "critique" | "outline_review" | "propose" => format!(
            "- {model} (demo placeholder): the plan should state its main claim earlier.\n- It should answer the \
             strongest objection directly.\n- A real model would give reasons specific to: {topic}."
        ),
        "review" => format!(
            "## Must fix\n1. {model} (demo placeholder): the opening claim needs a citation or a hedge.\n\n## Should \
             improve\n- Tighten the second paragraph.\n\n## Keep\n- The overall structure."
        ),
        "brief" => json!({
            "title": topic,
            "brief": format!(
                "## Thesis as argued\n{thesis}\n\n## Line of argument\n1. Placeholder claim one.\n2. Placeholder claim \
                 two.\n\n## Objections the paper must answer\n- A placeholder objection.\n\n## Scope and limits\nDemo \
                 output only.\n\n## How the disagreements were settled\nThe demo models do not really disagree."
            ),
            "queries": [topic, format!("{topic} review"), format!("{topic} evidence")],
        })
        .to_string(),
        "screen" => json!({
            "keep": source_keys(prompt, false)
                .into_iter()
                .map(|key| json!({ "key": key, "finding": "Kept by the demo provider without being read (title only)" }))
                .collect::<Vec<_>>(),
        })
        .to_string(),
        "outline" => outline(&topic, prompt),
        "editorial" => json!({
            "memo": format!("{model} (demo placeholder): the sections follow the outline; one opening needs tightening."),
            "title": topic,
            "edits": first_section(prompt)
                .map(|slug| json!([{ "section": slug, "instruction": "Tighten the opening paragraph." }]))
                .unwrap_or_else(|| json!([])),
        })
        .to_string(),
        "plan" => json!({
            "edits": first_section(prompt)
                .map(|slug| json!([{ "section": slug, "instruction": tagged(prompt, "instruction").unwrap_or("Revise.") }]))
                .unwrap_or_else(|| json!([])),
        })
        .to_string(),
        "abstract" => format!(
            "This abstract is placeholder text from the offline demo provider ({model}). It stands in for a summary of \
             the paper's question, argument, evidence and conclusion on the thesis: {}. Connect a real model to get a \
             real abstract.",
            tex::unicode::escape_text(&topic)
        ),
        _ => body(model, task, prompt, &topic),
    }
}

fn outline(topic: &str, prompt: &str) -> String {
    let keys = source_keys(prompt, false);
    let words: u32 = tagged(prompt, "target_words").and_then(|w| w.parse().ok()).unwrap_or(1200);
    let titles = ["Introduction", "Background", "Argument", "Objections and Limits", "Conclusion"];
    let sections: Vec<_> = titles
        .iter()
        .enumerate()
        .map(|(i, title)| {
            let assigned: Vec<&String> = keys.iter().skip(i).step_by(titles.len()).collect();
            json!({
                "title": title,
                "goal": format!("Placeholder goal for the {title} section."),
                "points": ["A placeholder point.", "Another placeholder point."],
                "sources": assigned,
                "words": words / titles.len() as u32,
            })
        })
        .collect();
    json!({ "title": topic, "sections": sections }).to_string()
}

/// Section prose: paragraphs that cite the sources offered, where there are any.
fn body(model: &str, task: &str, prompt: &str, topic: &str) -> String {
    let title = tagged(prompt, "section_title").unwrap_or("this section");
    let words: usize = tagged(prompt, "target_words").and_then(|w| w.parse().ok()).unwrap_or(2 * WORDS_PER_PARAGRAPH);
    let mut keys = source_keys(prompt, true);
    if keys.is_empty() {
        keys = source_keys(prompt, false);
    }
    let verb = match task {
        "revise" => "revised",
        "edit" => "edited",
        "repair" => "repaired",
        _ => "drafted",
    };
    let (title, topic) = (tex::unicode::escape_text(title), tex::unicode::escape_text(topic));
    // An edit echoes what was asked for, so that trying the demo shows the paper changing.
    let asked = tagged(prompt, "instruction").filter(|_| task == "edit").and_then(|i| i.lines().next()).map(|line| {
        let line: String = line.chars().take(160).collect();
        format!("The change asked for was: ``{}''\n\n", tex::unicode::escape_text(line.trim()))
    });
    let paragraphs = (0..words.div_ceil(WORDS_PER_PARAGRAPH).clamp(1, MAX_PARAGRAPHS))
        .map(|i| {
            let cite = match keys.get(i % keys.len().max(1)) {
                Some(key) => {
                    format!(" Earlier work is cited here to show how references are rendered \\citep{{{key}}}.")
                }
                None => String::new(),
            };
            format!(
                "Paragraph {} of the {title} section, {verb} by the offline demo provider ({model}). This is \
                 placeholder text. It stands in for the argument a real model would make about the thesis, \
                 ``{topic}'', and it makes no claims of its own.{cite} Connect a model provider in Settings to \
                 replace this text with a real draft.",
                i + 1
            )
        })
        .collect::<Vec<_>>()
        .join("\n\n");
    asked.unwrap_or_default() + &paragraphs
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::swarm::prompts;

    async fn ask(prompt: String) -> String {
        let req = ChatRequest { system: "s".into(), user: prompt, max_tokens: 100, effort: llm::Effort::Default };
        let reply = Demo { delay: Duration::ZERO }.chat("demo-a", &req).await.unwrap();
        assert!(reply.usage.output_tokens > 0 && reply.thinking.is_some());
        reply.text
    }

    const SOURCES: &str =
        "<sources>\n[lee2020] * Lee (2020). A. J.\n    Shows: x\n[kim2019] Kim (2019). B. J.\n</sources>";

    #[tokio::test]
    async fn json_tasks_return_the_shapes_the_pipeline_parses() {
        let brief: serde_json::Value =
            serde_json::from_str(&ask(prompts::brief("Trees store carbon.", &[], &[])).await).unwrap();
        assert_eq!(brief["title"], "Trees store carbon");
        assert_eq!(brief["queries"].as_array().unwrap().len(), 3);

        let outline: serde_json::Value =
            serde_json::from_str(&ask(prompts::outline("T", "B", SOURCES, 1000)).await).unwrap();
        let sections = outline["sections"].as_array().unwrap();
        assert_eq!(sections.len(), 5);
        assert_eq!(sections[0]["sources"], json!(["lee2020"]));
        assert_eq!(sections[0]["words"], 200);

        let paper = "<paper>\n<section slug=\"abstract\" title=\"Abstract\">\n</section>\n<section slug=\"intro\" title=\"Intro\">\nx\n</section>\n</paper>";
        let plan: serde_json::Value =
            serde_json::from_str(&ask(prompts::plan("T", "Shorten it", paper)).await).unwrap();
        assert_eq!(plan["edits"][0], json!({ "section": "intro", "instruction": "Shorten it" }));
        let editorial: serde_json::Value =
            serde_json::from_str(&ask(prompts::editorial("T", "B", paper, "")).await).unwrap();
        assert_eq!(editorial["edits"][0]["section"], "intro");
    }

    #[tokio::test]
    async fn drafts_are_labelled_placeholders_that_cite_only_offered_keys() {
        let brief = prompts::SectionBrief {
            thesis: "50% of R&D is wasted",
            brief: "B",
            outline: "O",
            title: "Costs & Benefits",
            plan: "P",
            sources: SOURCES,
            words: 150,
        };
        let text = ask(prompts::draft(&brief)).await;
        assert_eq!(text.split("\n\n").count(), 3);
        assert!(text.contains("placeholder") && text.contains(r"Costs \& Benefits") && text.contains(r"50\% of R\&D"));
        assert_eq!(tex::cite::cited_keys(&text), vec!["lee2020"], "starred sources are preferred");
        assert!(tex::doc::lint(&text).is_empty());
    }

    #[tokio::test]
    async fn refuses_prompts_that_are_not_tasks() {
        let req =
            ChatRequest { system: String::new(), user: "Hello".into(), max_tokens: 1, effort: llm::Effort::Default };
        assert!(matches!(Demo { delay: Duration::ZERO }.chat("demo-a", &req).await, Err(LlmError::BadRequest(_))));
    }
}
