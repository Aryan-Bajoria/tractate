//! Tractate server: `tractate serve` runs the web app and, unless WORKER=0, the run worker.

use std::process::ExitCode;

use tractate::config::Config;
use tractate::email::{self, Announcement};
use tractate::state::{App, AppState};
use tractate::{api, auth, retention, swarm};

const USAGE: &str = "usage: tractate [serve | worker | purge | set-password <email> | set-email <email> <new-email>
                 | delete-account <email> | delete-paper <id> | broadcast <subject> <text-file>]

  serve           run the web server (and the run worker, unless WORKER=0)
  worker          run only the worker that executes queued runs
  purge           delete everything that has outlived its retention limit, then exit
  set-password    set an account's password, read from standard input, and sign it out everywhere
  set-email       correct an account's email address
  delete-account  delete an account and everything in it, for a deletion request or a closed account
  delete-paper    delete one paper and its history, for example after a copyright complaint
  broadcast       email an announcement to everyone who opted in to product news

Settings are read from environment variables; see .env.example.";

#[tokio::main]
async fn main() -> ExitCode {
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| "info,sqlx=warn,tower_http=warn".into()),
        )
        .init();
    let args: Vec<String> = std::env::args().skip(1).collect();
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    let outcome = match args.as_slice() {
        [] | ["serve"] => serve(true).await,
        ["worker"] => serve(false).await,
        ["purge"] => purge().await,
        ["set-password", email] => set_password(email).await,
        ["set-email", email, new_email] => set_email(email, new_email).await,
        ["delete-account", email] => delete_account(email).await,
        ["delete-paper", id] => delete_paper(id).await,
        ["broadcast", subject, file] => broadcast(subject, file).await,
        _ => {
            eprintln!("{USAGE}");
            return ExitCode::from(2);
        }
    };
    match outcome {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            tracing::error!("{e:#}");
            ExitCode::FAILURE
        }
    }
}

async fn serve(web: bool) -> anyhow::Result<()> {
    let cfg = Config::from_env().map_err(anyhow::Error::msg)?;
    let missing = cfg.missing_operator_details().join(", ");
    // People accept the legal pages at sign-up, so a public site may not serve them with blanks.
    anyhow::ensure!(
        missing.is_empty() || cfg.is_local(),
        "{} is public, so the legal pages need these settings before it can start: {missing}",
        cfg.public_url
    );
    if !missing.is_empty() {
        tracing::warn!(
            "not set: {missing}. The legal pages say so, and a public PUBLIC_URL will not start without them."
        );
    }
    let app = App::start(cfg).await?;
    match (app.compiler.problem(), app.sandbox) {
        (Some(problem), _) => tracing::warn!("PDFs cannot be built. {problem}"),
        (None, Some(sandbox)) if !sandbox.confined() => tracing::warn!(
            "ALLOW_UNCONFINED_BUILDS is on and this system cannot confine programs: a paper's LaTeX can read any \
             file this server can. Use this only where everyone with an account is trusted."
        ),
        (None, Some(sandbox)) if !sandbox.blocks_network() => tracing::warn!(
            "this kernel confines the files TeX and pandoc can reach but not their network access, which needs \
             Linux 6.7 or later"
        ),
        _ => {}
    }
    if !web {
        tracing::info!("worker started");
        swarm::work(app).await;
        return Ok(());
    }
    if app.cfg.worker {
        tokio::spawn(swarm::work(app.clone()));
    }
    tokio::spawn(retention::keep_purging(app.clone()));
    let listener = tokio::net::TcpListener::bind(app.cfg.bind).await?;
    tracing::info!("{} is listening on {}", app.cfg.brand, app.cfg.public_url);
    axum::serve(listener, api::router(app)).with_graceful_shutdown(shutdown()).await?;
    Ok(())
}

async fn start() -> anyhow::Result<AppState> {
    App::start(Config::from_env().map_err(anyhow::Error::msg)?).await
}

async fn purge() -> anyhow::Result<()> {
    println!("{:?}", retention::purge(&start().await?).await?);
    Ok(())
}

/// For a person who has lost their password: the operator sets a new one after checking who is asking.
async fn set_password(email: &str) -> anyhow::Result<()> {
    let app = start().await?;
    let email = auth::normalize_email(email).map_err(|e| anyhow::anyhow!("{e}"))?;
    let mut password = String::new();
    std::io::stdin().read_line(&mut password)?;
    let password = password.trim_end_matches(['\r', '\n']).to_owned();
    auth::check_password(&password).map_err(|e| anyhow::anyhow!("{e}"))?;
    let hash = auth::hash_password(password).await.map_err(|e| anyhow::anyhow!("{e}"))?;
    let changed = sqlx::query("UPDATE users SET password_hash = ? WHERE email = ?")
        .bind(hash)
        .bind(&email)
        .execute(&app.store.db)
        .await?;
    anyhow::ensure!(changed.rows_affected() == 1, "no account has the email {email}");
    sqlx::query("DELETE FROM sessions WHERE user_id = (SELECT id FROM users WHERE email = ?)")
        .bind(&email)
        .execute(&app.store.db)
        .await?;
    println!("password set for {email}; all of its sessions were ended");
    Ok(())
}

/// The id of the account with this email address, which is normalized the way sign-up does it.
async fn account(app: &AppState, email: &str) -> anyhow::Result<(String, String)> {
    let email = auth::normalize_email(email).map_err(|e| anyhow::anyhow!("{e}"))?;
    let id: Option<String> =
        sqlx::query_scalar("SELECT id FROM users WHERE email = ?").bind(&email).fetch_optional(&app.store.db).await?;
    Ok((id.ok_or_else(|| anyhow::anyhow!("no account has the email {email}"))?, email))
}

async fn set_email(email: &str, new_email: &str) -> anyhow::Result<()> {
    let app = start().await?;
    let (id, email) = account(&app, email).await?;
    let new_email = auth::normalize_email(new_email).map_err(|e| anyhow::anyhow!("{e}"))?;
    let changed =
        sqlx::query("UPDATE users SET email = ? WHERE id = ?").bind(&new_email).bind(id).execute(&app.store.db);
    changed.await.map_err(|_| anyhow::anyhow!("another account already uses {new_email}"))?;
    println!("the account {email} now signs in as {new_email}");
    Ok(())
}

async fn delete_account(email: &str) -> anyhow::Result<()> {
    let app = start().await?;
    let (id, email) = account(&app, email).await?;
    retention::delete_account(&app, &id).await.map_err(|e| anyhow::anyhow!("{e}"))?;
    println!("deleted the account {email} and everything in it");
    Ok(())
}

async fn delete_paper(id: &str) -> anyhow::Result<()> {
    let app = start().await?;
    let found: Option<String> =
        sqlx::query_scalar("SELECT title FROM papers WHERE id = ?").bind(id).fetch_optional(&app.store.db).await?;
    let title = found.ok_or_else(|| anyhow::anyhow!("no paper has the id {id}"))?;
    retention::delete_paper(&app, id).await.map_err(|e| anyhow::anyhow!("{e}"))?;
    println!("deleted the paper \"{title}\" and its history");
    Ok(())
}

async fn broadcast(subject: &str, file: &str) -> anyhow::Result<()> {
    let announcement = Announcement { subject: subject.to_owned(), body: std::fs::read_to_string(file)? };
    let (sent, failed) = email::broadcast(&start().await?, &announcement).await?;
    println!("sent {sent}, failed {failed}");
    Ok(())
}

async fn shutdown() {
    let mut terminate =
        tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate()).expect("signal handler");
    tokio::select! {
        _ = tokio::signal::ctrl_c() => {}
        _ = terminate.recv() => {}
    }
}
