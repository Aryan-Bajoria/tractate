//! Settings, read once from environment variables. See `.env.example`.

use std::net::SocketAddr;
use std::path::PathBuf;
use std::str::FromStr;
use std::time::Duration;

use research::Backend;

pub const VERSION: &str = env!("CARGO_PKG_VERSION");

#[derive(Debug, Clone, Default)]
pub struct Operator {
    pub name: Option<String>,
    pub address: Option<String>,
    pub contact_email: Option<String>,
    pub privacy_email: Option<String>,
    pub copyright_agent: Option<String>,
    pub governing_law: Option<String>,
}

#[derive(Debug, Clone)]
pub struct Config {
    pub bind: SocketAddr,
    pub data_dir: PathBuf,
    pub public_url: String,
    pub brand: String,
    pub signup_enabled: bool,
    pub minimum_age: u8,
    pub demo_provider: bool,
    pub allow_private_hosts: bool,
    pub secret_key: Option<String>,
    pub session_days: i64,
    pub log_retention_days: i64,
    pub pdf_cache_days: i64,
    pub inactive_account_days: i64,
    pub backup_days: i64,
    pub analytics_script_url: Option<String>,
    pub operator: Operator,
    pub research: research::ResearchConfig,
    pub smtp_url: Option<String>,
    pub mail_from: Option<String>,
    pub latex_timeout: Duration,
    pub llm_timeout: Duration,
    pub max_parallel_runs: usize,
    pub max_parallel_agents: usize,
    pub worker: bool,
    pub legal_dir: Option<PathBuf>,
    pub demo_delay: Duration,
}

impl Config {
    pub fn from_env() -> Result<Self, String> {
        Self::load(&|name| std::env::var(name).ok())
    }

    /// `get` looks a variable up; unset and blank values fall back to the default.
    pub fn load(get: &dyn Fn(&str) -> Option<String>) -> Result<Self, String> {
        let text = |name: &str| get(name).map(|v| v.trim().to_owned()).filter(|v| !v.is_empty());
        fn parse<T: FromStr>(name: &str, value: Option<String>, default: T) -> Result<T, String> {
            match value {
                Some(v) => v.parse().map_err(|_| format!("{name} has an invalid value: {v}")),
                None => Ok(default),
            }
        }
        let flag = |name: &str, default: bool| match text(name).map(|v| v.to_ascii_lowercase()).as_deref() {
            None => Ok(default),
            Some("1" | "true" | "yes" | "on") => Ok(true),
            Some("0" | "false" | "no" | "off") => Ok(false),
            Some(v) => Err(format!("{name} must be true or false, not {v}")),
        };
        let secs = |name: &str, default: u64| parse(name, text(name), default).map(Duration::from_secs);

        let defaults = research::ResearchConfig::default();
        let backends = match text("RESEARCH_BACKENDS") {
            None => defaults.backends.clone(),
            Some(list) if list.eq_ignore_ascii_case("none") => Vec::new(),
            Some(list) => list
                .split(',')
                .map(|b| match b.trim().to_ascii_lowercase().as_str() {
                    "openalex" => Ok(Backend::OpenAlex),
                    "crossref" => Ok(Backend::Crossref),
                    "arxiv" => Ok(Backend::Arxiv),
                    other => Err(format!("RESEARCH_BACKENDS has an unknown entry: {other}")),
                })
                .collect::<Result<_, _>>()?,
        };
        let bind = text("BIND").unwrap_or_else(|| "127.0.0.1:8787".into());

        Ok(Self {
            public_url: text("PUBLIC_URL").unwrap_or_else(|| format!("http://{bind}")).trim_end_matches('/').to_owned(),
            bind: bind.parse().map_err(|_| format!("BIND is not an address: {bind}"))?,
            data_dir: text("DATA_DIR").unwrap_or_else(|| "data".into()).into(),
            brand: text("APP_NAME").unwrap_or_else(|| "Tractate".into()),
            signup_enabled: flag("SIGNUP_ENABLED", true)?,
            minimum_age: parse("MINIMUM_AGE", text("MINIMUM_AGE"), 16)?,
            demo_provider: flag("DEMO_PROVIDER", true)?,
            allow_private_hosts: flag("ALLOW_PRIVATE_PROVIDER_HOSTS", false)?,
            secret_key: text("SECRET_KEY"),
            session_days: parse("SESSION_DAYS", text("SESSION_DAYS"), 30)?,
            log_retention_days: parse("LOG_RETENTION_DAYS", text("LOG_RETENTION_DAYS"), 90)?,
            pdf_cache_days: parse("PDF_CACHE_DAYS", text("PDF_CACHE_DAYS"), 30)?,
            inactive_account_days: parse("INACTIVE_ACCOUNT_DAYS", text("INACTIVE_ACCOUNT_DAYS"), 730)?,
            backup_days: parse("BACKUP_RETENTION_DAYS", text("BACKUP_RETENTION_DAYS"), 30)?,
            analytics_script_url: text("ANALYTICS_SCRIPT_URL"),
            operator: Operator {
                name: text("OPERATOR_NAME"),
                address: text("OPERATOR_ADDRESS"),
                contact_email: text("CONTACT_EMAIL"),
                privacy_email: text("PRIVACY_EMAIL"),
                copyright_agent: text("COPYRIGHT_AGENT"),
                governing_law: text("GOVERNING_LAW"),
            },
            research: research::ResearchConfig {
                backends,
                mailto: text("RESEARCH_MAILTO"),
                openalex_api_key: text("OPENALEX_API_KEY"),
                timeout: secs("RESEARCH_TIMEOUT_SECS", 20)?,
                openalex_url: text("OPENALEX_URL").unwrap_or(defaults.openalex_url),
                crossref_url: text("CROSSREF_URL").unwrap_or(defaults.crossref_url),
                arxiv_url: text("ARXIV_URL").unwrap_or(defaults.arxiv_url),
            },
            smtp_url: text("SMTP_URL"),
            mail_from: text("MAIL_FROM"),
            latex_timeout: secs("LATEX_TIMEOUT_SECS", 60)?,
            llm_timeout: secs("LLM_TIMEOUT_SECS", 600)?,
            max_parallel_runs: parse("MAX_PARALLEL_RUNS", text("MAX_PARALLEL_RUNS"), 2)?,
            max_parallel_agents: parse("MAX_PARALLEL_AGENTS", text("MAX_PARALLEL_AGENTS"), 6)?,
            worker: flag("WORKER", true)?,
            legal_dir: text("LEGAL_DIR").map(PathBuf::from),
            demo_delay: parse("DEMO_DELAY_MS", text("DEMO_DELAY_MS"), 300).map(Duration::from_millis)?,
        })
    }

    pub fn is_https(&self) -> bool {
        self.public_url.starts_with("https://")
    }

    /// Operator details the legal pages need but that are not set.
    pub fn missing_operator_details(&self) -> Vec<&'static str> {
        let o = &self.operator;
        [
            ("OPERATOR_NAME", &o.name),
            ("OPERATOR_ADDRESS", &o.address),
            ("CONTACT_EMAIL", &o.contact_email),
            ("PRIVACY_EMAIL", &o.privacy_email),
            ("COPYRIGHT_AGENT", &o.copyright_agent),
            ("GOVERNING_LAW", &o.governing_law),
        ]
        .into_iter()
        .filter(|(_, value)| value.is_none())
        .map(|(name, _)| name)
        .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn load(vars: &[(&str, &str)]) -> Result<Config, String> {
        Config::load(&|name| vars.iter().find(|(k, _)| *k == name).map(|(_, v)| (*v).to_owned()))
    }

    #[test]
    fn defaults_are_safe() {
        let cfg = load(&[]).unwrap();
        assert_eq!(cfg.bind.to_string(), "127.0.0.1:8787");
        assert_eq!(cfg.public_url, "http://127.0.0.1:8787");
        assert_eq!(cfg.brand, "Tractate");
        assert!(!cfg.allow_private_hosts && !cfg.is_https());
        assert_eq!((cfg.minimum_age, cfg.session_days, cfg.log_retention_days), (16, 30, 90));
        assert_eq!(cfg.research.backends.len(), 3);
        assert_eq!(cfg.missing_operator_details().len(), 6);
    }

    #[test]
    fn reads_overrides_and_rejects_bad_values() {
        let cfg = load(&[
            ("PUBLIC_URL", "https://papers.example/"),
            ("RESEARCH_BACKENDS", "crossref, arXiv"),
            ("WORKER", "off"),
            ("OPERATOR_NAME", "Example Ltd"),
            ("SESSION_DAYS", " 7 "),
        ])
        .unwrap();
        assert!(cfg.is_https());
        assert_eq!(cfg.public_url, "https://papers.example");
        assert_eq!(cfg.research.backends, vec![Backend::Crossref, Backend::Arxiv]);
        assert!(!cfg.worker);
        assert_eq!(cfg.session_days, 7);
        assert_eq!(cfg.missing_operator_details().len(), 5);

        assert!(load(&[("RESEARCH_BACKENDS", "none")]).unwrap().research.backends.is_empty());
        assert!(load(&[("RESEARCH_BACKENDS", "scholar")]).is_err());
        assert!(load(&[("SIGNUP_ENABLED", "maybe")]).is_err());
        assert!(load(&[("MINIMUM_AGE", "old")]).is_err());
        assert!(load(&[("BIND", "nowhere")]).is_err());
    }
}
