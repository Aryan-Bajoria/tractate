//! A paper in other file formats. PDF comes from TeX; word-processor and web
//! formats come from pandoc, which is never given access to the server's files.

use std::io::Write;
use std::path::Path;
use std::process::Stdio;
use std::sync::OnceLock;
use std::time::Duration;

use serde_json::{Value, json};

use crate::error::{ApiResult, AppError};
use crate::models::{Author, PaperSummary, VersionFull};
use crate::state::AppState;
use crate::store::StoredSource;
use tex::blame::Span;
use tex::sandbox::{CONSOLE, MAX_FILE_BYTES, Sandbox, read_output};

const PANDOC: &str = "pandoc";
const PANDOC_TIMEOUT: Duration = Duration::from_secs(60);
/// The parsed form of a paper is a few hundred kilobytes. It is held in memory about thirty times over while
/// it is cleaned, so a document written to balloon when parsed is refused instead.
const MAX_PARSED_BYTES: u64 = 4 << 20;
/// The only document metadata passed on to pandoc's writers; some other keys name files to read.
const META_KEYS: [&str; 5] = ["title", "subtitle", "author", "date", "abstract"];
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

    /// Whether this server can produce the format: conversions need pandoc and a sandbox to run it in.
    pub fn available(&self, app: &AppState) -> bool {
        self.writer.is_none() || (app.sandbox.is_some() && has_pandoc())
    }
}

fn has_pandoc() -> bool {
    static HAS_PANDOC: OnceLock<bool> = OnceLock::new();
    *HAS_PANDOC.get_or_init(|| {
        std::process::Command::new(PANDOC)
            .arg("--version")
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .is_ok_and(|s| s.success())
    })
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

/// Whether any text of a version is attributed to a model.
fn has_ai_text(authors: &[Author], spans: &[Span]) -> bool {
    let is_model = |idx: u32| authors.iter().any(|a| a.idx == i64::from(idx) && a.kind == "agent");
    spans.iter().any(|&(author, len)| len > 0 && is_model(author))
}

pub async fn export(app: &AppState, paper: &Paper<'_>, format: &'static Format) -> ApiResult<Exported> {
    let unavailable = || AppError::Unavailable(format!("This server cannot produce {} files.", format.id));
    if !format.available(app) {
        return Err(unavailable());
    }
    let (tex, bib) = (&paper.version.tex, &paper.version.bib);
    let ai = has_ai_text(paper.authors, &paper.version.spans);
    let bytes = match (format.id, format.writer) {
        ("tex", _) => tex.clone().into_bytes(),
        ("bib", _) => bib.clone().into_bytes(),
        ("json", _) => serde_json::to_vec_pretty(&as_json(app, paper)).map_err(anyhow::Error::from)?,
        ("pdf", _) => pdf(app, tex, bib).await?,
        ("zip", _) => zip(tex, bib, pdf(app, tex, bib).await.ok(), &app.cfg.brand, ai)?,
        (_, Some(writer)) => {
            let sandbox = app.sandbox.ok_or_else(unavailable)?;
            let _slot = app.conversions.acquire().await.map_err(anyhow::Error::from)?;
            let source = Source { tex, bib, created_at: &paper.version.version.created_at, ai };
            convert(sandbox, &source, writer, format).await?
        }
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
        "ai_generated": has_ai_text(paper.authors, &v.spans),
        "paper": { "title": paper.summary.title, "thesis": paper.summary.thesis },
        "version": { "seq": v.version.seq, "created_at": v.version.created_at, "message": v.version.message },
        "authors": paper.authors,
        "tex": v.tex,
        "bib": v.bib,
        "attribution": v.spans,
        "sources": paper.sources.iter().map(|s| json!({ "record": s.source, "finding": s.finding })).collect::<Vec<_>>(),
    })
}

fn zip(tex: &str, bib: &str, pdf: Option<Vec<u8>>, brand: &str, ai: bool) -> ApiResult<Vec<u8>> {
    let ai_note = if ai { "\nThis paper contains AI-generated text; see its AI-generation statement.\n" } else { "" };
    let readme = format!(
        "Exported from {brand}.\n\nmain.tex        the paper's LaTeX source\nreferences.bib  its bibliography\n\
         main.pdf        the compiled paper (absent if the source did not compile)\n\n\
         To build the PDF yourself, run pdflatex main, bibtex main, then pdflatex main twice.\n{ai_note}"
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
/// What pandoc converts: one version's source, its date, and whether models wrote any of it.
struct Source<'a> {
    tex: &'a str,
    bib: &'a str,
    created_at: &'a str,
    ai: bool,
}

async fn convert(sandbox: Sandbox, source: &Source<'_>, writer: &str, format: &Format) -> ApiResult<Vec<u8>> {
    let Source { tex, bib, created_at, ai } = *source;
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
    run_pandoc(sandbox, dir.path(), &read).await?;
    let parsed = produced(dir.path(), "parsed.json", MAX_PARSED_BYTES).await?;
    let clean = inert(&parsed).map_err(anyhow::Error::from)?;
    drop(parsed);
    tokio::fs::write(dir.path().join("clean.json"), clean).await.map_err(anyhow::Error::from)?;

    let output = format!("--output=out.{}", format.id);
    let to = format!("--to={writer}");
    let mut write = vec!["clean.json", "--from=json", &to, "--standalone", "--mathml", &output];
    if format.sandboxed {
        write.push("--sandbox");
    }
    if ai {
        write.push("--metadata=keywords:AI-generated text");
    }
    run_pandoc(sandbox, dir.path(), &write).await?;
    produced(dir.path(), &format!("out.{}", format.id), MAX_FILE_BYTES).await
}

/// A file pandoc wrote, unless it is larger than a paper can honestly need.
async fn produced(dir: &Path, name: &str, max: u64) -> ApiResult<Vec<u8>> {
    read_output(dir, name, max).await.map_err(|e| match e.kind() {
        std::io::ErrorKind::FileTooLarge => AppError::Unprocessable("The paper is too large to convert.".into()),
        _ => anyhow::Error::from(e).into(),
    })
}

async fn run_pandoc(sandbox: Sandbox, dir: &Path, args: &[&str]) -> ApiResult<()> {
    let argv: Vec<&str> = std::iter::once(PANDOC).chain(args.iter().copied()).collect();
    match sandbox.run(dir, &argv, &[], PANDOC_TIMEOUT).await.map_err(anyhow::Error::msg)? {
        Some(0) => Ok(()),
        None => Err(AppError::Unprocessable("The conversion took too long or grew too large and was stopped.".into())),
        Some(_) => {
            let console = tokio::fs::read(dir.join(CONSOLE)).await.unwrap_or_default();
            let console = String::from_utf8_lossy(&console);
            let reason = console.lines().rfind(|l| !l.trim().is_empty() && !l.starts_with("[WARNING]"));
            let reason: String = reason.unwrap_or("unknown error").trim().chars().take(300).collect();
            Err(AppError::Unprocessable(format!("The paper could not be converted ({reason}).")))
        }
    }
}

/// The parsed document with only known metadata and nothing a writer would act on.
fn inert(parsed: &[u8]) -> serde_json::Result<String> {
    let mut document: Value = serde_json::from_slice(parsed)?;
    if let Some(meta) = document.get_mut("meta").and_then(Value::as_object_mut) {
        meta.retain(|key, _| META_KEYS.contains(&key.as_str()));
    }
    strip_active(&mut document);
    Ok(document.to_string())
}

/// Replaces what a writer would act on: images, which it would fetch, and raw markup, which it would copy
/// through or, for HTML in an EPUB, follow to the files it names.
fn strip_active(node: &mut Value) {
    match node {
        Value::Object(map) => match map.get("t").and_then(Value::as_str) {
            Some("Image") => *node = json!({ "t": "Str", "c": FIGURE_OMITTED }),
            Some("RawInline") => *node = json!({ "t": "Str", "c": "" }),
            Some("RawBlock") => *node = json!({ "t": "Para", "c": [] }),
            _ => map.values_mut().for_each(strip_active),
        },
        Value::Array(items) => items.iter_mut().for_each(strip_active),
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

    /// Where conversions can run in this test environment, if they can.
    fn sandbox() -> Option<Sandbox> {
        let sandbox = Sandbox::detect(false).filter(|_| has_pandoc());
        if sandbox.is_none() {
            eprintln!("skipped: pandoc is missing or cannot be confined here");
        }
        sandbox
    }

    #[test]
    fn formats_are_unique_and_found_by_id() {
        let mut ids: Vec<&str> = FORMATS.iter().map(|f| f.id).collect();
        ids.sort_unstable();
        ids.dedup();
        assert_eq!(ids.len(), FORMATS.len());
        assert_eq!(Format::find("md").unwrap().writer, Some(PLAIN_MARKDOWN));
        assert!(Format::find("exe").is_none());
    }

    #[test]
    fn images_and_unknown_metadata_are_removed() {
        let parsed = json!({
            "meta": { "title": {}, "cover-image": {}, "css": {} },
            "blocks": [{ "t": "Para", "c": [
                { "t": "Image", "c": [["", [], []], [{ "t": "Str", "c": "alt" }], ["/etc/passwd", ""]] },
                { "t": "Emph", "c": [{ "t": "Image", "c": [["", [], []], [], ["x.png", ""]] }] },
                { "t": "RawInline", "c": ["html", "<img src=\"/etc/hostname\" />"] },
            ] }, { "t": "RawBlock", "c": ["html", "<img src=\"/etc/hostname\" />"] }],
        });
        let text = inert(parsed.to_string().as_bytes()).unwrap();
        let doc: Value = serde_json::from_str(&text).unwrap();
        assert!(!text.contains("Image") && !text.contains("/etc/passwd") && !text.contains("cover-image"));
        assert!(!text.contains("Raw") && !text.contains("/etc/hostname"), "raw markup is dropped: {text}");
        assert_eq!(doc["blocks"][1], json!({ "t": "Para", "c": [] }));
        assert_eq!(doc["blocks"][0]["c"][0], json!({ "t": "Str", "c": FIGURE_OMITTED }));
        assert_eq!(doc["meta"].as_object().unwrap().len(), 1);
    }

    fn source(ai: bool) -> Source<'static> {
        Source { tex: TEX, bib: BIB, created_at: "2026-12-22T08:00:00.000Z", ai }
    }

    #[tokio::test]
    async fn markdown_keeps_citations_the_ai_statement_and_the_date() {
        let Some(sandbox) = sandbox() else { return };
        let markdown = Format::find("md").unwrap();
        let md = String::from_utf8(convert(sandbox, &source(true), PLAIN_MARKDOWN, markdown).await.unwrap()).unwrap();
        assert!(md.contains("(LeCun and Bengio 2015)") && md.contains("# References\n\nLeCun, Yann"), "{md}");
        assert!(md.contains("# AI-generation statement") && md.contains("date: 2026-12-22"));
        assert!(md.contains("keywords: AI-generated text") && md.contains(FIGURE_OMITTED));
        assert!(!md.contains("bibliography:") && !md.contains("/etc/hostname"));

        let by_hand = convert(sandbox, &source(false), PLAIN_MARKDOWN, markdown).await.unwrap();
        assert!(!String::from_utf8(by_hand).unwrap().contains("keywords: AI-generated text"));
    }

    #[tokio::test]
    async fn a_paper_that_balloons_when_parsed_is_refused() {
        let Some(sandbox) = sandbox() else { return };
        let repeat = |name: char, of: char| format!("\\newcommand{{\\{name}}}{{{}}}\n", format!("\\{of}").repeat(10));
        let tex = format!(
            "\\documentclass{{article}}\n\\newcommand{{\\a}}{{x x x x x x x x x x }}\n{}{}{}\\begin{{document}}\n{}\n\\end{{document}}\n",
            repeat('b', 'a'),
            repeat('c', 'b'),
            repeat('d', 'c'),
            "\\d".repeat(30),
        );
        let source = Source { tex: &tex, ..source(false) };
        let refused = convert(sandbox, &source, PLAIN_MARKDOWN, Format::find("md").unwrap()).await.unwrap_err();
        assert!(matches!(&refused, AppError::Unprocessable(why) if why.contains("too large")), "{refused:?}");
    }

    #[tokio::test]
    async fn word_export_cannot_embed_server_files() {
        let Some(sandbox) = sandbox() else { return };
        let docx = convert(sandbox, &source(true), "docx", Format::find("docx").unwrap()).await.unwrap();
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
        let bytes = zip(TEX, BIB, None, "Brand", true).unwrap();
        let mut archive = zip::ZipArchive::new(std::io::Cursor::new(bytes)).unwrap();
        let mut names: Vec<String> = archive.file_names().map(|name| name.unwrap().into_owned()).collect();
        names.sort();
        assert_eq!(names, ["README.txt", "main.tex", "references.bib"]);
        let mut readme = String::new();
        std::io::Read::read_to_string(&mut archive.by_name("README.txt").unwrap(), &mut readme).unwrap();
        assert!(readme.contains("Exported from Brand") && readme.contains("AI-generated text"));
        let with_pdf = zip(TEX, BIB, Some(vec![1, 2, 3]), "Brand", false).unwrap();
        assert_eq!(zip::ZipArchive::new(std::io::Cursor::new(with_pdf)).unwrap().len(), 4);
    }

    #[test]
    fn a_version_is_ai_marked_only_if_a_model_wrote_some_of_it() {
        let author = |idx, kind: &str| Author { idx, kind: kind.into(), label: kind.into(), model: None };
        let authors = [author(0, "system"), author(1, "agent"), author(2, "human")];
        let marked = |spans: &[Span]| has_ai_text(&authors, spans);
        assert!(marked(&[(0, 10), (1, 5), (2, 3)]));
        assert!(!marked(&[(0, 10), (2, 3)]));
        assert!(!marked(&[(1, 0), (2, 3)]), "a model with no text left does not count");
    }
}
