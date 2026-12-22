//! Everything a request handler or a run needs, built once at start-up.

use std::sync::Arc;

use research::Researcher;
use tex::compile::Compiler;

use crate::auth::LoginLimiter;
use crate::config::Config;
use crate::crypto::Crypto;
use crate::legal::Legal;
use crate::store::Store;
use crate::swarm::Hub;

const DATABASE: &str = "tractate.db";
pub const PDF_CACHE: &str = "pdf-cache";
const COMPILES_AT_ONCE: usize = 2;

pub struct App {
    pub cfg: Config,
    pub store: Store,
    pub crypto: Crypto,
    pub compiler: Compiler,
    pub legal: Legal,
    pub limiter: LoginLimiter,
    pub researcher: Researcher,
    pub hub: Hub,
}

pub type AppState = Arc<App>;

impl App {
    pub async fn start(cfg: Config) -> anyhow::Result<AppState> {
        let cache = cfg.data_dir.join(PDF_CACHE);
        std::fs::create_dir_all(&cache)?;
        Ok(Arc::new(Self {
            store: Store::new(crate::db::connect(&cfg.data_dir.join(DATABASE)).await?),
            crypto: Crypto::load(cfg.secret_key.as_deref(), &cfg.data_dir)?,
            compiler: Compiler::new(Some(cache), cfg.latex_timeout, COMPILES_AT_ONCE),
            legal: Legal::load(&cfg)?,
            limiter: LoginLimiter::default(),
            researcher: Researcher::new(cfg.research.clone()),
            hub: Hub::default(),
            cfg,
        }))
    }
}
