//! Tractate server: `tractate serve` runs the web app and, unless WORKER=0, the run worker.

use std::process::ExitCode;

use tractate::config::Config;
use tractate::email::{self, Announcement};
use tractate::state::{App, AppState};
use tractate::{api, retention, swarm};

const USAGE: &str = "usage: tractate [serve | worker | purge | broadcast <subject> <text-file>]

  serve      run the web server (and the run worker, unless WORKER=0)
  worker     run only the worker that executes queued runs
  purge      delete everything that has outlived its retention limit, then exit
  broadcast  email an announcement to everyone who opted in to product news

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
