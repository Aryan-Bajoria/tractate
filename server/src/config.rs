//! Settings, read once from environment variables. See `.env.example`.

use std::net::SocketAddr;
use std::path::PathBuf;
use std::str::FromStr;
use std::time::Duration;

use axum::http::Uri;
use research::Backend;

pub const VERSION: &str = env!("CARGO_PKG_VERSION");
const LOWEST_MINIMUM_AGE: u8 = 13;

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
    pub allow_unconfined_builds: bool,
    pub secret_key: Option<String>,
    pub session_days: i64,
    pub log_retention_days: i64,
    pub pdf_cache_days: i64,
    pub inactive_account_days: i64,
    pub backup_days: Option<i64>,
    /// The operator's hosting and email providers, as `Name | Purpose | Location` entries separated by `;`.
    pub subprocessors: Option<String>,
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
        let public_url = origin(&text("PUBLIC_URL").unwrap_or_else(|| format!("http://{bind}")))?;
        let days = |name: &str, default: i64| match parse(name, text(name), default)? {
            n if n >= 1 => Ok(n),
            _ => Err(format!("{name} must be at least 1 day")),
        };
        let (session_days, inactive_account_days) = (days("SESSION_DAYS", 30)?, days("INACTIVE_ACCOUNT_DAYS", 730)?);
        if session_days >= inactive_account_days {
            return Err(
                "INACTIVE_ACCOUNT_DAYS must be longer than SESSION_DAYS, or signed-in accounts would be deleted".into(),
            );
        }
        let minimum_age = parse("MINIMUM_AGE", text("MINIMUM_AGE"), 16)?;
        if minimum_age < LOWEST_MINIMUM_AGE {
            return Err(format!(
                "MINIMUM_AGE cannot be below {LOWEST_MINIMUM_AGE}: there is no parental-consent flow for younger children"
            ));
        }
        // The page loads no script from another site, so the consent notice is all a visitor has to decide on.
        let analytics_script_url = text("ANALYTICS_SCRIPT_URL");
        if analytics_script_url.as_deref().is_some_and(|url| !url.starts_with('/') || url.starts_with("//")) {
            return Err("ANALYTICS_SCRIPT_URL must be a path on this site, such as /stats/script.js".into());
        }

        let cfg = Self {
            public_url,
            bind: bind.parse().map_err(|_| format!("BIND is not an address: {bind}"))?,
            data_dir: text("DATA_DIR").unwrap_or_else(|| "data".into()).into(),
            brand: text("APP_NAME").unwrap_or_else(|| "Tractate".into()),
            signup_enabled: flag("SIGNUP_ENABLED", true)?,
            minimum_age,
            demo_provider: flag("DEMO_PROVIDER", true)?,
            allow_private_hosts: flag("ALLOW_PRIVATE_PROVIDER_HOSTS", false)?,
            allow_unconfined_builds: flag("ALLOW_UNCONFINED_BUILDS", false)?,
            secret_key: text("SECRET_KEY"),
            session_days,
            log_retention_days: days("LOG_RETENTION_DAYS", 90)?,
            pdf_cache_days: days("PDF_CACHE_DAYS", 30)?,
            inactive_account_days,
            backup_days: text("BACKUP_RETENTION_DAYS")
                .map(|v| match v.parse() {
                    Ok(days) if days >= 0 => Ok(days),
                    _ => Err(format!("BACKUP_RETENTION_DAYS must be a number of days, or 0 for no backups, not {v}")),
                })
                .transpose()?,
            subprocessors: text("SUBPROCESSORS"),
            analytics_script_url,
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
        };
        if !cfg.is_local() && !cfg.is_https() {
            return Err(format!(
                "PUBLIC_URL ({}) must start with https:// unless it is a loopback address: over plain HTTP, \
                 passwords and session cookies can be read on the way",
                cfg.public_url
            ));
        }
        Ok(cfg)
    }

    pub fn is_https(&self) -> bool {
        self.public_url.starts_with("https://")
    }

    /// Whether the site is only reachable from this machine, as when it is being tried out.
    pub fn is_local(&self) -> bool {
        let uri = self.public_url.parse::<Uri>().ok();
        matches!(uri.as_ref().and_then(Uri::host), Some("127.0.0.1" | "localhost" | "[::1]"))
    }

    /// Settings the legal pages need but that are not set. A public site does not start without them.
    pub fn missing_operator_details(&self) -> Vec<&'static str> {
        let o = &self.operator;
        [
            ("OPERATOR_NAME", o.name.is_some()),
            ("OPERATOR_ADDRESS", o.address.is_some()),
            ("CONTACT_EMAIL", o.contact_email.is_some()),
            ("PRIVACY_EMAIL", o.privacy_email.is_some()),
            ("COPYRIGHT_AGENT", o.copyright_agent.is_some()),
            ("GOVERNING_LAW", o.governing_law.is_some()),
            ("SUBPROCESSORS", self.subprocessors.is_some()),
            ("BACKUP_RETENTION_DAYS", self.backup_days.is_some()),
        ]
        .into_iter()
        .filter(|(_, set)| !set)
        .map(|(name, _)| name)
        .collect()
    }
}

/// The site's address as browsers name it: a scheme and a host, with a port if there is one. Anything more is
/// refused, as `http://localhost@elsewhere.example` would otherwise pass for a local address.
fn origin(raw: &str) -> Result<String, String> {
    let uri = raw.trim_end_matches('/').parse::<Uri>().ok().filter(|uri| uri.query().is_none());
    let parts = uri.as_ref().and_then(|uri| Some((uri.scheme_str()?, uri.authority()?.as_str(), uri.path())));
    match parts {
        Some((scheme @ ("http" | "https"), host, "" | "/")) if !host.contains('@') => Ok(format!("{scheme}://{host}")),
        _ => Err(format!(
            "PUBLIC_URL ({raw}) must be the site's address alone, such as https://papers.example, \
             without a path or a user name"
        )),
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
        assert_eq!(cfg.missing_operator_details().len(), 8);
        assert!(cfg.is_local() && cfg.backup_days.is_none());
    }

    #[test]
    fn only_loopback_addresses_are_local_and_the_rest_need_https() {
        for (url, local) in [
            ("http://localhost:8787", true),
            ("http://127.0.0.1", true),
            ("http://[::1]:9000/", true),
            ("https://papers.example", false),
            ("https://localhost.example.com", false),
            ("https://127.0.0.10", false),
        ] {
            assert_eq!(load(&[("PUBLIC_URL", url)]).unwrap().is_local(), local, "{url}");
        }
        for url in ["http://papers.example", "http://localhost.example.com", "http://127.0.0.10"] {
            assert!(load(&[("PUBLIC_URL", url)]).unwrap_err().contains("must start with https://"), "{url}");
        }
        for url in [
            "http://127.0.0.1:80@evil.example",
            "http://localhost:x@evil.example",
            "http://[::1]:1@evil.example",
            "https://user@papers.example",
            "https://papers.example/app",
            "https://papers.example?x=1",
            "ftp://papers.example",
            "papers.example",
        ] {
            assert!(load(&[("PUBLIC_URL", url)]).unwrap_err().contains("address alone"), "{url}");
        }
        assert!(
            load(&[("BIND", "0.0.0.0:8787")]).unwrap_err().contains("PUBLIC_URL"),
            "a public bind needs an address"
        );
    }

    #[test]
    fn limits_that_would_break_a_promise_are_refused() {
        assert!(load(&[("INACTIVE_ACCOUNT_DAYS", "0")]).is_err());
        assert!(load(&[("LOG_RETENTION_DAYS", "-1")]).is_err());
        assert!(load(&[("SESSION_DAYS", "800")]).is_err(), "sessions may not outlast the inactivity limit");
        assert!(load(&[("MINIMUM_AGE", "12")]).is_err());
        assert!(load(&[("MINIMUM_AGE", "13")]).is_ok());
        assert!(load(&[("ANALYTICS_SCRIPT_URL", "https://stats.example/s.js")]).is_err());
        assert!(load(&[("ANALYTICS_SCRIPT_URL", "//stats.example/s.js")]).is_err());
        assert_eq!(
            load(&[("ANALYTICS_SCRIPT_URL", "/stats/s.js")]).unwrap().analytics_script_url.as_deref(),
            Some("/stats/s.js")
        );
        assert_eq!(load(&[("BACKUP_RETENTION_DAYS", "14")]).unwrap().backup_days, Some(14));
        assert_eq!(load(&[("BACKUP_RETENTION_DAYS", "0")]).unwrap().backup_days, Some(0), "no backups are kept");
        assert!(load(&[("BACKUP_RETENTION_DAYS", "-1")]).is_err());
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
        assert_eq!(cfg.missing_operator_details().len(), 7);
        assert!(!cfg.is_local());

        assert!(load(&[("RESEARCH_BACKENDS", "none")]).unwrap().research.backends.is_empty());
        assert!(load(&[("RESEARCH_BACKENDS", "scholar")]).is_err());
        assert!(load(&[("SIGNUP_ENABLED", "maybe")]).is_err());
        assert!(load(&[("MINIMUM_AGE", "old")]).is_err());
        assert!(load(&[("BIND", "nowhere")]).is_err());
    }
}
