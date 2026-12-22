//! Enforces the retention limits the privacy policy states.

use std::time::{Duration, SystemTime};

use crate::db::{days_ago, now};
use crate::error::ApiResult;
use crate::state::{AppState, PDF_CACHE};

const INTERVAL: Duration = Duration::from_secs(6 * 60 * 60);

#[derive(Debug, Default, PartialEq, Eq)]
pub struct Purged {
    pub sessions: u64,
    pub log_entries: u64,
    pub pdfs: u64,
    pub accounts: u64,
}

/// Removes the cached PDF of every version of a paper, so deleting it leaves nothing behind.
async fn forget_pdfs(app: &AppState, paper_id: &str) -> ApiResult<()> {
    for v in app.store.versions(paper_id).await? {
        let full = app.store.version(paper_id, v.seq).await?;
        app.compiler.evict(&full.tex, &full.bib).await;
    }
    Ok(())
}

pub async fn delete_paper(app: &AppState, paper_id: &str) -> ApiResult<()> {
    forget_pdfs(app, paper_id).await?;
    app.store.delete_paper(paper_id).await
}

/// Deletes an account and, through the schema's cascades, everything that belongs to it.
pub async fn delete_account(app: &AppState, user_id: &str) -> ApiResult<()> {
    for paper in app.store.papers(user_id).await? {
        forget_pdfs(app, &paper.id).await?;
    }
    sqlx::query("DELETE FROM users WHERE id = ?").bind(user_id).execute(&app.store.db).await?;
    Ok(())
}

/// Deletes everything that has outlived its limit.
pub async fn purge(app: &AppState) -> anyhow::Result<Purged> {
    let (db, cfg) = (&app.store.db, &app.cfg);
    let sessions =
        sqlx::query("DELETE FROM sessions WHERE expires_at < ?").bind(now()).execute(db).await?.rows_affected();

    let cutoff = days_ago(cfg.log_retention_days);
    let mut log_entries = 0;
    for sql in [
        "DELETE FROM events WHERE run_id IN (SELECT id FROM runs WHERE finished_at < ?)",
        "DELETE FROM notes WHERE run_id IN (SELECT id FROM runs WHERE finished_at < ?)",
    ] {
        log_entries += sqlx::query(sql).bind(&cutoff).execute(db).await?.rows_affected();
    }

    let inactive: Vec<(String,)> = sqlx::query_as("SELECT id FROM users WHERE last_seen_at < ?")
        .bind(days_ago(cfg.inactive_account_days))
        .fetch_all(db)
        .await?;
    for (user_id,) in &inactive {
        delete_account(app, user_id).await.map_err(|e| anyhow::anyhow!("{e}"))?;
    }

    let max_age = Duration::from_secs(cfg.pdf_cache_days.max(0) as u64 * 24 * 60 * 60);
    let mut pdfs = 0;
    let mut cache = tokio::fs::read_dir(cfg.data_dir.join(PDF_CACHE)).await?;
    while let Some(entry) = cache.next_entry().await? {
        let age = entry.metadata().await?.modified().ok().and_then(|at| SystemTime::now().duration_since(at).ok());
        if age.is_some_and(|age| age >= max_age) && tokio::fs::remove_file(entry.path()).await.is_ok() {
            pdfs += 1;
        }
    }
    // Deleted rows are zeroed in the database file; this also clears them from the write-ahead log.
    sqlx::query("PRAGMA wal_checkpoint(TRUNCATE)").execute(db).await?;
    Ok(Purged { sessions, log_entries, pdfs, accounts: inactive.len() as u64 })
}

/// Purges at start-up and then a few times a day, for as long as the server runs.
pub async fn keep_purging(app: AppState) {
    loop {
        match purge(&app).await {
            Ok(purged) if purged != Purged::default() => tracing::info!("retention: {purged:?}"),
            Ok(_) => {}
            Err(e) => tracing::warn!("retention purge failed: {e:#}"),
        }
        tokio::time::sleep(INTERVAL).await;
    }
}
