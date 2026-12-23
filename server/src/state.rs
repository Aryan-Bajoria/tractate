//! Everything a request handler or a run needs, built once at start-up.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use llm::{Provider, ProviderConfig};
use research::Researcher;
use tex::compile::Compiler;
use tex::sandbox::Sandbox;
use tokio::sync::{OwnedMutexGuard, Semaphore};

use crate::auth::LoginLimiter;
use crate::config::Config;
use crate::crypto::Crypto;
use crate::error::{ApiResult, AppError};
use crate::legal::Legal;
use crate::models::ProviderKind;
use crate::store::Store;
use crate::swarm::Hub;
use crate::swarm::demo::Demo;

const DATABASE: &str = "tractate.db";
pub const PDF_CACHE: &str = "pdf-cache";
const CONVERSIONS_AT_ONCE: usize = 2;
/// Requests one person may have waiting for their turn.
const MAX_WAITING: usize = 4;
/// Event streams one person may hold open: enough for a paper in each of many browser tabs.
const MAX_STREAMS: usize = 12;

/// One slow piece of work at a time for each person, so that nobody can occupy every slot.
#[derive(Default)]
pub struct Turns(Mutex<HashMap<String, Arc<tokio::sync::Mutex<()>>>>);

impl Turns {
    pub async fn take(&self, user_id: &str) -> ApiResult<OwnedMutexGuard<()>> {
        let turn = {
            let mut turns = self.0.lock().unwrap();
            turns.retain(|_, turn| Arc::strong_count(turn) > 1);
            let turn = turns.entry(user_id.to_owned()).or_default().clone();
            // The map holds one reference and this request another; the rest are requests ahead of it.
            if Arc::strong_count(&turn) - 2 > MAX_WAITING {
                return Err(AppError::RateLimited(
                    "Several of your requests are still being worked on. Try again shortly.".into(),
                ));
            }
            turn
        };
        Ok(turn.lock_owned().await)
    }
}

/// Counts each person's open event streams, so that held-open connections cannot pile up without limit.
#[derive(Default, Clone)]
pub struct Streams(Arc<Mutex<HashMap<String, usize>>>);

/// A place among a person's open streams, given back when dropped.
pub struct OpenStream {
    streams: Streams,
    user_id: String,
}

impl Streams {
    pub fn open(&self, user_id: &str) -> ApiResult<OpenStream> {
        let mut open = self.0.lock().unwrap();
        let count = open.entry(user_id.to_owned()).or_default();
        if *count >= MAX_STREAMS {
            return Err(AppError::RateLimited(
                "Too many windows are following your papers. Close one and reload.".into(),
            ));
        }
        *count += 1;
        Ok(OpenStream { streams: self.clone(), user_id: user_id.to_owned() })
    }
}

impl Drop for OpenStream {
    fn drop(&mut self) {
        let mut open = self.streams.0.lock().unwrap();
        if let Some(count) = open.get_mut(&self.user_id) {
            *count -= 1;
            if *count == 0 {
                open.remove(&self.user_id);
            }
        }
    }
}

pub struct App {
    pub cfg: Config,
    pub store: Store,
    pub crypto: Crypto,
    /// Where TeX and pandoc run, or `None` if they cannot be confined and that was not allowed.
    pub sandbox: Option<Sandbox>,
    pub compiler: Compiler,
    pub conversions: Semaphore,
    /// Turns at building a PDF or converting a paper.
    pub turns: Turns,
    /// Turns at asking a provider for its models. Its address is the person's to choose, and it may answer slowly.
    pub provider_tests: Turns,
    pub streams: Streams,
    pub legal: Legal,
    pub limiter: LoginLimiter,
    pub researcher: Researcher,
    pub hub: Hub,
}

pub type AppState = Arc<App>;

impl App {
    /// A client for a stored provider. The error says, in words for the person, why it cannot be used.
    pub fn provider(
        &self,
        kind: ProviderKind,
        base_url: &str,
        sealed_key: Option<&[u8]>,
    ) -> Result<Arc<dyn Provider>, String> {
        if kind == ProviderKind::Demo {
            return match self.cfg.demo_provider {
                true => Ok(Arc::new(Demo { delay: self.cfg.demo_delay })),
                false => Err("The demo provider is turned off on this server.".into()),
            };
        }
        let api_key = match sealed_key {
            Some(sealed) => {
                Some(self.crypto.open(sealed).ok_or("The stored API key could not be read. Enter it again.")?)
            }
            None => None,
        };
        llm::build(&ProviderConfig {
            kind: if kind == ProviderKind::Anthropic { llm::Kind::Anthropic } else { llm::Kind::OpenAi },
            base_url: base_url.to_owned(),
            api_key,
            allow_private_hosts: self.cfg.allow_private_hosts,
            timeout: self.cfg.llm_timeout,
        })
        .map_err(|e| e.to_string())
    }

    pub async fn start(cfg: Config) -> anyhow::Result<AppState> {
        let cache = cfg.data_dir.join(PDF_CACHE);
        std::fs::create_dir_all(&cache)?;
        anyhow::ensure!(
            !Sandbox::exposes(&cfg.data_dir),
            "DATA_DIR ({}) is inside a system directory that TeX and pandoc are allowed to read; keep it elsewhere",
            cfg.data_dir.display()
        );
        let sandbox = Sandbox::detect(cfg.allow_unconfined_builds);
        let compiles_at_once = std::thread::available_parallelism().map_or(2, |n| n.get().max(2));
        Ok(Arc::new(Self {
            store: Store::new(crate::db::connect(&cfg.data_dir.join(DATABASE)).await?),
            crypto: Crypto::load(cfg.secret_key.as_deref(), &cfg.data_dir)?,
            sandbox,
            compiler: Compiler::new(sandbox, Some(cache), cfg.latex_timeout, compiles_at_once),
            conversions: Semaphore::new(CONVERSIONS_AT_ONCE),
            turns: Turns::default(),
            provider_tests: Turns::default(),
            streams: Streams::default(),
            legal: Legal::load(&cfg)?,
            limiter: LoginLimiter::default(),
            researcher: Researcher::new(cfg.research.clone()),
            hub: Hub::default(),
            cfg,
        }))
    }
}
