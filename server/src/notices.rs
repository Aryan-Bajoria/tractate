//! The two pages about the software itself: what it is and does with data, and whose code it uses.

use pulldown_cmark::{Options, Parser, html};
use serde::Serialize;

use crate::config::Config;

const ABOUT: &str = include_str!("../../notices/about.md");
const LICENSES: &str = include_str!("../../notices/licenses.md");

#[derive(Debug, Serialize)]
pub struct Notice {
    pub title: String,
    pub html: String,
}

/// The notice with this name, stating the limits this server is configured with.
pub fn get(slug: &str, cfg: &Config) -> Option<Notice> {
    match slug {
        "about" => Some(render(&fill(ABOUT, cfg))),
        "licenses" => Some(render(LICENSES)),
        _ => None,
    }
}

fn fill(text: &str, cfg: &Config) -> String {
    [
        ("brand", cfg.brand.clone()),
        ("session_days", cfg.session_days.to_string()),
        ("log_retention_days", cfg.log_retention_days.to_string()),
        ("pdf_cache_days", cfg.pdf_cache_days.to_string()),
        ("inactive_account_days", cfg.inactive_account_days.to_string()),
    ]
    .iter()
    .fold(text.to_owned(), |text, (name, value)| text.replace(&format!("{{{{{name}}}}}"), value))
}

/// Renders Markdown that opens with a `title: "..."` header between two `---` lines.
fn render(text: &str) -> Notice {
    let (header, body) = text.trim_start_matches("---").split_once("\n---").unwrap_or(("", text));
    let title = header.trim().trim_start_matches("title:").trim().trim_matches('"').to_owned();
    let mut page = String::new();
    html::push_html(&mut page, Parser::new_ext(body, Options::ENABLE_TABLES));
    Notice { title, html: page }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn notices_render_with_the_configured_limits() {
        let cfg = Config::load(&|name| (name == "SESSION_DAYS").then(|| "14".to_owned())).unwrap();
        let about = get("about", &cfg).unwrap();
        assert_eq!(about.title, "About");
        assert!(about.html.contains("for 14 days") && about.html.contains("Tractate is a personal experiment"));
        assert!(!about.html.contains("{{"), "a placeholder was left unfilled");

        let licenses = get("licenses", &cfg).unwrap();
        assert_eq!(licenses.title, "Open-source licenses");
        assert!(licenses.html.contains("<table>"));
        assert!(get("terms", &cfg).is_none());
    }
}
