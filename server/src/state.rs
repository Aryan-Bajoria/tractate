//! Everything a request handler or a run needs, built once at start-up.

use std::sync::Arc;

use llm::{Provider, ProviderConfig};
use research::Researcher;
use tex::compile::Compiler;

use crate::auth::LoginLimiter;
use crate::config::Config;
use crate::crypto::Crypto;
use crate::legal::Legal;
use crate::models::ProviderKind;
use crate::store::Store;
use crate::swarm::Hub;
use crate::swarm::demo::Demo;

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
