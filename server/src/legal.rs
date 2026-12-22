//! Legal pages: Markdown templates with the operator's details filled in.

use std::borrow::Cow;

use pulldown_cmark::{Options, Parser, html};
use rust_embed::RustEmbed;
use serde::Serialize;

use crate::config::Config;

const UNSET: &str = "[not yet provided by the operator]";
/// Pages that are generated at build time rather than written as templates.
const GENERATED: [&str; 1] = ["licenses"];

#[derive(RustEmbed)]
#[folder = "../legal"]
#[include = "*.md"]
#[exclude = "README.md"]
struct Bundled;

#[derive(Debug, Clone, Serialize)]
pub struct Doc {
    pub slug: String,
    pub title: String,
    pub version: String,
    #[serde(skip)]
    pub markdown: String,
    pub html: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct DocSummary<'a> {
    pub slug: &'a str,
    pub title: &'a str,
    pub version: &'a str,
}

pub struct Legal {
    docs: Vec<Doc>,
}

impl Legal {
    /// Reads the templates from `LEGAL_DIR` when set, otherwise the ones built into the binary.
    pub fn load(cfg: &Config) -> anyhow::Result<Self> {
        let mut files: Vec<(String, String)> = match &cfg.legal_dir {
            Some(dir) => std::fs::read_dir(dir)?
                .filter_map(Result::ok)
                .map(|entry| entry.path())
                .filter(|path| path.extension().is_some_and(|e| e == "md"))
                .filter_map(|path| {
                    let slug = path.file_stem()?.to_str()?.to_owned();
                    Some((slug, std::fs::read_to_string(&path).ok()?))
                })
                .collect(),
            None => Bundled::iter()
                .filter_map(|name| {
                    let text = String::from_utf8(Bundled::get(&name)?.data.into_owned()).ok()?;
                    Some((name.trim_end_matches(".md").to_owned(), text))
                })
                .collect(),
        };
        files.retain(|(slug, _)| !slug.eq_ignore_ascii_case("readme"));
        files.sort();
        let docs = files.iter().map(|(slug, text)| render(slug, text, cfg)).collect::<anyhow::Result<Vec<_>>>()?;
        for required in ["terms", "privacy"] {
            anyhow::ensure!(docs.iter().any(|d| d.slug == required), "the legal document `{required}` is missing");
        }
        Ok(Self { docs })
    }

    pub fn list(&self) -> Vec<DocSummary<'_>> {
        self.docs.iter().map(|d| DocSummary { slug: &d.slug, title: &d.title, version: &d.version }).collect()
    }

    pub fn get(&self, slug: &str) -> Option<&Doc> {
        self.docs.iter().find(|d| d.slug == slug)
    }

    pub fn version(&self, slug: &str) -> &str {
        self.get(slug).map_or("", |d| &d.version)
    }
}

fn render(slug: &str, text: &str, cfg: &Config) -> anyhow::Result<Doc> {
    let (meta, body) = text
        .strip_prefix("---")
        .and_then(|rest| rest.split_once("\n---"))
        .ok_or_else(|| anyhow::anyhow!("legal document `{slug}` has no front matter"))?;
    let field = |name: &str| {
        meta.lines()
            .find_map(|line| line.strip_prefix(name)?.trim_start().strip_prefix(':'))
            .map(|value| value.trim().trim_matches('"').to_owned())
            .filter(|value| !value.is_empty())
            .ok_or_else(|| anyhow::anyhow!("legal document `{slug}` has no {name}"))
    };
    let (title, version) = (field("title")?, field("version")?);
    let markdown = if GENERATED.contains(&slug) { body.trim().to_owned() } else { fill(body.trim(), &version, cfg) };
    anyhow::ensure!(!markdown.contains("{{"), "legal document `{slug}` uses a placeholder the server does not know");

    let mut page = String::new();
    html::push_html(&mut page, Parser::new_ext(&markdown, Options::ENABLE_TABLES | Options::ENABLE_STRIKETHROUGH));
    Ok(Doc { slug: slug.to_owned(), title, version, markdown, html: page })
}

fn fill(body: &str, version: &str, cfg: &Config) -> String {
    let o = &cfg.operator;
    fn set(value: &Option<String>) -> Cow<'_, str> {
        Cow::Borrowed(value.as_deref().unwrap_or(UNSET))
    }
    let number = |n: i64| Cow::Owned(n.to_string());
    let values: [(&str, Cow<str>); 16] = [
        ("brand", Cow::Borrowed(cfg.brand.as_str())),
        ("operator_name", set(&o.name)),
        ("operator_address", set(&o.address)),
        ("contact_email", set(&o.contact_email)),
        ("privacy_email", set(&o.privacy_email)),
        ("copyright_agent", set(&o.copyright_agent)),
        ("governing_law", set(&o.governing_law)),
        ("site_url", Cow::Borrowed(cfg.public_url.as_str())),
        ("minimum_age", number(cfg.minimum_age.into())),
        ("session_days", number(cfg.session_days)),
        ("log_retention_days", number(cfg.log_retention_days)),
        ("pdf_cache_days", number(cfg.pdf_cache_days)),
        ("inactive_account_days", number(cfg.inactive_account_days)),
        ("backups", Cow::Owned(backups(cfg.backup_days))),
        ("subprocessors", Cow::Owned(subprocessor_rows(cfg.subprocessors.as_deref()))),
        ("effective_date", Cow::Borrowed(version)),
    ];
    values.iter().fold(body.to_owned(), |text, (name, value)| text.replace(&format!("{{{{{name}}}}}"), value))
}

/// What happens to deleted data in backups.
fn backups(days: Option<i64>) -> String {
    match days {
        None => format!("How long copies stay in backups: {UNSET}."),
        Some(0) => "We keep no backups, so no copy remains.".to_owned(),
        Some(days) => format!("Copies in our backups roll off within {days} days."),
    }
}

/// Table rows from `Name | Purpose | Location; ...`. `none` states that there are no sub-processors.
fn subprocessor_rows(setting: Option<&str>) -> String {
    let cell = |text: &str| text.trim().replace('|', "/");
    match setting {
        None => format!("| {UNSET} | | |"),
        Some(none) if none.eq_ignore_ascii_case("none") => {
            "| None | We run the service on our own equipment and use no other company to process personal data | |"
                .to_owned()
        }
        Some(list) => list
            .split(';')
            .filter(|entry| !entry.trim().is_empty())
            .map(|entry| {
                let mut cells = entry.splitn(3, '|').map(cell);
                let mut next = || cells.next().unwrap_or_default();
                format!("| {} | {} | {} |", next(), next(), next())
            })
            .collect::<Vec<_>>()
            .join("\n"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn subprocessors_become_table_rows() {
        assert_eq!(
            subprocessor_rows(Some("Host Co | Hosting | Germany; Mailer Inc | Email delivery | USA;")),
            "| Host Co | Hosting | Germany |\n| Mailer Inc | Email delivery | USA |"
        );
        assert_eq!(subprocessor_rows(Some("Host Co")), "| Host Co |  |  |");
        assert!(subprocessor_rows(Some("None")).starts_with("| None | We run the service on our own equipment"));
        assert!(subprocessor_rows(None).contains(UNSET));
    }

    fn config(vars: &[(&str, &str)]) -> Config {
        Config::load(&|name| vars.iter().find(|(k, _)| *k == name).map(|(_, v)| (*v).to_owned())).unwrap()
    }

    #[test]
    fn bundled_documents_render_with_no_placeholder_left() {
        let legal = Legal::load(&config(&[("OPERATOR_NAME", "Example Ltd"), ("SESSION_DAYS", "14")])).unwrap();
        let slugs: Vec<&str> = legal.list().iter().map(|d| d.slug).collect();
        for slug in [
            "terms",
            "privacy",
            "cookies",
            "refunds",
            "acceptable-use",
            "copyright",
            "subprocessors",
            "dpa",
            "ai-disclosure",
        ] {
            assert!(slugs.contains(&slug), "{slug} is missing");
        }
        assert!(!slugs.iter().any(|s| s.eq_ignore_ascii_case("readme")));
        for doc in &legal.docs {
            assert!(!doc.html.contains("{{"), "{} has an unfilled placeholder", doc.slug);
            assert!(!doc.title.is_empty() && !doc.version.is_empty());
        }
        let terms = legal.get("terms").unwrap();
        assert!(terms.html.contains("Example Ltd") && terms.html.contains(UNSET));
        assert_eq!(legal.version("terms"), terms.version);
        assert!(legal.get("cookies").unwrap().html.contains("14 days"));
        assert_eq!(legal.version("nope"), "");

        let privacy = |days| {
            let legal = Legal::load(&config(&[("BACKUP_RETENTION_DAYS", days)])).unwrap();
            legal.get("privacy").unwrap().html.clone()
        };
        assert!(privacy("21").contains("Copies in our backups roll off within 21 days."));
        assert!(privacy("0").contains("We keep no backups"));
        assert!(legal.get("privacy").unwrap().html.contains(&backups(None)), "unset is shown as unset");
    }

    #[test]
    fn rejects_documents_without_front_matter_or_with_unknown_placeholders() {
        let cfg = config(&[]);
        assert!(render("x", "no front matter", &cfg).is_err());
        assert!(render("x", "---\ntitle: T\n---\nbody", &cfg).is_err());
        assert!(render("x", "---\ntitle: T\nversion: \"1\"\n---\n{{mystery}}", &cfg).is_err());
        let doc = render("x", "---\ntitle: T\nversion: \"1\"\n---\nEffective {{effective_date}}", &cfg).unwrap();
        assert_eq!((doc.title.as_str(), doc.html.trim()), ("T", "<p>Effective 1</p>"));
    }

    #[test]
    fn reads_an_operator_supplied_directory() {
        let dir = tempfile::tempdir().unwrap();
        for slug in ["terms", "privacy", "README"] {
            std::fs::write(dir.path().join(format!("{slug}.md")), "---\ntitle: Mine\nversion: \"7\"\n---\nHello")
                .unwrap();
        }
        let legal = Legal::load(&config(&[("LEGAL_DIR", dir.path().to_str().unwrap())])).unwrap();
        assert_eq!(legal.list().len(), 2);
        assert_eq!(legal.version("privacy"), "7");
        std::fs::remove_file(dir.path().join("terms.md")).unwrap();
        assert!(Legal::load(&config(&[("LEGAL_DIR", dir.path().to_str().unwrap())])).is_err());
    }
}
