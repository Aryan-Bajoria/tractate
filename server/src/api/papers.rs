//! Papers: their versions, PDFs, exports, runs and the live event stream.

use std::collections::VecDeque;
use std::convert::Infallible;
use std::time::{Duration, Instant};

use axum::Json;
use axum::extract::{Path, Query, State};
use axum::http::header::{CONTENT_DISPOSITION, CONTENT_TYPE};
use axum::http::{HeaderMap, StatusCode};
use axum::response::sse::{Event, KeepAlive, Sse};
use axum::response::{IntoResponse, Response};
use futures::stream::{self, Stream};
use serde::Deserialize;
use serde_json::json;
use tex::doc;
use tokio::sync::watch;

use super::Body;
use crate::auth::{self, Session};
use crate::error::{ApiResult, AppError};
use crate::export::{self, Format};
use crate::models::{
    CompileResult, Diff, Note, PaperDetail, PaperSummary, Run, RunEvent, RunRequest, SaveVersionRequest, Section,
    Source, Version, VersionFull,
};
use crate::state::{AppState, OpenStream};
use crate::store::MAX_SOURCE_BYTES;
use crate::{retention, swarm};

const MAX_PAPERS: usize = 500;
const MAX_THESIS_CHARS: usize = 4000;
const MAX_TITLE_CHARS: usize = 300;
const MAX_INSTRUCTION_CHARS: usize = 4000;
const MAX_MODELS_PER_RUN: usize = 8;
const WORD_RANGE: std::ops::RangeInclusive<u32> = 300..=15_000;
const EVENT_BATCH: i64 = 200;
/// How often the stream looks for events written by a worker in another process.
const EVENT_POLL: Duration = Duration::from_secs(2);
/// How often an open stream checks that its reader is still signed in and still has the paper.
const RECHECK_ACCESS: Duration = Duration::from_secs(30);
const MAX_MESSAGE_CHARS: usize = 200;
const BUSY: &str = "The models are working on this paper. Wait for the run to finish, or cancel it.";

type Owned = (State<AppState>, Session, Path<String>);

pub async fn list(State(app): State<AppState>, Session(me): Session) -> ApiResult<Json<Vec<PaperSummary>>> {
    Ok(Json(app.store.papers(&me.id).await?))
}

/// A working title from the first words of a thesis.
fn title_from(thesis: &str) -> String {
    let mut title = String::new();
    for word in thesis.split_whitespace() {
        if title.chars().count() + word.chars().count() > 80 {
            break;
        }
        if !title.is_empty() {
            title.push(' ');
        }
        title.push_str(word);
    }
    let title = title.trim_end_matches(['.', ',', ';', ':']);
    if title.is_empty() { "Untitled paper".to_owned() } else { title.to_owned() }
}

fn clean_title(title: &str) -> ApiResult<String> {
    let title = title.trim();
    if title.is_empty() || title.chars().count() > MAX_TITLE_CHARS {
        return Err(AppError::bad(format!("Enter a title of 1 to {MAX_TITLE_CHARS} characters.")));
    }
    Ok(title.to_owned())
}

#[derive(Deserialize)]
pub struct Create {
    thesis: String,
    title: Option<String>,
}

pub async fn create(
    State(app): State<AppState>,
    Session(me): Session,
    Body(req): Body<Create>,
) -> ApiResult<Json<PaperDetail>> {
    let thesis = req.thesis.trim();
    if thesis.is_empty() || thesis.chars().count() > MAX_THESIS_CHARS {
        return Err(AppError::bad(format!("Enter a thesis of 1 to {MAX_THESIS_CHARS} characters.")));
    }
    if app.store.papers(&me.id).await?.len() >= MAX_PAPERS {
        return Err(AppError::bad(format!(
            "An account can hold at most {MAX_PAPERS} papers. Delete one to add another."
        )));
    }
    let title = match req.title.as_deref().map(str::trim).filter(|t| !t.is_empty()) {
        Some(title) => clean_title(title)?,
        None => title_from(thesis),
    };
    let template =
        doc::skeleton(&doc::Skeleton { title: &title, brand: &app.cfg.brand, sections: &[], ai_statement: "" });
    let paper = app.store.create_paper(&me.id, thesis, &title, &template).await?;
    detail_of(&app, paper).await.map(Json)
}

async fn detail_of(app: &AppState, paper: PaperSummary) -> ApiResult<PaperDetail> {
    let head = app.store.head(&paper.id).await?;
    Ok(PaperDetail {
        authors: app.store.authors(&paper.id).await?,
        sections: Section::list(&head.tex),
        active_run: app.store.active_run(&paper.id).await?,
        head,
        paper,
    })
}

pub async fn detail((State(app), Session(me), Path(id)): Owned) -> ApiResult<Json<PaperDetail>> {
    let paper = app.store.paper(&me.id, &id).await?;
    detail_of(&app, paper).await.map(Json)
}

#[derive(Deserialize)]
pub struct Rename {
    title: String,
}

pub async fn rename(
    (State(app), Session(me), Path(id)): Owned,
    Body(req): Body<Rename>,
) -> ApiResult<Json<PaperSummary>> {
    app.store.paper(&me.id, &id).await?;
    app.store.rename_paper(&id, &clean_title(&req.title)?).await?;
    Ok(Json(app.store.paper(&me.id, &id).await?))
}

pub async fn delete((State(app), Session(me), Path(id)): Owned) -> ApiResult<StatusCode> {
    app.store.paper(&me.id, &id).await?;
    retention::delete_paper(&app, &id).await?;
    Ok(StatusCode::NO_CONTENT)
}

pub async fn versions((State(app), Session(me), Path(id)): Owned) -> ApiResult<Json<Vec<Version>>> {
    app.store.paper(&me.id, &id).await?;
    Ok(Json(app.store.versions(&id).await?))
}

fn parse_seq(text: &str) -> ApiResult<i64> {
    text.parse().map_err(|_| AppError::NotFound)
}

pub async fn version(
    State(app): State<AppState>,
    Session(me): Session,
    Path((id, seq)): Path<(String, String)>,
) -> ApiResult<Json<VersionFull>> {
    app.store.paper(&me.id, &id).await?;
    Ok(Json(app.store.version(&id, parse_seq(&seq)?).await?))
}

async fn ensure_idle(app: &AppState, paper_id: &str) -> ApiResult<()> {
    match app.store.active_run(paper_id).await? {
        Some(_) => Err(AppError::conflict(BUSY)),
        None => Ok(()),
    }
}

pub async fn save(
    (State(app), Session(me), Path(id)): Owned,
    Body(req): Body<SaveVersionRequest>,
) -> ApiResult<Json<VersionFull>> {
    app.store.paper(&me.id, &id).await?;
    if req.tex.len() > MAX_SOURCE_BYTES || req.bib.as_ref().is_some_and(|b| b.len() > MAX_SOURCE_BYTES) {
        return Err(AppError::bad("The source is too large to save."));
    }
    if req.message.as_ref().is_some_and(|m| m.chars().count() > MAX_MESSAGE_CHARS) {
        return Err(AppError::bad(format!("Describe the change in at most {MAX_MESSAGE_CHARS} characters.")));
    }
    ensure_idle(&app, &id).await?;
    let before = app.store.head(&id).await?;
    let saved = app.store.save_human(&id, &req).await?;
    // A save that replaced the previous one leaves no version with the old text, so its cached PDF goes too.
    if saved.version.seq == before.version.seq && (saved.tex != before.tex || saved.bib != before.bib) {
        app.compiler.evict(&before.tex, &before.bib).await;
    }
    Ok(Json(saved))
}

#[derive(Deserialize)]
pub struct Restore {
    seq: i64,
}

pub async fn restore(
    (State(app), Session(me), Path(id)): Owned,
    Body(req): Body<Restore>,
) -> ApiResult<Json<VersionFull>> {
    app.store.paper(&me.id, &id).await?;
    ensure_idle(&app, &id).await?;
    Ok(Json(app.store.restore(&id, req.seq).await?))
}

#[derive(Deserialize)]
pub struct DiffQuery {
    from: i64,
    to: i64,
}

pub async fn diff((State(app), Session(me), Path(id)): Owned, Query(q): Query<DiffQuery>) -> ApiResult<Json<Diff>> {
    app.store.paper(&me.id, &id).await?;
    let (old, new) = (app.store.version(&id, q.from).await?, app.store.version(&id, q.to).await?);
    let segments = tokio::task::spawn_blocking(move || tex::blame::diff(&old.tex, &new.tex))
        .await
        .map_err(|e| AppError::Internal(e.into()))?;
    Ok(Json(Diff { from: q.from, to: q.to, segments }))
}

#[derive(Deserialize)]
pub struct SeqQuery {
    seq: Option<i64>,
}

/// The requested version, or the head.
async fn pick(app: &AppState, paper_id: &str, seq: Option<i64>) -> ApiResult<VersionFull> {
    match seq {
        Some(seq) => app.store.version(paper_id, seq).await,
        None => app.store.head(paper_id).await,
    }
}

pub async fn compile(
    (State(app), Session(me), Path(id)): Owned,
    body: Option<Json<SeqQuery>>,
) -> ApiResult<Json<CompileResult>> {
    app.store.paper(&me.id, &id).await?;
    let v = pick(&app, &id, body.and_then(|Json(b)| b.seq)).await?;
    let _turn = app.turns.take(&me.id).await?;
    let out = app.compiler.compile(&v.tex, &v.bib).await;
    Ok(Json(CompileResult { ok: out.pdf.is_some(), seq: v.version.seq, errors: out.errors, log: out.log, ms: out.ms }))
}

fn attachment(disposition: &str, filename: &str) -> String {
    format!("{disposition}; filename=\"{filename}\"")
}

pub async fn pdf((State(app), Session(me), Path(id)): Owned, Query(q): Query<SeqQuery>) -> ApiResult<Response> {
    let paper = app.store.paper(&me.id, &id).await?;
    let v = pick(&app, &id, q.seq).await?;
    let _turn = app.turns.take(&me.id).await?;
    let bytes = export::pdf(&app, &v.tex, &v.bib).await?;
    let name: String = doc::slugify(&paper.title).chars().take(60).collect();
    Ok((
        [
            (CONTENT_TYPE, "application/pdf".to_owned()),
            (CONTENT_DISPOSITION, attachment("inline", &format!("{name}.pdf"))),
        ],
        bytes,
    )
        .into_response())
}

#[derive(Deserialize)]
pub struct ExportQuery {
    format: String,
    seq: Option<i64>,
}

pub async fn export((State(app), Session(me), Path(id)): Owned, Query(q): Query<ExportQuery>) -> ApiResult<Response> {
    let summary = app.store.paper(&me.id, &id).await?;
    let format = Format::find(&q.format).ok_or_else(|| AppError::bad("Unknown export format."))?;
    let version = pick(&app, &id, q.seq).await?;
    let (authors, sources) = (app.store.authors(&id).await?, app.store.sources(&id).await?);
    let paper = export::Paper { summary: &summary, version: &version, authors: &authors, sources: &sources };
    let _turn = app.turns.take(&me.id).await?;
    let file = export::export(&app, &paper, format).await?;
    Ok((
        [(CONTENT_TYPE, file.mime.to_owned()), (CONTENT_DISPOSITION, attachment("attachment", &file.filename))],
        file.bytes,
    )
        .into_response())
}

pub async fn sources((State(app), Session(me), Path(id)): Owned) -> ApiResult<Json<Vec<Source>>> {
    app.store.paper(&me.id, &id).await?;
    let cited = tex::cite::cited_keys(&app.store.head(&id).await?.tex);
    let sources = app.store.sources(&id).await?.into_iter().map(|s| s.source).map(|s| Source {
        cited: cited.contains(&s.key),
        key: s.key,
        title: s.title,
        authors: s.authors,
        year: s.year,
        venue: s.venue,
        doi: s.doi,
        url: s.url,
        abstract_text: s.abstract_text,
        origin: s.origin,
    });
    Ok(Json(sources.collect()))
}

pub async fn notes((State(app), Session(me), Path(id)): Owned) -> ApiResult<Json<Vec<Note>>> {
    app.store.paper(&me.id, &id).await?;
    Ok(Json(app.store.notes(&id).await?))
}

pub async fn runs((State(app), Session(me), Path(id)): Owned) -> ApiResult<Json<Vec<Run>>> {
    app.store.paper(&me.id, &id).await?;
    Ok(Json(app.store.runs(&id).await?))
}

/// Checks a run request against the account's models and the paper it would change.
async fn validate(app: &AppState, user_id: &str, paper_id: &str, request: &RunRequest) -> ApiResult<()> {
    let models = request.models();
    if models.is_empty() || models.len() > MAX_MODELS_PER_RUN {
        return Err(AppError::bad(format!("Choose between 1 and {MAX_MODELS_PER_RUN} models.")));
    }
    for id in models {
        let usable: Option<bool> = sqlx::query_scalar(
            "SELECT m.enabled FROM models m JOIN providers p ON p.id = m.provider_id WHERE m.id = ? AND p.user_id = ?",
        )
        .bind(id)
        .bind(user_id)
        .fetch_optional(&app.store.db)
        .await?;
        if usable != Some(true) {
            return Err(AppError::bad("One of the chosen models does not exist or is turned off."));
        }
    }
    match request {
        RunRequest::Write(c) => {
            if !WORD_RANGE.contains(&c.target_words) {
                return Err(AppError::bad(format!(
                    "Length must be between {} and {} words.",
                    WORD_RANGE.start(),
                    WORD_RANGE.end()
                )));
            }
            if c.lead.as_ref().is_some_and(|lead| !c.models.contains(lead)) {
                return Err(AppError::bad("The lead model must be one of the chosen models."));
            }
        }
        RunRequest::Iterate(c) => {
            let instruction = c.instruction.trim();
            if instruction.is_empty() || instruction.chars().count() > MAX_INSTRUCTION_CHARS {
                return Err(AppError::bad(format!("Enter an instruction of 1 to {MAX_INSTRUCTION_CHARS} characters.")));
            }
            if !swarm::is_valid_target(&app.store.head(paper_id).await?.tex, &c.target) {
                return Err(AppError::bad("That part of the paper no longer exists. Reload and choose again."));
            }
        }
    }
    Ok(())
}

pub async fn start_run(
    (State(app), Session(me), Path(id)): Owned,
    Body(request): Body<RunRequest>,
) -> ApiResult<Json<Run>> {
    app.store.paper(&me.id, &id).await?;
    validate(&app, &me.id, &id, &request).await?;
    let run = app.store.enqueue(&me.id, &id, &request).await?;
    app.hub.wake();
    Ok(Json(run))
}

pub async fn cancel_run((State(app), Session(me), Path(run_id)): Owned) -> ApiResult<Json<Run>> {
    let run = app.store.run_for(&me.id, &run_id).await?;
    app.store.request_cancel(&run).await?;
    Ok(Json(app.store.run(&run_id).await?))
}

#[derive(Deserialize)]
pub struct EventsQuery {
    after: Option<i64>,
}

/// A reader of a paper's events: where it has got to, and its place among the person's open streams.
struct Following {
    after: i64,
    wake: watch::Receiver<i64>,
    queue: VecDeque<RunEvent>,
    checked: Instant,
    _open: OpenStream,
}

/// Replays stored events after the given id, then stays open and sends new ones as they are written.
/// It ends once the person has signed out or the paper is no longer theirs.
pub async fn events(
    (State(app), Session(me), Path(id)): Owned,
    Query(q): Query<EventsQuery>,
    headers: HeaderMap,
) -> ApiResult<Sse<impl Stream<Item = Result<Event, Infallible>>>> {
    app.store.paper(&me.id, &id).await?;
    let resumed = headers.get("last-event-id").and_then(|v| v.to_str().ok()).and_then(|v| v.parse().ok());
    let following = Following {
        after: q.after.or(resumed).unwrap_or(0),
        wake: app.store.watch_events(),
        queue: VecDeque::new(),
        checked: Instant::now(),
        _open: app.streams.open(&me.id)?,
    };
    let stream = stream::unfold(following, move |mut f| {
        let (app, id, headers) = (app.clone(), id.clone(), headers.clone());
        async move {
            loop {
                if let Some(event) = f.queue.pop_front() {
                    f.after = event.id;
                    let message = Event::default().id(event.id.to_string()).data(json!(event).to_string());
                    return Some((Ok(message), f));
                }
                if f.checked.elapsed() >= RECHECK_ACCESS {
                    let me = auth::signed_in(&app, &headers).await.ok()?;
                    app.store.paper(&me.id, &id).await.ok()?;
                    f.checked = Instant::now();
                }
                match app.store.events_after(&id, f.after, EVENT_BATCH).await {
                    Ok(batch) if !batch.is_empty() => f.queue.extend(batch),
                    Ok(_) => {
                        let _ = tokio::time::timeout(EVENT_POLL, f.wake.changed()).await;
                    }
                    Err(_) => return None,
                }
            }
        }
    });
    Ok(Sse::new(stream).keep_alive(KeepAlive::new().interval(Duration::from_secs(15))))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn working_title_is_cut_at_a_word_boundary() {
        assert_eq!(title_from("Trees store carbon."), "Trees store carbon");
        let long = "word ".repeat(40);
        let title = title_from(&long);
        assert!(title.chars().count() <= 80 && title.ends_with("word"));
        assert_eq!(title_from("   "), "Untitled paper");
    }

    #[test]
    fn titles_are_trimmed_and_bounded() {
        assert_eq!(clean_title("  A title ").unwrap(), "A title");
        assert!(clean_title(" ").is_err());
        assert!(clean_title(&"x".repeat(MAX_TITLE_CHARS + 1)).is_err());
    }
}
