//! Papers and everything that hangs off them: versions with attribution,
//! authors, the run queue, the event log, notes and sources.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use chrono::{DateTime, Utc};
use serde_json::Value;
use sqlx::{FromRow, SqlitePool};
use tex::blame::{self, Span};
use tokio::sync::watch;

use crate::db::{new_id, now, stamp};
use crate::error::{ApiResult, AppError};
use crate::models::{
    Author, Note, PaperSummary, Run, RunEvent, RunRequest, RunStatus, SaveVersionRequest, Version, VersionFull,
};

pub const SYSTEM: i64 = 0;
pub const MAX_SOURCE_BYTES: usize = 2 << 20;
/// How many versions a paper may hold before people and new runs can add no more.
pub const MAX_VERSIONS: i64 = 2_000;
/// How many runs one person may have queued or running at once.
pub const MAX_ACTIVE_RUNS: i64 = 3;
/// A person's saves within this window replace their previous save.
const AMEND_WINDOW: chrono::Duration = chrono::Duration::minutes(10);
const HUMAN_LABEL: &str = "You";
const PAPER: &str = "id, title, thesis, status, created_at, updated_at, head_seq, final_seq";
const VERSION: &str = "seq, author, message, kind, run_id, created_at, words, rev";
const RUN: &str = "id, paper_id, kind, config, status, phase, error, input_tokens, output_tokens, created_at, \
                   started_at, finished_at";

#[derive(FromRow)]
struct VersionRow {
    #[sqlx(flatten)]
    version: Version,
    tex: String,
    bib: String,
    spans: String,
}

impl From<VersionRow> for VersionFull {
    fn from(row: VersionRow) -> Self {
        let spans = serde_json::from_str(&row.spans).unwrap_or_default();
        Self { version: row.version, tex: row.tex, bib: row.bib, spans }
    }
}

#[derive(FromRow)]
struct RunRow {
    id: String,
    paper_id: String,
    kind: String,
    config: String,
    status: String,
    phase: Option<String>,
    error: Option<String>,
    input_tokens: i64,
    output_tokens: i64,
    created_at: String,
    started_at: Option<String>,
    finished_at: Option<String>,
}

impl From<RunRow> for Run {
    fn from(r: RunRow) -> Self {
        Self {
            config: serde_json::from_str(&r.config).unwrap_or(Value::Null),
            usage: llm::Usage { input_tokens: r.input_tokens as u64, output_tokens: r.output_tokens as u64 },
            id: r.id,
            paper_id: r.paper_id,
            kind: r.kind,
            status: r.status,
            phase: r.phase,
            error: r.error,
            created_at: r.created_at,
            started_at: r.started_at,
            finished_at: r.finished_at,
        }
    }
}

#[derive(FromRow)]
struct EventRow {
    id: i64,
    run_id: String,
    ts: String,
    kind: String,
    author: Option<i64>,
    data: String,
}

/// Who is committing, and why.
#[derive(Debug, Clone, Copy)]
pub struct Commit<'a> {
    pub author: i64,
    pub kind: &'a str,
    pub message: &'a str,
    pub run_id: Option<&'a str>,
}

/// A source as stored for a paper: the index record plus what a model found in it.
pub struct StoredSource {
    pub source: research::Source,
    pub finding: Option<String>,
}

#[derive(Clone)]
pub struct Store {
    pub db: SqlitePool,
    /// One lock per paper, so read-modify-write commits in this process do not interleave.
    locks: Arc<Mutex<HashMap<String, Arc<tokio::sync::Mutex<()>>>>>,
    /// Id of the newest event written by this process; wakes event streams.
    latest: Arc<watch::Sender<i64>>,
}

impl Store {
    pub fn new(db: SqlitePool) -> Self {
        Self { db, locks: Arc::default(), latest: Arc::new(watch::channel(0).0) }
    }

    fn lock_for(&self, paper_id: &str) -> Arc<tokio::sync::Mutex<()>> {
        self.locks.lock().expect("lock table").entry(paper_id.to_owned()).or_default().clone()
    }

    // ---- papers ----

    pub async fn papers(&self, user_id: &str) -> ApiResult<Vec<PaperSummary>> {
        let sql = format!("SELECT {PAPER} FROM papers WHERE user_id = ? ORDER BY updated_at DESC");
        Ok(sqlx::query_as(sqlx::AssertSqlSafe(sql)).bind(user_id).fetch_all(&self.db).await?)
    }

    /// The paper, if it exists and belongs to this user.
    pub async fn paper(&self, user_id: &str, paper_id: &str) -> ApiResult<PaperSummary> {
        let sql = format!("SELECT {PAPER} FROM papers WHERE id = ? AND user_id = ?");
        sqlx::query_as(sqlx::AssertSqlSafe(sql))
            .bind(paper_id)
            .bind(user_id)
            .fetch_optional(&self.db)
            .await?
            .ok_or(AppError::NotFound)
    }

    /// Creates a paper with its template as version 1.
    pub async fn create_paper(&self, user_id: &str, thesis: &str, title: &str, tex: &str) -> ApiResult<PaperSummary> {
        let (id, at) = (new_id(), now());
        let mut tx = self.db.begin().await?;
        sqlx::query(
            "INSERT INTO papers (id, user_id, title, thesis, head_seq, created_at, updated_at) VALUES (?, ?, ?, ?, 1, ?, ?)",
        )
        .bind(&id)
        .bind(user_id)
        .bind(title)
        .bind(thesis)
        .bind(&at)
        .bind(&at)
        .execute(&mut *tx)
        .await?;
        for (idx, kind, label) in [(SYSTEM, "system", "Template"), (1, "human", HUMAN_LABEL)] {
            sqlx::query("INSERT INTO authors (paper_id, idx, kind, label) VALUES (?, ?, ?, ?)")
                .bind(&id)
                .bind(idx)
                .bind(kind)
                .bind(label)
                .execute(&mut *tx)
                .await?;
        }
        let commit = Commit { author: SYSTEM, kind: "template", message: "Template", run_id: None };
        insert_version(&mut tx, &id, 1, commit, tex, "", &blame::initial(tex, SYSTEM as u32), &at).await?;
        tx.commit().await?;
        self.paper(user_id, &id).await
    }

    pub async fn rename_paper(&self, paper_id: &str, title: &str) -> ApiResult<()> {
        sqlx::query("UPDATE papers SET title = ?, updated_at = ? WHERE id = ?")
            .bind(title)
            .bind(now())
            .bind(paper_id)
            .execute(&self.db)
            .await?;
        Ok(())
    }

    pub async fn delete_paper(&self, paper_id: &str) -> ApiResult<()> {
        sqlx::query("DELETE FROM papers WHERE id = ?").bind(paper_id).execute(&self.db).await?;
        self.locks.lock().expect("lock table").remove(paper_id);
        Ok(())
    }

    // ---- authors ----

    pub async fn authors(&self, paper_id: &str) -> ApiResult<Vec<Author>> {
        Ok(sqlx::query_as("SELECT idx, kind, label, model FROM authors WHERE paper_id = ? ORDER BY idx")
            .bind(paper_id)
            .fetch_all(&self.db)
            .await?)
    }

    pub async fn human_author(&self, paper_id: &str) -> ApiResult<i64> {
        self.ensure_author(paper_id, "human", HUMAN_LABEL, None).await
    }

    /// The author's index in this paper, adding them if they are new to it.
    pub async fn ensure_author(&self, paper_id: &str, kind: &str, label: &str, model: Option<&str>) -> ApiResult<i64> {
        sqlx::query(
            "INSERT OR IGNORE INTO authors (paper_id, idx, kind, label, model)
             VALUES (?1, (SELECT COALESCE(MAX(idx) + 1, 0) FROM authors WHERE paper_id = ?1), ?2, ?3, ?4)",
        )
        .bind(paper_id)
        .bind(kind)
        .bind(label)
        .bind(model)
        .execute(&self.db)
        .await?;
        Ok(sqlx::query_scalar("SELECT idx FROM authors WHERE paper_id = ? AND kind = ? AND label = ?")
            .bind(paper_id)
            .bind(kind)
            .bind(label)
            .fetch_one(&self.db)
            .await?)
    }

    // ---- versions ----

    pub async fn versions(&self, paper_id: &str) -> ApiResult<Vec<Version>> {
        let sql = format!("SELECT {VERSION} FROM versions WHERE paper_id = ? ORDER BY seq DESC");
        Ok(sqlx::query_as(sqlx::AssertSqlSafe(sql)).bind(paper_id).fetch_all(&self.db).await?)
    }

    pub async fn version(&self, paper_id: &str, seq: i64) -> ApiResult<VersionFull> {
        let sql = format!("SELECT {VERSION}, tex, bib, spans FROM versions WHERE paper_id = ? AND seq = ?");
        let row: Option<VersionRow> =
            sqlx::query_as(sqlx::AssertSqlSafe(sql)).bind(paper_id).bind(seq).fetch_optional(&self.db).await?;
        row.map(Into::into).ok_or(AppError::NotFound)
    }

    pub async fn head(&self, paper_id: &str) -> ApiResult<VersionFull> {
        let sql = format!(
            "SELECT {VERSION}, tex, bib, spans FROM versions
             WHERE paper_id = ?1 AND seq = (SELECT head_seq FROM papers WHERE id = ?1)"
        );
        let row: Option<VersionRow> =
            sqlx::query_as(sqlx::AssertSqlSafe(sql)).bind(paper_id).fetch_optional(&self.db).await?;
        row.map(Into::into).ok_or(AppError::NotFound)
    }

    /// Applies `change` to the head and commits the result as a new version.
    /// `change` returns the new (tex, bib), or `None` to leave the paper alone.
    /// Returns `None` when nothing changed.
    pub async fn edit<F>(&self, paper_id: &str, commit: Commit<'_>, change: F) -> ApiResult<Option<VersionFull>>
    where
        F: Fn(&VersionFull) -> Option<(String, String)>,
    {
        let lock = self.lock_for(paper_id);
        let _held = lock.lock().await;
        // Another process may commit between our read and our insert; the primary key catches it.
        for _ in 0..3 {
            let head = self.head(paper_id).await?;
            let Some((tex, bib)) = change(&head) else { return Ok(None) };
            if tex == head.tex && bib == head.bib {
                return Ok(None);
            }
            let seq = room_after(head.version.seq)?;
            let spans = attribute(head, tex.clone(), commit.author).await?;
            let mut tx = self.db.begin().await?;
            match insert_version(&mut tx, paper_id, seq, commit, &tex, &bib, &spans, &now()).await {
                Ok(()) => {
                    advance_head(&mut tx, paper_id, seq).await?;
                    tx.commit().await?;
                    return self.version(paper_id, seq).await.map(Some);
                }
                Err(sqlx::Error::Database(e)) if e.is_unique_violation() => continue,
                Err(e) => return Err(e.into()),
            }
        }
        Err(AppError::conflict("The paper changed while this edit was being saved. Try again."))
    }

    /// Commits a full replacement of the source.
    pub async fn commit(
        &self,
        paper_id: &str,
        commit: Commit<'_>,
        tex: &str,
        bib: &str,
    ) -> ApiResult<Option<VersionFull>> {
        self.edit(paper_id, commit, |_| Some((tex.to_owned(), bib.to_owned()))).await
    }

    /// A person's save. Rejected unless it was based on the head as it is now.
    pub async fn save_human(&self, paper_id: &str, req: &SaveVersionRequest) -> ApiResult<VersionFull> {
        let (tex, bib, message) = (req.tex.as_str(), req.bib.as_deref(), req.message.as_deref());
        let author = self.human_author(paper_id).await?;
        let lock = self.lock_for(paper_id);
        let _held = lock.lock().await;
        let head = self.head(paper_id).await?;
        if head.version.seq != req.base_seq || req.base_rev.is_some_and(|rev| rev != head.version.rev) {
            return Err(AppError::Stale(
                "The paper has changed since you opened it. Reload to see the latest version.".into(),
            ));
        }
        let bib = bib.unwrap_or(&head.bib).to_owned();
        if tex == head.tex && bib == head.bib {
            return Ok(head);
        }
        let message = message.map(str::trim).filter(|m| !m.is_empty()).unwrap_or("Manual edit");
        let commit = Commit { author, kind: "human", message, run_id: None };
        let v = &head.version;
        let recent =
            DateTime::parse_from_rfc3339(&v.created_at).is_ok_and(|at| Utc::now() - at.to_utc() < AMEND_WINDOW);

        if v.kind == "human" && v.author == author && v.seq > 1 && recent {
            let seq = v.seq;
            let before = self.version(paper_id, seq - 1).await?;
            let spans = attribute(before, tex.to_owned(), author).await?;
            sqlx::query(
                "UPDATE versions SET tex = ?, bib = ?, spans = ?, words = ?, message = ?, rev = rev + 1
                 WHERE paper_id = ? AND seq = ?",
            )
            .bind(tex)
            .bind(&bib)
            .bind(serde_json::to_string(&spans).map_err(anyhow::Error::from)?)
            .bind(tex::doc::word_count(tex) as i64)
            .bind(message)
            .bind(paper_id)
            .bind(seq)
            .execute(&self.db)
            .await?;
            sqlx::query("UPDATE papers SET updated_at = ? WHERE id = ?")
                .bind(now())
                .bind(paper_id)
                .execute(&self.db)
                .await?;
            return self.version(paper_id, seq).await;
        }

        let seq = room_after(v.seq)?;
        let spans = attribute(head, tex.to_owned(), author).await?;
        let mut tx = self.db.begin().await?;
        insert_version(&mut tx, paper_id, seq, commit, tex, &bib, &spans, &now()).await?;
        advance_head(&mut tx, paper_id, seq).await?;
        tx.commit().await?;
        self.version(paper_id, seq).await
    }

    /// Brings an old version back as a new one, with the attribution it had.
    pub async fn restore(&self, paper_id: &str, from_seq: i64) -> ApiResult<VersionFull> {
        let author = self.human_author(paper_id).await?;
        let old = self.version(paper_id, from_seq).await?;
        let lock = self.lock_for(paper_id);
        let _held = lock.lock().await;
        let seq = room_after(self.head(paper_id).await?.version.seq)?;
        let message = format!("Restored version {from_seq}");
        let commit = Commit { author, kind: "restore", message: &message, run_id: None };
        let mut tx = self.db.begin().await?;
        insert_version(&mut tx, paper_id, seq, commit, &old.tex, &old.bib, &old.spans, &now()).await?;
        advance_head(&mut tx, paper_id, seq).await?;
        tx.commit().await?;
        self.version(paper_id, seq).await
    }

    pub async fn mark_final(&self, paper_id: &str, seq: i64) -> ApiResult<()> {
        sqlx::query("UPDATE papers SET final_seq = ? WHERE id = ?").bind(seq).bind(paper_id).execute(&self.db).await?;
        Ok(())
    }

    // ---- runs ----

    /// Queues a run for a paper of this user's, unless they already have as many in progress as one person may.
    pub async fn enqueue(&self, user_id: &str, paper_id: &str, request: &RunRequest) -> ApiResult<Run> {
        room_after(self.head(paper_id).await?.version.seq)?;
        let id = new_id();
        // The count and the insert are one statement, so requests sent together cannot all pass the check.
        let inserted = sqlx::query(
            "INSERT INTO runs (id, paper_id, kind, config, created_at)
             SELECT ?1, ?2, ?3, ?4, ?5
             WHERE (SELECT COUNT(*) FROM runs r JOIN papers p ON p.id = r.paper_id
                    WHERE p.user_id = ?6 AND r.status IN ('queued', 'running')) < ?7",
        )
        .bind(&id)
        .bind(paper_id)
        .bind(request.kind())
        .bind(serde_json::to_string(request).map_err(anyhow::Error::from)?)
        .bind(now())
        .bind(user_id)
        .bind(MAX_ACTIVE_RUNS)
        .execute(&self.db)
        .await;
        match inserted {
            Ok(done) if done.rows_affected() == 0 => {
                return Err(AppError::RateLimited(format!(
                    "You already have {MAX_ACTIVE_RUNS} runs in progress. Wait for one to finish, or cancel one."
                )));
            }
            Ok(_) => {}
            Err(sqlx::Error::Database(e)) if e.is_unique_violation() => {
                return Err(AppError::conflict("A run is already in progress for this paper."));
            }
            Err(e) => return Err(e.into()),
        }
        sqlx::query("UPDATE papers SET status = 'running' WHERE id = ?").bind(paper_id).execute(&self.db).await?;
        self.run(&id).await
    }

    pub async fn run(&self, run_id: &str) -> ApiResult<Run> {
        let sql = format!("SELECT {RUN} FROM runs WHERE id = ?");
        let row: Option<RunRow> =
            sqlx::query_as(sqlx::AssertSqlSafe(sql)).bind(run_id).fetch_optional(&self.db).await?;
        row.map(Into::into).ok_or(AppError::NotFound)
    }

    /// The run, if it belongs to one of this user's papers.
    pub async fn run_for(&self, user_id: &str, run_id: &str) -> ApiResult<Run> {
        let run = self.run(run_id).await?;
        self.paper(user_id, &run.paper_id).await?;
        Ok(run)
    }

    pub async fn runs(&self, paper_id: &str) -> ApiResult<Vec<Run>> {
        let sql = format!("SELECT {RUN} FROM runs WHERE paper_id = ? ORDER BY created_at DESC");
        let rows: Vec<RunRow> = sqlx::query_as(sqlx::AssertSqlSafe(sql)).bind(paper_id).fetch_all(&self.db).await?;
        Ok(rows.into_iter().map(Into::into).collect())
    }

    pub async fn active_run(&self, paper_id: &str) -> ApiResult<Option<Run>> {
        let sql = format!("SELECT {RUN} FROM runs WHERE paper_id = ? AND status IN ('queued', 'running')");
        let row: Option<RunRow> =
            sqlx::query_as(sqlx::AssertSqlSafe(sql)).bind(paper_id).fetch_optional(&self.db).await?;
        Ok(row.map(Into::into))
    }

    /// Takes a queued run for this worker: the oldest one of whoever has the fewest runs under way, so that
    /// one person's queue cannot hold up everyone else's. Safe across processes.
    pub async fn claim(&self, worker: &str) -> ApiResult<Option<Run>> {
        let sql = format!(
            "UPDATE runs SET status = 'running', worker = ?1, started_at = ?2, heartbeat_at = ?2
             WHERE id = (
                SELECT r.id FROM runs r JOIN papers p ON p.id = r.paper_id
                WHERE r.status = 'queued'
                ORDER BY (SELECT COUNT(*) FROM runs o JOIN papers op ON op.id = o.paper_id
                          WHERE o.status = 'running' AND op.user_id = p.user_id), r.created_at, r.rowid
                LIMIT 1)
             RETURNING {RUN}"
        );
        let row: Option<RunRow> =
            sqlx::query_as(sqlx::AssertSqlSafe(sql)).bind(worker).bind(now()).fetch_optional(&self.db).await?;
        Ok(row.map(Into::into))
    }

    /// Records that the run is alive. Returns whether it should stop: cancellation was requested, or the run
    /// has already been ended, as happens when it was given up for dead.
    pub async fn heartbeat(&self, run_id: &str) -> ApiResult<bool> {
        let sql = "UPDATE runs SET heartbeat_at = ? WHERE id = ? AND status = 'running' RETURNING cancel_requested";
        Ok(sqlx::query_scalar(sql).bind(now()).bind(run_id).fetch_optional(&self.db).await?.unwrap_or(true))
    }

    pub async fn set_phase(&self, run_id: &str, phase: &str) -> ApiResult<()> {
        sqlx::query("UPDATE runs SET phase = ? WHERE id = ?").bind(phase).bind(run_id).execute(&self.db).await?;
        Ok(())
    }

    pub async fn add_usage(&self, run_id: &str, usage: llm::Usage) -> ApiResult<()> {
        sqlx::query("UPDATE runs SET input_tokens = input_tokens + ?, output_tokens = output_tokens + ? WHERE id = ?")
            .bind(usage.input_tokens as i64)
            .bind(usage.output_tokens as i64)
            .bind(run_id)
            .execute(&self.db)
            .await?;
        Ok(())
    }

    /// Ends a run and settles the paper's status. Emits the closing event with `data`.
    /// Does nothing if the run has already ended.
    pub async fn finish(&self, run: &Run, status: RunStatus, error: Option<&str>, data: Value) -> ApiResult<()> {
        let ended = sqlx::query(
            "UPDATE runs SET status = ?, error = ?, finished_at = ? WHERE id = ? AND status IN ('queued', 'running')",
        )
        .bind(status.as_str())
        .bind(error)
        .bind(now())
        .bind(&run.id)
        .execute(&self.db)
        .await?;
        if ended.rows_affected() == 0 {
            return Ok(());
        }
        self.settle(run, status, data).await
    }

    /// Sets the paper's status after its run ended, and emits the closing event.
    async fn settle(&self, run: &Run, status: RunStatus, data: Value) -> ApiResult<()> {
        let unfinished = if status == RunStatus::Failed { "failed" } else { "empty" };
        sqlx::query(
            "UPDATE papers SET status = CASE WHEN ?1 = 'succeeded' OR final_seq IS NOT NULL THEN 'ready' ELSE ?2 END
             WHERE id = ?3",
        )
        .bind(status.as_str())
        .bind(unfinished)
        .bind(&run.paper_id)
        .execute(&self.db)
        .await?;
        let kind = match status {
            RunStatus::Succeeded => "run.completed",
            RunStatus::Cancelled => "run.cancelled",
            _ => "run.failed",
        };
        self.emit(&run.paper_id, &run.id, kind, None, data).await?;
        Ok(())
    }

    /// Cancels a queued run at once; asks a running one to stop.
    pub async fn request_cancel(&self, run: &Run) -> ApiResult<()> {
        // One statement, so a worker cannot claim the run between the check and the change.
        let ended: Option<bool> = sqlx::query_scalar(
            "UPDATE runs SET cancel_requested = 1,
                status = CASE status WHEN 'queued' THEN 'cancelled' ELSE status END,
                finished_at = CASE status WHEN 'queued' THEN ?1 ELSE finished_at END
             WHERE id = ?2 AND status IN ('queued', 'running')
             RETURNING status = 'cancelled'",
        )
        .bind(now())
        .bind(&run.id)
        .fetch_optional(&self.db)
        .await?;
        if ended == Some(true) {
            self.settle(run, RunStatus::Cancelled, Value::Object(Default::default())).await?;
        }
        Ok(())
    }

    /// Fails runs whose worker stopped reporting. Returns how many.
    pub async fn reap_stale(&self, silent_for: chrono::Duration) -> ApiResult<usize> {
        const MESSAGE: &str = "The server stopped while this run was in progress. Start it again.";
        let sql = format!("SELECT {RUN} FROM runs WHERE status = 'running' AND heartbeat_at < ?");
        let stale: Vec<RunRow> =
            sqlx::query_as(sqlx::AssertSqlSafe(sql)).bind(stamp(Utc::now() - silent_for)).fetch_all(&self.db).await?;
        let count = stale.len();
        for row in stale {
            self.finish(&row.into(), RunStatus::Failed, Some(MESSAGE), serde_json::json!({ "error": MESSAGE })).await?;
        }
        Ok(count)
    }

    // ---- events ----

    pub async fn emit(
        &self,
        paper_id: &str,
        run_id: &str,
        kind: &str,
        author: Option<i64>,
        data: Value,
    ) -> ApiResult<i64> {
        let id: i64 = sqlx::query_scalar(
            "INSERT INTO events (paper_id, run_id, ts, kind, author, data) VALUES (?, ?, ?, ?, ?, ?) RETURNING id",
        )
        .bind(paper_id)
        .bind(run_id)
        .bind(now())
        .bind(kind)
        .bind(author)
        .bind(data.to_string())
        .fetch_one(&self.db)
        .await?;
        self.latest.send_replace(id);
        Ok(id)
    }

    pub async fn events_after(&self, paper_id: &str, after: i64, limit: i64) -> ApiResult<Vec<RunEvent>> {
        let rows: Vec<EventRow> = sqlx::query_as(
            "SELECT id, run_id, ts, kind, author, data FROM events WHERE paper_id = ? AND id > ? ORDER BY id LIMIT ?",
        )
        .bind(paper_id)
        .bind(after)
        .bind(limit)
        .fetch_all(&self.db)
        .await?;
        Ok(rows
            .into_iter()
            .map(|r| RunEvent {
                data: serde_json::from_str(&r.data).unwrap_or(Value::Null),
                id: r.id,
                run_id: r.run_id,
                ts: r.ts,
                kind: r.kind,
                author: r.author,
            })
            .collect())
    }

    /// Changes whenever this process writes an event.
    pub fn watch_events(&self) -> watch::Receiver<i64> {
        self.latest.subscribe()
    }

    // ---- notes and sources ----

    pub async fn add_note(
        &self,
        paper_id: &str,
        run_id: &str,
        kind: &str,
        author: i64,
        section: Option<&str>,
        content: &str,
    ) -> ApiResult<i64> {
        Ok(sqlx::query_scalar(
            "INSERT INTO notes (paper_id, run_id, kind, author, section, content, created_at)
             VALUES (?, ?, ?, ?, ?, ?, ?) RETURNING id",
        )
        .bind(paper_id)
        .bind(run_id)
        .bind(kind)
        .bind(author)
        .bind(section)
        .bind(content)
        .bind(now())
        .fetch_one(&self.db)
        .await?)
    }

    pub async fn notes(&self, paper_id: &str) -> ApiResult<Vec<Note>> {
        Ok(sqlx::query_as(
            "SELECT id, run_id, kind, author, section, content, created_at FROM notes WHERE paper_id = ? ORDER BY id",
        )
        .bind(paper_id)
        .fetch_all(&self.db)
        .await?)
    }

    /// Adds sources the paper does not have yet. Returns how many were new.
    pub async fn add_sources(&self, paper_id: &str, sources: &[StoredSource]) -> ApiResult<usize> {
        let mut added = 0;
        for s in sources {
            let data = serde_json::to_string(&s.source).map_err(anyhow::Error::from)?;
            added += sqlx::query(
                "INSERT OR IGNORE INTO sources (paper_id, key, data, finding, created_at) VALUES (?, ?, ?, ?, ?)",
            )
            .bind(paper_id)
            .bind(&s.source.key)
            .bind(data)
            .bind(&s.finding)
            .bind(now())
            .execute(&self.db)
            .await?
            .rows_affected() as usize;
        }
        Ok(added)
    }

    pub async fn sources(&self, paper_id: &str) -> ApiResult<Vec<StoredSource>> {
        let rows: Vec<(String, Option<String>)> =
            sqlx::query_as("SELECT data, finding FROM sources WHERE paper_id = ? ORDER BY created_at, key")
                .bind(paper_id)
                .fetch_all(&self.db)
                .await?;
        Ok(rows
            .into_iter()
            .filter_map(|(data, finding)| Some(StoredSource { source: serde_json::from_str(&data).ok()?, finding }))
            .collect())
    }
}

/// Attribution for `tex`, given the version it replaces. Diffing can be slow, so it runs off the async threads.
async fn attribute(base: VersionFull, tex: String, author: i64) -> ApiResult<Vec<Span>> {
    tokio::task::spawn_blocking(move || blame::attribute(&base.tex, &base.spans, &tex, author as u32))
        .await
        .map_err(|e| AppError::Internal(e.into()))
}

/// The number of a paper's next version, or why it can have none.
fn room_after(head_seq: i64) -> ApiResult<i64> {
    if head_seq >= MAX_VERSIONS {
        return Err(AppError::Unprocessable(format!(
            "This paper has reached its limit of {MAX_VERSIONS} versions. Export it and continue in a new paper."
        )));
    }
    Ok(head_seq + 1)
}

#[allow(clippy::too_many_arguments)]
async fn insert_version(
    tx: &mut sqlx::Transaction<'_, sqlx::Sqlite>,
    paper_id: &str,
    seq: i64,
    commit: Commit<'_>,
    tex: &str,
    bib: &str,
    spans: &[Span],
    at: &str,
) -> Result<(), sqlx::Error> {
    sqlx::query(
        "INSERT INTO versions (paper_id, seq, author, message, kind, run_id, tex, bib, spans, words, created_at)
         VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
    )
    .bind(paper_id)
    .bind(seq)
    .bind(commit.author)
    .bind(commit.message)
    .bind(commit.kind)
    .bind(commit.run_id)
    .bind(tex)
    .bind(bib)
    .bind(serde_json::to_string(spans).unwrap_or_else(|_| "[]".into()))
    .bind(tex::doc::word_count(tex) as i64)
    .bind(at)
    .execute(&mut **tx)
    .await
    .map(|_| ())
}

async fn advance_head(
    tx: &mut sqlx::Transaction<'_, sqlx::Sqlite>,
    paper_id: &str,
    seq: i64,
) -> Result<(), sqlx::Error> {
    sqlx::query("UPDATE papers SET head_seq = ?, updated_at = ? WHERE id = ?")
        .bind(seq)
        .bind(now())
        .bind(paper_id)
        .execute(&mut **tx)
        .await
        .map(|_| ())
}
