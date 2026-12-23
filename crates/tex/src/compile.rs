//! PDF compilation with the locally installed pdfTeX and BibTeX, run in a throwaway directory inside the
//! [`Sandbox`]. Each program is started directly with fixed arguments. Build drivers such as latexmk are not
//! used: they pass file names found in the document to a shell.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{Duration, Instant};

use serde::Serialize;
use sha2::{Digest, Sha256};
use tokio::sync::Semaphore;

use crate::sandbox::{CONSOLE, Sandbox, read_output};

const MAIN: &str = "main.tex";
const BIB: &str = "references.bib";
const ENGINE: &str = "pdflatex";
const PDFLATEX: [&str; 8] = [
    ENGINE,
    "-interaction=nonstopmode",
    "-file-line-error",
    "-no-shell-escape",
    // A missing font or file is an error, not a reason to run a generator script.
    "-no-mktex=tex",
    "-no-mktex=tfm",
    "-no-mktex=pk",
    MAIN,
];
const BIBTEX: [&str; 2] = ["bibtex", "main"];
const ENV: [(&str, &str); 9] = [
    // TeX may only read and write below its working directory.
    ("openin_any", "p"),
    ("openout_any", "p"),
    ("MKTEXTFM", "0"),
    ("MKTEXPK", "0"),
    ("MKTEXTEX", "0"),
    // One log line per message, so file:line:error lines are never wrapped.
    ("max_print_line", "1000"),
    ("error_line", "254"),
    ("half_error_line", "238"),
    // BibTeX's default of 500 characters cuts a long list of authors off in the middle of a command.
    ("ent_str_size", "20000"),
];
const MAX_ERRORS: usize = 20;
const LOG_TAIL: usize = 6000;
/// How long a source that had to be stopped is refused without running it again.
const REMEMBER_STOPPED: Duration = Duration::from_secs(600);
const MAX_REMEMBERED: usize = 256;
/// A paper is a few hundred kilobytes; a PDF beyond this was built to fill the disk.
const MAX_PDF_BYTES: u64 = 20 << 20;
const MAX_LOG_BYTES: u64 = 8 << 20;
/// Finished PDFs kept on disk; the least recently built are removed first.
const MAX_CACHE_BYTES: u64 = 1 << 30;
const PARTIAL: &str = "partial";

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct CompileError {
    /// 1-based line in the source, when the engine reported one.
    pub line: Option<u32>,
    pub message: String,
}

impl CompileError {
    fn general(message: impl Into<String>) -> Self {
        Self { line: None, message: message.into() }
    }
}

#[derive(Debug, Clone, Default)]
pub struct Output {
    pub pdf: Option<Vec<u8>>,
    pub errors: Vec<CompileError>,
    /// Tail of the engine log.
    pub log: String,
    pub ms: u64,
}

pub struct Compiler {
    /// The sandbox to build in, or why nothing can be built.
    sandbox: Result<Sandbox, &'static str>,
    timeout: Duration,
    slots: Semaphore,
    cache: Option<PathBuf>,
    stopped: Mutex<HashMap<String, Instant>>,
}

impl Compiler {
    /// `sandbox` is `None` when programs cannot be confined here. `cache` is a directory for finished PDFs,
    /// keyed by content.
    pub fn new(sandbox: Option<Sandbox>, cache: Option<PathBuf>, timeout: Duration, parallel: usize) -> Self {
        let installed = |program: &str| {
            std::env::var_os("PATH").is_some_and(|path| std::env::split_paths(&path).any(|d| d.join(program).is_file()))
        };
        let sandbox = match sandbox {
            _ if !(installed(ENGINE) && installed(BIBTEX[0])) => {
                Err("pdflatex and bibtex are not installed on this server.")
            }
            None => Err("This server cannot confine the TeX engine, so PDF builds are switched off."),
            Some(sandbox) => Ok(sandbox),
        };
        Self { sandbox, timeout, slots: Semaphore::new(parallel.max(1)), cache, stopped: Mutex::default() }
    }

    /// Why no PDF can be built on this server, if none can.
    pub fn problem(&self) -> Option<&'static str> {
        self.sandbox.err()
    }

    pub fn engine(&self) -> Option<&'static str> {
        self.sandbox.is_ok().then_some(ENGINE)
    }

    /// Compiles a document and its bibliography to PDF. Never fails outright:
    /// problems are reported in `errors`.
    pub async fn compile(&self, tex: &str, bib: &str) -> Output {
        let failed = |message: String| Output { errors: vec![CompileError::general(message)], ..Output::default() };
        if let Some(problem) = self.problem() {
            return failed(problem.to_owned());
        }
        let key = content_key(tex, bib);
        let cached = self.cache.as_ref().map(|dir| dir.join(format!("{key}.pdf")));
        if let Some(path) = &cached
            && let Ok(pdf) = tokio::fs::read(path).await
        {
            return Output { pdf: Some(pdf), ..Output::default() };
        }
        if self.was_stopped(&key) {
            return failed(self.stopped_message());
        }
        let started = Instant::now();
        let steps = [&PDFLATEX[..], &BIBTEX, &PDFLATEX, &PDFLATEX];
        let mut out = match self.run(&steps, tex, bib, true).await {
            Ok(Some(out)) => out,
            Ok(None) => {
                self.remember_stopped(key);
                failed(self.stopped_message())
            }
            Err(e) => failed(e),
        };
        out.ms = started.elapsed().as_millis() as u64;
        if let (Some(path), Some(pdf)) = (&cached, &out.pdf) {
            let (path, pdf) = (path.clone(), pdf.clone());
            match tokio::task::spawn_blocking(move || store(&path, &pdf, MAX_CACHE_BYTES)).await {
                Ok(Ok(())) => {}
                Ok(Err(e)) => tracing::warn!("could not cache PDF: {e}"),
                Err(e) => tracing::warn!("could not cache PDF: {e}"),
            }
        }
        out
    }

    /// Deletes the cached PDF of this source, if there is one.
    pub async fn evict(&self, tex: &str, bib: &str) {
        if let Some(dir) = &self.cache {
            let _ = tokio::fs::remove_file(dir.join(format!("{}.pdf", content_key(tex, bib)))).await;
        }
    }

    /// Fast syntax check of one section body under the document's preamble.
    /// Line numbers are relative to `body`. Empty when nothing can be built here.
    pub async fn check_body(&self, preamble: &str, body: &str) -> Vec<CompileError> {
        if self.problem().is_some() {
            return Vec::new();
        }
        let head = format!("{preamble}\n\\begin{{document}}\n");
        let offset = head.lines().count() as u32;
        let tex = format!("{head}{body}\n\\end{{document}}\n");
        let mut draft = PDFLATEX.to_vec();
        draft.insert(1, "-draftmode");
        let mut errors = match self.run(&[&draft], &tex, "", false).await {
            Ok(Some(out)) => out.errors,
            Ok(None) => vec![CompileError::general(self.stopped_message())],
            Err(e) => vec![CompileError::general(e)],
        };
        for e in &mut errors {
            e.line = e.line.map(|l| l.saturating_sub(offset).max(1));
        }
        errors
    }

    fn stopped_message(&self) -> String {
        format!("Compilation was stopped: it took more than {} seconds or wrote too much.", self.timeout.as_secs())
    }

    fn was_stopped(&self, key: &str) -> bool {
        self.stopped.lock().unwrap().get(key).is_some_and(|at| at.elapsed() < REMEMBER_STOPPED)
    }

    fn remember_stopped(&self, key: String) {
        let mut stopped = self.stopped.lock().unwrap();
        stopped.retain(|_, at| at.elapsed() < REMEMBER_STOPPED);
        if stopped.len() >= MAX_REMEMBERED {
            stopped.clear();
        }
        stopped.insert(key, Instant::now());
    }

    /// Runs the steps in a fresh directory, all within one `timeout`. `Ok(None)` means a step had to be stopped.
    async fn run(&self, steps: &[&[&str]], tex: &str, bib: &str, want_pdf: bool) -> Result<Option<Output>, String> {
        let sandbox = self.sandbox?;
        let _slot = self.slots.acquire().await.map_err(|e| e.to_string())?;
        let dir = tempfile::tempdir().map_err(|e| format!("could not create a work directory: {e}"))?;
        let io = |e: std::io::Error| format!("could not write the source files: {e}");
        tokio::fs::write(dir.path().join(MAIN), tex).await.map_err(io)?;
        tokio::fs::write(dir.path().join(BIB), bib).await.map_err(io)?;

        let deadline = Instant::now() + self.timeout;
        let mut failed = false;
        for argv in steps {
            let left = deadline.saturating_duration_since(Instant::now());
            if left.is_zero() {
                return Ok(None);
            }
            match sandbox.run(dir.path(), argv, &ENV, left).await? {
                // BibTeX exits 1 for warnings; only pdfTeX decides success.
                Some(0) => {}
                Some(_) if argv[0] == BIBTEX[0] => {}
                Some(_) => failed = true,
                None => return Ok(None),
            }
            if failed {
                break;
            }
        }

        let work = dir.path();
        let read = |name: &'static str| async move {
            let text = read_output(work, name, MAX_LOG_BYTES).await;
            text.map(|b| String::from_utf8_lossy(&b).into_owned()).unwrap_or_default()
        };
        let (log, blg) = (read("main.log").await, read("main.blg").await);
        let log = if log.is_empty() { read(CONSOLE).await } else { log };
        let mut errors = parse_errors(&log);
        // With nothing cited BibTeX always complains, and natbib copes with the empty list.
        if blg.contains("error message") && !crate::cite::cited_keys(tex).is_empty() {
            errors.push(CompileError::general(format!("BibTeX reported errors in {BIB}.")));
        }
        let mut pdf = None;
        if want_pdf && !failed && errors.is_empty() {
            match read_output(work, "main.pdf", MAX_PDF_BYTES).await {
                Ok(bytes) => pdf = Some(bytes),
                Err(e) if e.kind() == std::io::ErrorKind::FileTooLarge => {
                    let limit = MAX_PDF_BYTES >> 20;
                    errors.push(CompileError::general(format!("The PDF is larger than {limit} MB and was discarded.")));
                }
                Err(_) => {}
            }
        }
        if want_pdf && pdf.is_none() && errors.is_empty() {
            errors.push(CompileError::general("Compilation failed. See the log for details."));
        }
        Ok(Some(Output { pdf, errors, log: tail(&log, LOG_TAIL), ms: 0 }))
    }
}

fn content_key(tex: &str, bib: &str) -> String {
    let mut hasher = Sha256::new();
    for part in [ENGINE, tex, bib] {
        hasher.update((part.len() as u64).to_le_bytes());
        hasher.update(part);
    }
    hasher.finalize().iter().map(|b| format!("{b:02x}")).collect()
}

/// Writes a PDF into the cache, first removing the least recently built ones until it fits in `max_bytes`.
fn store(path: &Path, pdf: &[u8], max_bytes: u64) -> std::io::Result<()> {
    let dir = path.parent().unwrap_or(Path::new("."));
    std::fs::create_dir_all(dir)?;
    let mut kept: Vec<_> = std::fs::read_dir(dir)?
        .flatten()
        .filter_map(|entry| {
            let meta = entry.metadata().ok()?;
            Some((meta.modified().ok()?, meta.len(), entry.path()))
        })
        .collect();
    kept.sort();
    let mut total: u64 = kept.iter().map(|(_, bytes, _)| bytes).sum();
    for (_, bytes, old) in kept {
        if total + pdf.len() as u64 <= max_bytes {
            break;
        }
        if std::fs::remove_file(old).is_ok() {
            total -= bytes;
        }
    }
    let partial = path.with_extension(PARTIAL);
    std::fs::write(&partial, pdf)?;
    std::fs::rename(&partial, path)
}

fn tail(text: &str, max: usize) -> String {
    let mut start = text.len().saturating_sub(max);
    while !text.is_char_boundary(start) {
        start += 1;
    }
    text[start..].to_owned()
}

/// Errors from a TeX log written with `-file-line-error`.
/// The message of an error TeX located in a file other than the source, such as the bibliography.
fn elsewhere(line: &str) -> Option<&str> {
    let (location, message) = line.strip_prefix("./")?.split_once(": ")?;
    let (file, n) = location.rsplit_once(':')?;
    (file.contains('.') && !file.contains(' ') && n.parse::<u32>().is_ok()).then_some(message)
}

fn parse_errors(log: &str) -> Vec<CompileError> {
    let lines: Vec<&str> = log.lines().collect();
    let mut errors: Vec<CompileError> = Vec::new();
    for (i, line) in lines.iter().enumerate() {
        let located = line
            .strip_prefix("./main.tex:")
            .or_else(|| line.strip_prefix("main.tex:"))
            .and_then(|rest| rest.split_once(": "))
            .and_then(|(n, message)| Some((n.parse::<u32>().ok()?, message)));
        let error = match located {
            Some((n, message)) => {
                // TeX prints the source up to the point of failure on a line starting "l.<n> ".
                let marker = format!("l.{n} ");
                let near = lines[i + 1..]
                    .iter()
                    .take(12)
                    .find_map(|l| l.strip_prefix(&marker))
                    .map(str::trim)
                    .filter(|context| !context.is_empty());
                let message = match near {
                    Some(context) => format!("{} Near: {}", message.trim(), tail(context, 120)),
                    None => message.trim().to_owned(),
                };
                CompileError { line: Some(n), message }
            }
            None => match line.strip_prefix("! ").or_else(|| elsewhere(line)) {
                Some(message) => CompileError::general(message.trim()),
                None => continue,
            },
        };
        if !errors.contains(&error) {
            errors.push(error);
        }
        if errors.len() == MAX_ERRORS {
            break;
        }
    }
    errors
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::doc::{self, Skeleton};

    fn compiler(timeout_secs: u64) -> Option<Compiler> {
        let c = Compiler::new(Sandbox::detect(false), None, Duration::from_secs(timeout_secs), 2);
        if let Some(problem) = c.problem() {
            eprintln!("skipped: {problem}");
            return None;
        }
        Some(c)
    }

    fn paper() -> String {
        let tex = doc::skeleton(&Skeleton {
            title: "A Test & Its Title",
            brand: "Brand",
            sections: &[("introduction".into(), "Introduction".into())],
            ai_statement: "Drafted by test models.",
        });
        let tex = doc::replace_body(&tex, doc::ABSTRACT, "We test compilation.").unwrap();
        doc::replace_body(&tex, "introduction", r"Prior work \citep{doe2020deep} shows $x \leq 1$ at 50\% cost.")
            .unwrap()
    }

    const BIBLIOGRAPHY: &str = "@article{doe2020deep,\n  author = {Jane Doe},\n  title = {{Deep Things}},\n  journal = {Journal},\n  year = {2020}\n}\n";

    #[tokio::test]
    async fn compiles_a_cited_paper_and_caches_it() {
        if compiler(60).is_none() {
            return;
        }
        let cache = tempfile::tempdir().unwrap();
        let c = Compiler::new(Sandbox::detect(false), Some(cache.path().into()), Duration::from_secs(60), 1);
        let out = c.compile(&paper(), BIBLIOGRAPHY).await;
        assert_eq!(out.errors, [], "log: {}", out.log);
        let pdf = out.pdf.expect("a PDF");
        assert!(pdf.starts_with(b"%PDF"));
        assert!(!out.log.contains("Citation `doe2020deep' undefined") || out.log.contains("Rerun"));
        let again = c.compile(&paper(), BIBLIOGRAPHY).await;
        assert_eq!(again.pdf.as_deref(), Some(pdf.as_slice()));
        assert_eq!(again.ms, 0, "served from cache");
    }

    #[tokio::test]
    async fn the_passes_of_one_build_share_one_time_limit() {
        let Some(c) = compiler(2) else { return };
        let nap: &[&str] = &["sleep", "0.9"];
        let started = Instant::now();
        assert!(c.run(&[nap, nap], "", "", false).await.unwrap().is_some());
        assert!(c.run(&[nap, nap, nap, nap], "", "", false).await.unwrap().is_none(), "four passes need 3.6 seconds");
        assert!(started.elapsed() < Duration::from_secs(5));
    }

    #[tokio::test]
    async fn an_oversized_pdf_is_discarded() {
        let Some(c) = compiler(60) else { return };
        let tex = r"\documentclass{article}\pdfcompresslevel=0 \pdfobjcompresslevel=0
\begin{document}\def\a{0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef}
\edef\a{\a\a\a\a\a\a\a\a\a\a\a\a\a\a\a\a}\edef\a{\a\a\a\a\a\a\a\a\a\a\a\a\a\a\a\a}
\edef\a{\a\a\a\a\a\a\a\a\a\a\a\a\a\a\a\a}\edef\a{\a\a\a\a}
\newcount\n \loop\ifnum\n<24 \immediate\pdfobj stream {\a}\advance\n1 \repeat x\end{document}";
        let out = c.compile(tex, "").await;
        assert!(out.pdf.is_none());
        assert!(out.errors.iter().any(|e| e.message.contains("larger than 20 MB")), "{:?}", out.errors);
    }

    #[test]
    fn the_cache_drops_its_oldest_pdfs_to_stay_within_its_size() {
        let dir = tempfile::tempdir().unwrap();
        let path = |name: &str| dir.path().join(format!("{name}.pdf"));
        let age = |name: &str, secs: u64| {
            let at = std::time::SystemTime::now() - Duration::from_secs(secs);
            std::fs::File::options().write(true).open(path(name)).unwrap().set_modified(at).unwrap();
        };
        for (name, secs) in [("old", 300), ("older", 600), ("oldest", 900)] {
            store(&path(name), &[0; 40], 120).unwrap();
            age(name, secs);
        }
        store(&path("new"), &[0; 70], 120).unwrap();
        let mut left: Vec<_> = std::fs::read_dir(dir.path()).unwrap().map(|e| e.unwrap().file_name()).collect();
        left.sort();
        assert_eq!(left, ["new.pdf", "old.pdf"]);
    }

    /// BibTeX's default limit of 500 characters would cut this name off inside a command.
    #[tokio::test]
    async fn a_very_long_author_name_still_builds() {
        let Some(c) = compiler(60) else { return };
        let name = "International Consortium for the Study of Things ".repeat(12);
        let bib =
            format!("@article{{doe2020deep,\n  author = {{{{{name}}}}},\n  title = {{T}},\n  year = {{2020}}\n}}\n");
        let out = c.compile(&paper(), &bib).await;
        assert_eq!(out.errors, [], "log: {}", out.log);
        assert!(out.pdf.is_some());
    }

    #[tokio::test]
    async fn reports_errors_with_lines() {
        let Some(c) = compiler(60) else { return };
        let tex = doc::replace_body(&paper(), "introduction", "Fine line.\n\nThis \\undefinedmacro breaks.").unwrap();
        let line = doc::line_of(&tex, tex.find("\\undefinedmacro").unwrap()) as u32;
        let out = c.compile(&tex, BIBLIOGRAPHY).await;
        assert!(out.pdf.is_none());
        let first = &out.errors[0];
        assert_eq!(first.line, Some(line));
        assert!(first.message.contains("Undefined control sequence"), "{first:?}");
        assert!(first.message.contains("\\undefinedmacro"), "{first:?}");
    }

    #[tokio::test]
    async fn check_body_reports_lines_relative_to_the_body() {
        let Some(c) = compiler(60) else { return };
        let tex = paper();
        let preamble = doc::preamble(&tex);
        assert_eq!(c.check_body(preamble, "All good \\citep{unknown2020key} here, $a_1$.").await, []);
        let errors = c.check_body(preamble, "Line one.\n\nLine three has \\nosuchcommand in it.").await;
        assert_eq!(errors.first().and_then(|e| e.line), Some(3), "{errors:?}");
        let unbalanced = c.check_body(preamble, "\\begin{itemize}\n\\item never closed").await;
        assert!(!unbalanced.is_empty());
    }

    #[tokio::test]
    async fn cannot_read_outside_or_run_commands() {
        let Some(c) = compiler(60) else { return };
        let marker = tempfile::tempdir().unwrap();
        let target = marker.path().join("pwned");
        let body =
            format!("\\immediate\\write18{{touch {}}}\nBefore \\input{{/etc/hostname}} after.", target.display());
        let tex = doc::replace_body(&paper(), "introduction", &body).unwrap();
        let out = c.compile(&tex, BIBLIOGRAPHY).await;
        assert!(!target.exists(), "shell escape must be off");
        assert!(out.pdf.is_none(), "reading /etc/hostname must fail");
    }

    /// pdfTeX's PDF primitives ignore `openin_any`; the kernel confinement is what stops them.
    #[tokio::test]
    async fn server_files_cannot_be_embedded_in_the_pdf() {
        let Some(c) = compiler(60) else { return };
        let outside = tempfile::tempdir().unwrap();
        let secret = outside.path().join("secret.key");
        std::fs::write(&secret, "TOP-SECRET-MARKER").unwrap();
        let embed = |primitive: &str| {
            let body = format!("\\pdfcompresslevel=0 \\pdfobjcompresslevel=0 {primitive} Text.");
            doc::replace_body(&paper(), "introduction", &body).unwrap()
        };
        let path = secret.display();
        for primitive in [
            format!("\\immediate\\pdfobj stream file {{{path}}}"),
            format!("\\immediate\\pdfobj file {{{path}}}"),
            format!("\\csname pdfobj\\endcsname stream file {{{path}}}\\pdfrefobj\\pdflastobj"),
            format!("\\pdfmapline{{=cmr10 CMR10 <{path}}}"),
        ] {
            let out = c.compile(&embed(&primitive), BIBLIOGRAPHY).await;
            let leaked = out.pdf.is_some_and(|pdf| String::from_utf8_lossy(&pdf).contains("TOP-SECRET-MARKER"));
            assert!(!leaked && !out.log.contains("TOP-SECRET-MARKER"), "{primitive} embedded a file from outside");
        }
    }

    /// File names taken from the document never reach a shell, whatever they look like.
    #[tokio::test]
    async fn file_names_in_the_document_are_never_run() {
        let Some(c) = compiler(60) else { return };
        let marker = tempfile::tempdir().unwrap();
        let target = marker.path().join("pwned");
        let script = format!("touch {}", target.display());
        let via_bibliography = format!(
            "\\documentclass{{article}}\n\\begin{{document}}\n\\newwrite\\w\\immediate\\openout\\w=cmd.sh\n\
             \\immediate\\write\\w{{{script}}}\\immediate\\closeout\\w\nText \\cite{{a}}\n\
             \\bibliographystyle{{plain}}\n\\bibliography{{`sh<cmd.sh`}}\n\\end{{document}}\n"
        );
        let via_font = format!(
            "\\documentclass{{article}}\n\\begin{{document}}\n\\newwrite\\w\\immediate\\openout\\w=cmd.sh\n\
             \\immediate\\write\\w{{{script}}}\\immediate\\closeout\\w\n\\font\\x=\"`sh<cmd.sh`\" \\x Text\n\\end{{document}}\n"
        );
        for tex in [via_bibliography, via_font] {
            c.compile(&tex, BIBLIOGRAPHY).await;
            assert!(!target.exists(), "a command from the document was run:\n{tex}");
        }
    }

    #[tokio::test]
    async fn runaway_documents_are_stopped() {
        let Some(c) = compiler(3) else { return };
        let tex = doc::replace_body(&paper(), "introduction", "\\def\\x{\\x}\\x").unwrap();
        let started = Instant::now();
        let out = c.compile(&tex, BIBLIOGRAPHY).await;
        assert!(out.pdf.is_none());
        assert!(out.errors[0].message.contains("stopped"), "{:?}", out.errors);
        assert!(started.elapsed() < Duration::from_secs(20));

        let again = Instant::now();
        assert!(c.compile(&tex, BIBLIOGRAPHY).await.errors[0].message.contains("stopped"));
        assert!(again.elapsed() < Duration::from_secs(1), "a source that was stopped is not run again at once");
    }

    #[test]
    fn parses_located_and_general_errors() {
        let log = "(./main.tex\n./main.tex:12: Undefined control sequence.\nl.12 see \\foo\n           bar\n\
                   ./main.tex:12: Undefined control sequence.\nl.12 see \\foo\n\
                   ! Emergency stop.\nmain.tex:30: LaTeX Error: \\begin{itemize} on input line 28 ended by \\end{document}.\n";
        let errors = parse_errors(log);
        assert_eq!(errors.len(), 3);
        assert_eq!(
            errors[0],
            CompileError { line: Some(12), message: r"Undefined control sequence. Near: see \foo".into() }
        );
        assert_eq!(errors[1], CompileError::general("Emergency stop."));
        assert_eq!(errors[2].line, Some(30));

        let bbl = parse_errors("./main.bbl:7: Missing $ inserted.\n(./main.aux) not: an error\n");
        assert_eq!(bbl, vec![CompileError::general("Missing $ inserted.")]);
    }

    #[test]
    fn cache_key_separates_fields() {
        assert_ne!(content_key("ab", "c"), content_key("a", "bc"));
        assert_eq!(content_key("a", "b").len(), 64);
    }
}
