//! A paper in other file formats. PDF comes from TeX; word-processor and web
//! formats come from pandoc, which is never given access to the server's files.

use std::io::Write;
use std::path::Path;
use std::process::Stdio;
use std::sync::OnceLock;
use std::time::Duration;

use serde_json::{Value, json};
use tokio::process::Command;

use crate::error::{ApiResult, AppError};
use crate::models::{Author, PaperSummary, VersionFull};
use crate::state::AppState;
use crate::store::StoredSource;

const PANDOC_TIMEOUT: Duration = Duration::from_secs(60);
/// The only document metadata passed on to pandoc's writers; some other keys name files to read.
const META_KEYS: [&str; 5] = ["title", "subtitle", "author", "date", "abstract"];
const AI_MARKER: &str = r"\aistatement{";
/// Markdown that any renderer reads: citations written out, no pandoc-only attribute syntax.
const PLAIN_MARKDOWN: &str =
    "markdown-citations-fenced_divs-native_divs-bracketed_spans-native_spans-header_attributes-raw_html";
const FIGURE_OMITTED: &str = "(figure omitted)";

pub struct Format {
    pub id: &'static str,
    mime: &'static str,
    /// The pandoc writer, for formats pandoc produces.
    writer: Option<&'static str>,
    /// Whether that writer works in pandoc's sandbox. The others need its data files.
    sandboxed: bool,
}

const fn native(id: &'static str, mime: &'static str) -> Format {
    Format { id, mime, writer: None, sandboxed: true }
}

const fn pandoc(id: &'static str, mime: &'static str, writer: &'static str, sandboxed: bool) -> Format {
    Format { id, mime, writer: Some(writer), sandboxed }
}

pub const FORMATS: [Format; 12] = [
    native("pdf", "application/pdf"),
    native("tex", "application/x-tex"),
    native("bib", "application/x-bibtex"),
    native("zip", "application/zip"),
    native("json", "application/json"),
    pandoc("docx", "application/vnd.openxmlformats-officedocument.wordprocessingml.document", "docx", false),
    pandoc("odt", "application/vnd.oasis.opendocument.text", "odt", false),
    pandoc("html", "text/html; charset=utf-8", "html5", true),
    pandoc("md", "text/markdown; charset=utf-8", PLAIN_MARKDOWN, true),
    pandoc("txt", "text/plain; charset=utf-8", "plain", true),
    pandoc("epub", "application/epub+zip", "epub3", false),
    pandoc("rtf", "application/rtf", "rtf", true),
];

impl Format {
    pub fn find(id: &str) -> Option<&'static Self> {
        FORMATS.iter().find(|f| f.id == id)
    }

    pub fn available(&self) -> bool {
        static HAS_PANDOC: OnceLock<bool> = OnceLock::new();
        self.writer.is_none()
            || *HAS_PANDOC.get_or_init(|| {
                std::process::Command::new("pandoc")
                    .arg("--version")
                    .stdout(Stdio::null())
                    .stderr(Stdio::null())
                    .status()
                    .is_ok_and(|s| s.success())
            })
    }
}

pub struct Exported {
    pub bytes: Vec<u8>,
    pub mime: &'static str,
    pub filename: String,
}

/// Everything about one version of a paper that an export may include.
pub struct Paper<'a> {
    pub summary: &'a PaperSummary,
    pub version: &'a VersionFull,
    pub authors: &'a [Author],
    pub sources: &'a [StoredSource],
}

pub async fn export(app: &AppState, paper: &Paper<'_>, format: &'static Format) -> ApiResult<Exported> {
    if !format.available() {
        return Err(AppError::Unavailable(format!("This server cannot produce {} files.", format.id)));
    }
    let (tex, bib) = (&paper.version.tex, &paper.version.bib);
    let bytes = match (format.id, format.writer) {
        ("tex", _) => tex.clone().into_bytes(),
        ("bib", _) => bib.clone().into_bytes(),
        ("json", _) => serde_json::to_vec_pretty(&as_json(app, paper)).map_err(anyhow::Error::from)?,
        ("pdf", _) => pdf(app, tex, bib).await?,
        ("zip", _) => zip(tex, bib, pdf(app, tex, bib).await.ok(), &app.cfg.brand)?,
        (_, Some(writer)) => convert(tex, bib, &paper.version.version.created_at, writer, format).await?,
        _ => return Err(AppError::bad("Unknown export format.")),
    };
    let stem: String = tex::doc::slugify(&paper.summary.title).chars().take(60).collect();
    Ok(Exported { bytes, mime: format.mime, filename: format!("{stem}.{}", format.id) })
}

pub async fn pdf(app: &AppState, tex: &str, bib: &str) -> ApiResult<Vec<u8>> {
    let out = app.compiler.compile(tex, bib).await;
    out.pdf.ok_or_else(|| {
        let first = out.errors.first().map_or("no error was reported".to_owned(), |e| match e.line {
            Some(line) => format!("line {line}: {}", e.message),
            None => e.message.clone(),
        });
        AppError::Unprocessable(format!("The paper does not compile ({first})."))
    })
}

fn as_json(app: &AppState, paper: &Paper<'_>) -> Value {
    let v = paper.version;
    json!({
        "generator": app.cfg.brand,
        "ai_generated": paper.authors.iter().any(|a| a.kind == "agent"),
        "paper": { "title": paper.summary.title, "thesis": paper.summary.thesis },
        "version": { "seq": v.version.seq, "created_at": v.version.created_at, "message": v.version.message },
        "authors": paper.authors,
        "tex": v.tex,
        "bib": v.bib,
        "attribution": v.spans,
        "sources": paper.sources.iter().map(|s| json!({ "record": s.source, "finding": s.finding })).collect::<Vec<_>>(),
    })
}

fn zip(tex: &str, bib: &str, pdf: Option<Vec<u8>>, brand: &str) -> ApiResult<Vec<u8>> {
    let ai_note = if tex.contains(AI_MARKER) {
        "\nThis paper contains AI-generated text; see its AI-generation statement.\n"
    } else {
        ""
    };
    let readme = format!(
        "Exported from {brand}.\n\nmain.tex        the paper's LaTeX source\nreferences.bib  its bibliography\n\
         main.pdf        the compiled paper (absent if the source did not compile)\n\n\
         To build the PDF yourself: latexmk -pdf main.tex\n{ai_note}"
    );
    let mut archive = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
    let options = zip::write::SimpleFileOptions::default();
    let files = [
        ("main.tex", Some(tex.as_bytes())),
        ("references.bib", Some(bib.as_bytes())),
        ("main.pdf", pdf.as_deref()),
        ("README.txt", Some(readme.as_bytes())),
    ];
    for (name, contents) in files {
        if let Some(contents) = contents {
            archive.start_file(name, options).map_err(anyhow::Error::from)?;
            archive.write_all(contents).map_err(anyhow::Error::from)?;
        }
    }
    Ok(archive.finish().map_err(anyhow::Error::from)?.into_inner())
}

/// LaTeX to another format in two steps. Reading the source is sandboxed, so `\input` and the
/// like cannot reach the server's files; the parsed document then has its images and unknown
/// metadata removed before a writer that needs disk access sees it.
async fn convert(tex: &str, bib: &str, created_at: &str, writer: &str, format: &Format) -> ApiResult<Vec<u8>> {
    let dir = tempfile::tempdir().map_err(anyhow::Error::from)?;
    let date = created_at.split('T').next().unwrap_or(created_at);
    tokio::fs::write(dir.path().join("main.tex"), tex.replace(r"\today", date)).await.map_err(anyhow::Error::from)?;
    tokio::fs::write(dir.path().join("references.bib"), bib).await.map_err(anyhow::Error::from)?;

    let read = [
        "main.tex",
        "--from=latex",
        "--to=json",
        "--citeproc",
        "--bibliography=references.bib",
        "--metadata=reference-section-title:References",
        "--sandbox",
        "--output=parsed.json",
    ];
    run_pandoc(dir.path(), &read).await?;
    let parsed = tokio::fs::read(dir.path().join("parsed.json")).await.map_err(anyhow::Error::from)?;
    let mut document: Value = serde_json::from_slice(&parsed).map_err(anyhow::Error::from)?;
    make_inert(&mut document);
    tokio::fs::write(dir.path().join("clean.json"), document.to_string()).await.map_err(anyhow::Error::from)?;

    let output = format!("--output=out.{}", format.id);
    let to = format!("--to={writer}");
    let mut write = vec!["clean.json", "--from=json", &to, "--standalone", "--mathml", &output];
    if format.sandboxed {
        write.push("--sandbox");
    }
    if tex.contains(AI_MARKER) {
        write.push("--metadata=keywords:AI-generated text");
    }
    run_pandoc(dir.path(), &write).await?;
    Ok(tokio::fs::read(dir.path().join(format!("out.{}", format.id))).await.map_err(anyhow::Error::from)?)
}

async fn run_pandoc(dir: &Path, args: &[&str]) -> ApiResult<()> {
    let child = Command::new("pandoc")
        .args(args)
        .current_dir(dir)
        .env_clear()
        .env("PATH", "/usr/local/bin:/usr/bin:/bin")
        .env("HOME", dir)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .kill_on_drop(true)
        .output();
    let output = tokio::time::timeout(PANDOC_TIMEOUT, child)
        .await
        .map_err(|_| AppError::Unprocessable("The conversion took too long and was stopped.".into()))?
        .map_err(anyhow::Error::from)?;
    if output.status.success() {
        return Ok(());
    }
    let reason = String::from_utf8_lossy(&output.stderr);
    let reason = reason.lines().find(|l| !l.starts_with("[WARNING]")).unwrap_or("unknown error");
    Err(AppError::Unprocessable(format!("The paper could not be converted ({}).", reason.trim())))
}

/// Removes what could make a writer read a file: images become a placeholder, and
/// metadata is cut down to the fields a paper has.
fn make_inert(node: &mut Value) {
    if let Some(meta) = node.get_mut("meta").and_then(Value::as_object_mut) {
        meta.retain(|key, _| META_KEYS.contains(&key.as_str()));
    }
    strip_images(node);
}

fn strip_images(node: &mut Value) {
    match node {
        Value::Object(map) => {
            if map.get("t").and_then(Value::as_str) == Some("Image") {
                *node = json!({ "t": "Str", "c": FIGURE_OMITTED });
            } else {
                map.values_mut().for_each(strip_images);
            }
        }
        Value::Array(items) => items.iter_mut().for_each(strip_images),
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const TEX: &str = r"\documentclass{article}
\usepackage[round]{natbib}
\newcommand{\aistatement}[1]{\section*{AI-generation statement}#1}
\title{Trees \& Graphs}
\date{\today}
\begin{document}
\maketitle
\begin{abstract}
Short abstract.
\end{abstract}
\section{Introduction}\label{sec:intro}
Depth helps \citep{lecun2015}. \input{/etc/hostname} \includegraphics{/etc/hostname}

\aistatement{Generated by AI models.}

\bibliographystyle{plainnat}
\bibliography{references}
\end{document}
";
    const BIB: &str = "@article{lecun2015,\n  title = {Deep learning},\n  author = {LeCun, Yann and Bengio, Yoshua},\n  \
                       journal = {Nature},\n  year = {2015}\n}\n";

    fn pandoc_missing() -> bool {
        !Format::find("docx").unwrap().available()
    }

    #[test]
    fn formats_are_unique_and_found_by_id() {
        let mut ids: Vec<&str> = FORMATS.iter().map(|f| f.id).collect();
        ids.sort_unstable();
        ids.dedup();
        assert_eq!(ids.len(), FORMATS.len());
        assert_eq!(Format::find("md").unwrap().writer, Some(PLAIN_MARKDOWN));
        assert!(Format::find("pdf").unwrap().available());
        assert!(Format::find("exe").is_none());
    }

    #[test]
    fn images_and_unknown_metadata_are_removed() {
        let mut doc = json!({
            "meta": { "title": {}, "cover-image": {}, "css": {} },
            "blocks": [{ "t": "Para", "c": [
                { "t": "Image", "c": [["", [], []], [{ "t": "Str", "c": "alt" }], ["/etc/passwd", ""]] },
                { "t": "Emph", "c": [{ "t": "Image", "c": [["", [], []], [], ["x.png", ""]] }] },
            ] }],
        });
        make_inert(&mut doc);
        let text = doc.to_string();
        assert!(!text.contains("Image") && !text.contains("/etc/passwd") && !text.contains("cover-image"));
        assert_eq!(doc["blocks"][0]["c"][0], json!({ "t": "Str", "c": FIGURE_OMITTED }));
        assert_eq!(doc["meta"].as_object().unwrap().len(), 1);
    }

    #[tokio::test]
    async fn markdown_keeps_citations_the_ai_statement_and_the_date() {
        if pandoc_missing() {
            return;
        }
        let md =
            convert(TEX, BIB, "2026-12-22T08:00:00.000Z", PLAIN_MARKDOWN, Format::find("md").unwrap()).await.unwrap();
        let md = String::from_utf8(md).unwrap();
        assert!(md.contains("(LeCun and Bengio 2015)") && md.contains("# References\n\nLeCun, Yann"), "{md}");
        assert!(md.contains("# AI-generation statement") && md.contains("date: 2026-12-22"));
        assert!(md.contains("keywords: AI-generated text") && md.contains(FIGURE_OMITTED));
        assert!(!md.contains("bibliography:") && !md.contains("/etc/hostname"));
    }

    #[tokio::test]
    async fn word_export_cannot_embed_server_files() {
        if pandoc_missing() {
            return;
        }
        let docx = convert(TEX, BIB, "2026-12-22T08:00:00.000Z", "docx", Format::find("docx").unwrap()).await.unwrap();
        let mut archive = zip::ZipArchive::new(std::io::Cursor::new(docx)).unwrap();
        let names: Vec<String> = archive.file_names().map(|name| name.unwrap().into_owned()).collect();
        assert!(names.iter().any(|n| n == "word/document.xml"));
        assert!(!names.iter().any(|n| n.starts_with("word/media/")), "an image was embedded: {names:?}");
        let mut body = String::new();
        std::io::Read::read_to_string(&mut archive.by_name("word/document.xml").unwrap(), &mut body).unwrap();
        let hostname = std::fs::read_to_string("/etc/hostname").unwrap_or_default();
        assert!(body.contains("LeCun, Yann") && body.contains("AI-generation statement"));
        assert!(hostname.trim().is_empty() || !body.contains(&format!(">{}<", hostname.trim())));
    }

    #[test]
    fn zip_holds_source_bibliography_and_readme() {
        let bytes = zip(TEX, BIB, None, "Brand").unwrap();
        let mut archive = zip::ZipArchive::new(std::io::Cursor::new(bytes)).unwrap();
        let mut names: Vec<String> = archive.file_names().map(|name| name.unwrap().into_owned()).collect();
        names.sort();
        assert_eq!(names, ["README.txt", "main.tex", "references.bib"]);
        let mut readme = String::new();
        std::io::Read::read_to_string(&mut archive.by_name("README.txt").unwrap(), &mut readme).unwrap();
        assert!(readme.contains("Exported from Brand") && readme.contains("AI-generated text"));
        let with_pdf = zip(TEX, BIB, Some(vec![1, 2, 3]), "Brand").unwrap();
        assert_eq!(zip::ZipArchive::new(std::io::Cursor::new(with_pdf)).unwrap().len(), 4);
    }
}
