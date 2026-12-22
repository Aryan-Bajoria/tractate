//! The swarm: a worker that takes queued runs and drives several models
//! through a shared process, recording everything they think and write.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use llm::{ChatRequest, ChatResponse, Effort, Provider, ProviderConfig};
use serde::de::DeserializeOwned;
use serde_json::{Value, json};
use tokio::sync::{Notify, Semaphore, SemaphorePermit};
use tokio_util::sync::CancellationToken;

use crate::db::new_id;
use crate::error::AppError;
use crate::models::{PaperSummary, ProviderKind, Run, RunRequest, RunStatus};
use crate::state::AppState;
use crate::store::Store;
use prompts::Task;

pub mod demo;
mod iterate;
pub use iterate::is_valid_target;
mod parts;
pub mod prompts;
mod write;

const MAX_OUTPUT_TOKENS: u32 = 32_000;
const RETRY_PAUSE: Duration = Duration::from_secs(5);
const HEARTBEAT: Duration = Duration::from_secs(3);
const STALE_AFTER: chrono::Duration = chrono::Duration::seconds(90);
const EXCERPT_CHARS: usize = 240;
const THINKING_CHARS: usize = 20_000;

#[derive(Debug)]
pub enum RunError {
    Cancelled,
    /// A message fit to show the person who started the run.
    Failed(String),
}

impl From<AppError> for RunError {
    fn from(e: AppError) -> Self {
        if let AppError::Internal(inner) = &e {
            tracing::error!("run failed on an internal error: {inner:#}");
        }
        Self::Failed(e.to_string())
    }
}

pub type RunResult<T> = Result<T, RunError>;

/// What a finished run produced.
#[derive(Debug, Clone, Copy)]
pub struct Summary {
    pub seq: i64,
    pub words: i64,
    pub citations: usize,
    pub versions: i64,
}

/// State shared by every run in this process.
#[derive(Default)]
pub struct Hub {
    /// One limit per provider, shared by all runs, so an account's rate limit is respected.
    limits: Mutex<HashMap<String, Arc<Semaphore>>>,
    wake: Notify,
}

impl Hub {
    /// Tells the worker that a run was queued.
    pub fn wake(&self) {
        self.wake.notify_one();
    }

    fn limit(&self, provider_id: &str, max: usize) -> Arc<Semaphore> {
        let mut limits = self.limits.lock().expect("provider limits");
        limits.entry(provider_id.to_owned()).or_insert_with(|| Arc::new(Semaphore::new(max.max(1)))).clone()
    }
}

/// One model taking part in a run.
pub struct Agent {
    /// Index of this model in the paper's author list.
    pub author: i64,
    pub label: String,
    model: String,
    effort: Effort,
    provider: Arc<dyn Provider>,
    limit: Arc<Semaphore>,
    system: String,
}

/// A model's answer, and which model gave it (another may have stepped in).
pub struct Reply {
    pub text: String,
    pub agent: usize,
}

/// The part of the paper a task concerns, for the activity log.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Target {
    pub slug: String,
    pub title: String,
}

pub struct Ctx {
    pub app: AppState,
    pub run: Run,
    pub paper: PaperSummary,
    pub agents: Vec<Agent>,
    cancel: CancellationToken,
    /// Caps the model calls this run makes at once.
    slots: Semaphore,
    phase: Mutex<Option<&'static str>>,
}

/// Runs queued work until the process exits.
pub async fn work(app: AppState) {
    let worker = new_id();
    let slots = Arc::new(Semaphore::new(app.cfg.max_parallel_runs.max(1)));
    let mut reap = tokio::time::interval(Duration::from_secs(30));
    loop {
        tokio::select! {
            _ = app.hub.wake.notified() => {}
            _ = tokio::time::sleep(Duration::from_secs(1)) => {}
            _ = reap.tick() => {
                if let Err(e) = app.store.reap_stale(STALE_AFTER).await {
                    tracing::warn!("could not check for stalled runs: {e}");
                }
            }
        }
        while let Ok(slot) = slots.clone().try_acquire_owned() {
            match app.store.claim(&worker).await {
                Ok(Some(run)) => {
                    let app = app.clone();
                    tokio::spawn(async move {
                        execute(app, run).await;
                        drop(slot);
                    });
                }
                Ok(None) => break,
                Err(e) => {
                    tracing::warn!("could not claim a run: {e}");
                    break;
                }
            }
        }
    }
}

/// Runs one claimed run to its end and records how it ended.
async fn execute(app: AppState, run: Run) {
    let cancel = CancellationToken::new();
    let beat = tokio::spawn({
        let (store, run_id, cancel) = (app.store.clone(), run.id.clone(), cancel.clone());
        async move {
            loop {
                tokio::time::sleep(HEARTBEAT).await;
                if matches!(store.heartbeat(&run_id).await, Ok(true)) {
                    cancel.cancel();
                }
            }
        }
    });
    // In its own task, so a panic in the pipeline still ends the run cleanly.
    let outcome = tokio::spawn(pipeline(app.clone(), run.clone(), cancel)).await;
    beat.abort();
    let (status, error, data) = match outcome {
        Ok(Ok(s)) => (
            RunStatus::Succeeded,
            None,
            json!({ "seq": s.seq, "words": s.words, "citations": s.citations, "versions": s.versions }),
        ),
        Ok(Err(RunError::Cancelled)) => (RunStatus::Cancelled, None, json!({})),
        Ok(Err(RunError::Failed(message))) => (RunStatus::Failed, Some(message), Value::Null),
        Err(e) => {
            tracing::error!("run {} stopped abnormally: {e}", run.id);
            (RunStatus::Failed, Some("The run stopped because of an internal error.".to_owned()), Value::Null)
        }
    };
    let data = if data.is_null() { json!({ "error": error }) } else { data };
    if let Err(e) = app.store.finish(&run, status, error.as_deref(), data).await {
        tracing::error!("could not record the end of run {}: {e}", run.id);
    }
}

async fn pipeline(app: AppState, run: Run, cancel: CancellationToken) -> RunResult<Summary> {
    let request: RunRequest = serde_json::from_value(run.config.clone())
        .map_err(|e| RunError::Failed(format!("The run's settings could not be read: {e}")))?;
    let owner: (String,) = sqlx::query_as("SELECT user_id FROM papers WHERE id = ?")
        .bind(&run.paper_id)
        .fetch_one(&app.store.db)
        .await
        .map_err(AppError::from)?;
    let paper = app.store.paper(&owner.0, &run.paper_id).await?;
    let agents = load_agents(&app, &paper, &owner.0, request.models()).await?;
    let ctx = Ctx {
        slots: Semaphore::new(app.cfg.max_parallel_agents.max(1)),
        phase: Mutex::new(None),
        app,
        run,
        paper,
        agents,
        cancel,
    };
    let labels: Vec<&str> = ctx.agents.iter().map(|a| a.label.as_str()).collect();
    ctx.emit("run.started", None, json!({ "kind": request.kind(), "models": labels })).await?;
    let summary = match &request {
        RunRequest::Write(config) => write::run(&ctx, config).await?,
        RunRequest::Iterate(config) => iterate::run(&ctx, config).await?,
    };
    ctx.end_phase().await?;
    Ok(summary)
}

/// model, label, effort, provider id, provider kind, base URL, sealed key, concurrency limit
type ModelRow = (String, String, String, String, String, String, Option<Vec<u8>>, i64);

/// Builds a client for each selected model and registers it as an author of the paper.
async fn load_agents(
    app: &AppState,
    paper: &PaperSummary,
    user_id: &str,
    model_ids: &[String],
) -> RunResult<Vec<Agent>> {
    let mut agents: Vec<Agent> = Vec::new();
    for model_id in model_ids {
        let row: Option<ModelRow> = sqlx::query_as(
            "SELECT m.model, m.label, m.effort, p.id, p.kind, p.base_url, p.api_key, p.max_concurrency
             FROM models m JOIN providers p ON p.id = m.provider_id
             WHERE m.id = ? AND p.user_id = ? AND m.enabled = 1",
        )
        .bind(model_id)
        .bind(user_id)
        .fetch_optional(&app.store.db)
        .await
        .map_err(AppError::from)?;
        let (model, label, effort, provider_id, kind, base_url, sealed_key, max_concurrency) =
            row.ok_or_else(|| RunError::Failed("A selected model has been removed or turned off.".into()))?;
        if agents.iter().any(|a| a.label == label) {
            continue;
        }
        let unusable = |why: String| RunError::Failed(format!("{label} cannot be used: {why}"));
        let provider: Arc<dyn Provider> = match ProviderKind::parse(&kind) {
            Some(ProviderKind::Demo) if app.cfg.demo_provider => Arc::new(demo::Demo { delay: app.cfg.demo_delay }),
            Some(ProviderKind::Demo) => return Err(unusable("the demo provider is turned off on this server".into())),
            Some(kind) => {
                let api_key = match sealed_key {
                    Some(sealed) => {
                        Some(app.crypto.open(&sealed).ok_or_else(|| unusable("its API key could not be read".into()))?)
                    }
                    None => None,
                };
                llm::build(&ProviderConfig {
                    kind: if kind == ProviderKind::Anthropic { llm::Kind::Anthropic } else { llm::Kind::OpenAi },
                    base_url,
                    api_key,
                    allow_private_hosts: app.cfg.allow_private_hosts,
                    timeout: app.cfg.llm_timeout,
                })
                .map_err(|e| unusable(e.to_string()))?
            }
            None => return Err(unusable("its provider type is unknown".into())),
        };
        agents.push(Agent {
            author: app.store.ensure_author(&paper.id, "agent", &label, Some(&model)).await?,
            effort: serde_json::from_value(Value::String(effort)).unwrap_or_default(),
            limit: app.hub.limit(&provider_id, max_concurrency.max(1) as usize),
            system: String::new(),
            label,
            model,
            provider,
        });
    }
    if agents.is_empty() {
        return Err(RunError::Failed("Choose at least one model for the run.".into()));
    }
    let labels: Vec<String> = agents.iter().map(|a| a.label.clone()).collect();
    for (i, agent) in agents.iter_mut().enumerate() {
        let others: Vec<&str> = labels.iter().enumerate().filter(|(k, _)| *k != i).map(|(_, l)| l.as_str()).collect();
        agent.system = prompts::system(&agent.label, &others, &app.cfg.brand);
    }
    Ok(agents)
}

/// The JSON object in a model's reply, which may be fenced or wrapped in prose.
fn parse_json<T: DeserializeOwned>(text: &str) -> Result<T, String> {
    let (start, end) = (text.find('{'), text.rfind('}'));
    let object = match (start, end) {
        (Some(start), Some(end)) if start < end => &text[start..=end],
        _ => return Err("no JSON object in the reply".into()),
    };
    serde_json::from_str(object).map_err(|e| e.to_string())
}

fn excerpt(text: &str, max_chars: usize) -> String {
    let flat = text.split_whitespace().collect::<Vec<_>>().join(" ");
    match flat.char_indices().nth(max_chars) {
        Some((end, _)) => format!("{}…", &flat[..end]),
        None => flat,
    }
}

impl Ctx {
    pub fn store(&self) -> &Store {
        &self.app.store
    }

    pub fn author(&self, agent: usize) -> i64 {
        self.agents[agent].author
    }

    pub fn label(&self, agent: usize) -> &str {
        &self.agents[agent].label
    }

    pub fn check_cancelled(&self) -> RunResult<()> {
        if self.cancel.is_cancelled() { Err(RunError::Cancelled) } else { Ok(()) }
    }

    pub async fn emit(&self, kind: &str, author: Option<i64>, data: Value) -> RunResult<()> {
        self.store().emit(&self.paper.id, &self.run.id, kind, author, data).await?;
        Ok(())
    }

    pub async fn warn(&self, message: impl Into<String>) -> RunResult<()> {
        self.emit("warning", None, json!({ "message": message.into() })).await
    }

    /// Closes the current phase, if any, and opens the next one.
    pub async fn phase(&self, phase: &'static str, label: &str) -> RunResult<()> {
        self.check_cancelled()?;
        self.end_phase().await?;
        *self.phase.lock().expect("phase") = Some(phase);
        self.store().set_phase(&self.run.id, phase).await?;
        self.emit("phase.started", None, json!({ "phase": phase, "label": label })).await
    }

    async fn end_phase(&self) -> RunResult<()> {
        let ended = self.phase.lock().expect("phase").take();
        match ended {
            Some(phase) => self.emit("phase.completed", None, json!({ "phase": phase })).await,
            None => Ok(()),
        }
    }

    /// Posts to the shared blackboard, where every model and the person can read it.
    pub async fn note(&self, kind: &str, agent: usize, section: Option<&str>, content: &str) -> RunResult<()> {
        let author = self.author(agent);
        let id = self.store().add_note(&self.paper.id, &self.run.id, kind, author, section, content).await?;
        let data =
            json!({ "note_id": id, "kind": kind, "section": section, "excerpt": excerpt(content, EXCERPT_CHARS) });
        self.emit("note.added", Some(author), data).await
    }

    async fn acquire<'a>(&self, semaphore: &'a Semaphore) -> RunResult<SemaphorePermit<'a>> {
        tokio::select! {
            _ = self.cancel.cancelled() => Err(RunError::Cancelled),
            permit = semaphore.acquire() => permit.map_err(|_| RunError::Cancelled),
        }
    }

    async fn pause(&self, time: Duration) -> RunResult<()> {
        tokio::select! {
            _ = self.cancel.cancelled() => Err(RunError::Cancelled),
            _ = tokio::time::sleep(time) => Ok(()),
        }
    }

    /// One model call, with a retry for passing faults and a longer limit if the answer was cut off.
    async fn call(&self, agent: &Agent, task: Task, prompt: &str) -> RunResult<ChatResponse> {
        let _run_slot = self.acquire(&self.slots).await?;
        let _provider_slot = self.acquire(&agent.limit).await?;
        let mut max_tokens = task.max_tokens;
        let (mut retried, mut extended) = (false, false);
        loop {
            let request =
                ChatRequest { system: agent.system.clone(), user: prompt.to_owned(), max_tokens, effort: agent.effort };
            let outcome = tokio::select! {
                _ = self.cancel.cancelled() => return Err(RunError::Cancelled),
                outcome = agent.provider.chat(&agent.model, &request) => outcome,
            };
            match outcome {
                Ok(response) => {
                    self.store().add_usage(&self.run.id, response.usage).await?;
                    if response.truncated && !extended {
                        extended = true;
                        max_tokens = (max_tokens * 2).min(MAX_OUTPUT_TOKENS);
                        continue;
                    }
                    return Ok(response);
                }
                Err(e) if e.is_retryable() && !retried => {
                    retried = true;
                    self.pause(RETRY_PAUSE).await?;
                }
                Err(e) => return Err(RunError::Failed(e.to_string())),
            }
        }
    }

    /// Asks one model. If it fails and `failover` is set, the other models are tried in turn.
    async fn ask_from(
        &self,
        first: usize,
        task: Task,
        target: Option<&Target>,
        prompt: &str,
        failover: bool,
    ) -> RunResult<Reply> {
        let n = self.agents.len();
        let tries = if failover { n } else { 1 };
        let about = |mut data: Value| {
            data["task"] = json!(task.id);
            if let Some(t) = target {
                data["section"] = json!(t.slug);
                data["title"] = json!(t.title);
            }
            data
        };
        let mut last_error = String::new();
        for k in 0..tries {
            let index = (first + k) % n;
            let agent = &self.agents[index];
            self.emit("agent.started", Some(agent.author), about(json!({}))).await?;
            let started = Instant::now();
            match self.call(agent, task, prompt).await {
                Ok(response) => {
                    let usage = response.usage;
                    let data = json!({
                        "input_tokens": usage.input_tokens,
                        "output_tokens": usage.output_tokens,
                        "ms": started.elapsed().as_millis() as u64,
                    });
                    self.emit("agent.completed", Some(agent.author), about(data)).await?;
                    if response.truncated {
                        self.warn(format!(
                            "{} ran out of room in the {} step; its answer may be cut short.",
                            agent.label, task.id
                        ))
                        .await?;
                    }
                    if let Some(thinking) = response.thinking.as_deref().map(str::trim).filter(|t| !t.is_empty()) {
                        let slug = target.map(|t| t.slug.as_str());
                        self.note("thinking", index, slug, &excerpt_keeping_lines(thinking, THINKING_CHARS)).await?;
                    }
                    return Ok(Reply { text: response.text, agent: index });
                }
                Err(RunError::Cancelled) => return Err(RunError::Cancelled),
                Err(RunError::Failed(error)) => {
                    let next = (k + 1 < tries).then(|| self.agents[(index + 1) % n].label.as_str());
                    self.emit("agent.failed", Some(agent.author), about(json!({ "error": error, "retry_with": next })))
                        .await?;
                    last_error = format!("{}: {error}", agent.label);
                }
            }
        }
        Err(RunError::Failed(format!("The {} step could not be completed. {last_error}", task.id)))
    }

    /// Asks a model, falling back to the others if it fails.
    pub async fn ask(&self, agent: usize, task: Task, target: Option<&Target>, prompt: &str) -> RunResult<Reply> {
        self.ask_from(agent, task, target, prompt, true).await
    }

    /// Asks every model the question `prompt_for` builds for it, at the same time.
    /// A model that fails is left out; at least one must answer.
    pub async fn ask_all<F>(&self, task: Task, target: Option<&Target>, prompt_for: F) -> RunResult<Vec<Reply>>
    where
        F: Fn(usize) -> Option<String>,
    {
        let calls = (0..self.agents.len())
            .filter_map(|i| prompt_for(i).map(|p| (i, p)))
            .map(|(i, prompt)| async move { self.ask_from(i, task, target, &prompt, false).await });
        let mut replies = Vec::new();
        let mut failure = None;
        for outcome in futures::future::join_all(calls).await {
            match outcome {
                Ok(reply) => replies.push(reply),
                Err(RunError::Cancelled) => return Err(RunError::Cancelled),
                Err(e) => failure = Some(e),
            }
        }
        match failure {
            Some(e) if replies.is_empty() => Err(e),
            _ => Ok(replies),
        }
    }

    /// Asks for a JSON object. A reply that cannot be read is sent back once with the
    /// reason, then the next model is tried.
    pub async fn ask_json<T: DeserializeOwned>(&self, agent: usize, task: Task, prompt: &str) -> RunResult<(T, usize)> {
        let mut problem = String::new();
        for attempt in 0..3 {
            let asker = if attempt == 2 { (agent + 1) % self.agents.len() } else { agent };
            let prompt = match attempt {
                1 => format!(
                    "{prompt}\n\nYour previous reply could not be read as the JSON object asked for ({problem}). \
                     Reply with that JSON object only."
                ),
                _ => prompt.to_owned(),
            };
            let reply = self.ask(asker, task, None, &prompt).await?;
            match parse_json(&reply.text) {
                Ok(value) => return Ok((value, reply.agent)),
                Err(e) => problem = e,
            }
        }
        Err(RunError::Failed(format!("The {} step did not produce a usable answer ({problem}).", task.id)))
    }
}

/// Like `excerpt`, but keeps the text's own line breaks.
fn excerpt_keeping_lines(text: &str, max_chars: usize) -> String {
    match text.char_indices().nth(max_chars) {
        Some((end, _)) => format!("{}…", &text[..end]),
        None => text.to_owned(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(serde::Deserialize, Debug, PartialEq)]
    struct Answer {
        title: String,
    }

    #[test]
    fn json_is_found_inside_fences_and_prose() {
        let expected = Ok(Answer { title: "T {x}".into() });
        assert_eq!(parse_json::<Answer>(r#"{"title": "T {x}"}"#), expected);
        assert_eq!(parse_json::<Answer>("Here you go:\n```json\n{\"title\": \"T {x}\"}\n```\nDone."), expected);
        assert!(parse_json::<Answer>("no object").is_err());
        assert!(parse_json::<Answer>(r#"{"name": "x"}"#).is_err());
        assert!(parse_json::<Answer>("} {").is_err());
    }

    #[test]
    fn excerpts_are_single_line_and_bounded() {
        assert_eq!(excerpt("a\n\n  b   c", 10), "a b c");
        assert_eq!(excerpt("ééééé", 3), "ééé…");
        assert_eq!(excerpt_keeping_lines("a\nb", 10), "a\nb");
    }

    #[test]
    fn provider_limits_are_shared_per_provider() {
        let hub = Hub::default();
        let first = hub.limit("p1", 2);
        assert!(Arc::ptr_eq(&first, &hub.limit("p1", 9)));
        assert_eq!(first.available_permits(), 2);
        assert_eq!(hub.limit("p2", 0).available_permits(), 1);
    }
}
