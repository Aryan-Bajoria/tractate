//! Tractate server: `tractate serve` runs the web app and, unless WORKER=0, the run worker.

use std::process::ExitCode;

use tractate::config::Config;
use tractate::email::{self, Announcement};
use tractate::state::{App, AppState};
use tractate::{api, auth, retention, swarm};

const USAGE: &str = "usage: tractate [serve | worker | purge | set-password <email> | broadcast <subject> <text-file>]

  serve         run the web server (and the run worker, unless WORKER=0)
  worker        run only the worker that executes queued runs
  purge         delete everything that has outlived its retention limit, then exit
  set-password  set an account's password, read from standard input, and sign it out everywhere
  broadcast     email an announcement to everyone who opted in to product news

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
    let missing = cfg.missing_operator_details();
    if !missing.is_empty() {
        tracing::warn!(
            "operator details are not set ({}); the legal pages will say so. Set them before launch.",
            missing.join(", ")
        );
    }
    let app = App::start(cfg).await?;
    match app.compiler.engine() {
        Some(engine) => tracing::info!("PDF engine: {}", engine.name()),
        None => tracing::warn!("no TeX engine found (latexmk, pdflatex or tectonic); PDFs cannot be built"),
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
