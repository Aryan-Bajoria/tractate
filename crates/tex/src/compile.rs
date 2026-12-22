//! PDF compilation with a locally installed TeX engine, run in a throwaway
//! directory with no shell access, restricted file access, and hard limits.

use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::{Duration, Instant};

use serde::Serialize;
use sha2::{Digest, Sha256};
use tokio::process::Command;
use tokio::sync::Semaphore;

const MAIN: &str = "main.tex";
const BIB: &str = "references.bib";
const PDFLATEX: [&str; 5] = ["pdflatex", "-interaction=nonstopmode", "-file-line-error", "-no-shell-escape", MAIN];
const MAX_ERRORS: usize = 20;
const LOG_TAIL: usize = 6000;
const MAX_FILE_BYTES: u64 = 64 << 20;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Engine {
    Latexmk,
    Pdflatex,
    Tectonic,
}

impl Engine {
    pub fn name(self) -> &'static str {
        match self {
            Self::Latexmk => "latexmk",
            Self::Pdflatex => "pdflatex",
            Self::Tectonic => "tectonic",
        }
    }

    pub fn detect() -> Option<Self> {
        let has = |program: &str| {
            std::env::var_os("PATH").is_some_and(|path| std::env::split_paths(&path).any(|d| d.join(program).is_file()))
        };
        match (has("pdflatex"), has("latexmk"), has("tectonic")) {
            (true, true, _) => Some(Self::Latexmk),
            (true, false, _) => Some(Self::Pdflatex),
            (false, _, true) => Some(Self::Tectonic),
            _ => None,
        }
    }

    fn steps(self) -> Vec<Vec<&'static str>> {
        match self {
            Self::Latexmk => vec![vec![
                "latexmk",
                "-norc",
                "-pdf",
                "-interaction=nonstopmode",
                "-file-line-error",
                "-no-shell-escape",
                MAIN,
            ]],
            Self::Pdflatex => {
                vec![PDFLATEX.to_vec(), vec!["bibtex", "main"], PDFLATEX.to_vec(), PDFLATEX.to_vec()]
            }
            Self::Tectonic => vec![vec!["tectonic", "--untrusted", "--keep-logs", MAIN]],
        }
    }

    fn has_draft_mode(self) -> bool {
        self != Self::Tectonic
    }
}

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
    engine: Option<Engine>,
    timeout: Duration,
    slots: Semaphore,
    cache: Option<PathBuf>,
}

impl Compiler {
    /// `cache` is a directory for finished PDFs, keyed by content.
    pub fn new(cache: Option<PathBuf>, timeout: Duration, parallel: usize) -> Self {
        Self { engine: Engine::detect(), timeout, slots: Semaphore::new(parallel.max(1)), cache }
    }

    pub fn engine(&self) -> Option<Engine> {
        self.engine
    }

    /// Compiles a document and its bibliography to PDF. Never fails outright:
    /// problems are reported in `errors`.
    pub async fn compile(&self, tex: &str, bib: &str) -> Output {
        let Some(engine) = self.engine else {
            return Output {
                errors: vec![CompileError::general("No TeX engine is installed on this server.")],
                ..Output::default()
            };
        };
        let cached = self.cache.as_ref().map(|dir| dir.join(format!("{}.pdf", content_key(engine, tex, bib))));
        if let Some(path) = &cached
            && let Ok(pdf) = tokio::fs::read(path).await
        {
            return Output { pdf: Some(pdf), ..Output::default() };
        }
        let started = Instant::now();
        let mut out = match self.run(engine.steps(), tex, bib, true).await {
            Ok(out) => out,
            Err(e) => Output { errors: vec![CompileError::general(e)], ..Output::default() },
        };
        out.ms = started.elapsed().as_millis() as u64;
        if let (Some(path), Some(pdf)) = (&cached, &out.pdf)
            && let Err(e) = store(path, pdf).await
        {
            tracing::warn!("could not cache PDF: {e}");
        }
        out
    }

    /// Deletes the cached PDF of this source, if there is one.
    pub async fn evict(&self, tex: &str, bib: &str) {
        if let (Some(engine), Some(dir)) = (self.engine, &self.cache) {
            let _ = tokio::fs::remove_file(dir.join(format!("{}.pdf", content_key(engine, tex, bib)))).await;
        }
    }

    /// Fast syntax check of one section body under the document's preamble.
    /// Line numbers are relative to `body`. Empty when the engine cannot do it.
    pub async fn check_body(&self, preamble: &str, body: &str) -> Vec<CompileError> {
        let Some(engine) = self.engine.filter(|e| e.has_draft_mode()) else {
            return Vec::new();
        };
        debug_assert!(engine.has_draft_mode());
        let head = format!("{preamble}\n\\begin{{document}}\n");
        let offset = head.lines().count() as u32;
        let tex = format!("{head}{body}\n\\end{{document}}\n");
        let mut draft = PDFLATEX.to_vec();
        draft.insert(1, "-draftmode");
        let mut errors = match self.run(vec![draft], &tex, "", false).await {
            Ok(out) => out.errors,
            Err(e) => vec![CompileError::general(e)],
        };
        for e in &mut errors {
            e.line = e.line.map(|l| l.saturating_sub(offset).max(1));
        }
        errors
    }

    async fn run(&self, steps: Vec<Vec<&str>>, tex: &str, bib: &str, want_pdf: bool) -> Result<Output, String> {
        let _slot = self.slots.acquire().await.map_err(|e| e.to_string())?;
        let dir = tempfile::tempdir().map_err(|e| format!("could not create a work directory: {e}"))?;
        let io = |e: std::io::Error| format!("could not write the source files: {e}");
        tokio::fs::write(dir.path().join(MAIN), tex).await.map_err(io)?;
        tokio::fs::write(dir.path().join(BIB), bib).await.map_err(io)?;

        let mut failed = false;
        for argv in &steps {
            match run_step(dir.path(), argv, self.timeout).await? {
                // BibTeX exits 1 for warnings; only pdfTeX decides success.
                Some(0) => {}
                Some(_) if argv[0] == "bibtex" => {}
                Some(_) => failed = true,
                None => {
                    return Ok(Output {
                        errors: vec![CompileError::general(format!(
                            "Compilation was stopped after {} seconds.",
                            self.timeout.as_secs()
                        ))],
                        ..Output::default()
                    });
                }
            }
            if failed {
                break;
            }
        }

        let read = |name: &'static str| {
            let path = dir.path().join(name);
            async move { tokio::fs::read(path).await.map(|b| String::from_utf8_lossy(&b).into_owned()).unwrap_or_default() }
        };
        let (log, blg, console) = (read("main.log").await, read("main.blg").await, read("console.txt").await);
        let log = if log.is_empty() { console } else { log };
        let mut errors = parse_errors(&log);
        // With nothing cited BibTeX always complains, and natbib copes with the empty list.
        if blg.contains("error message") && !crate::cite::cited_keys(tex).is_empty() {
            errors.push(CompileError::general(format!("BibTeX reported errors in {BIB}.")));
        }
        let pdf = match tokio::fs::read(dir.path().join("main.pdf")).await {
            Ok(pdf) if want_pdf && !failed && errors.is_empty() => Some(pdf),
            _ => None,
        };
        if want_pdf && pdf.is_none() && errors.is_empty() {
            errors.push(CompileError::general("Compilation failed. See the log for details."));
        }
        Ok(Output { pdf, errors, log: tail(&log, LOG_TAIL), ms: 0 })
    }
}

/// Runs one program to completion. `Ok(None)` means it was killed for running too long.
async fn run_step(dir: &Path, argv: &[&str], timeout: Duration) -> Result<Option<i32>, String> {
    let console = std::fs::File::options()
        .create(true)
        .append(true)
        .open(dir.join("console.txt"))
        .map_err(|e| format!("could not open the console log: {e}"))?;
    let console_err = console.try_clone().map_err(|e| e.to_string())?;
    let mut cmd = Command::new(argv[0]);
    cmd.args(&argv[1..])
        .current_dir(dir)
        .env_clear()
        .env("PATH", std::env::var_os("PATH").unwrap_or_default())
        .env("HOME", dir)
        // TeX may only read and write below its working directory.
        .env("openin_any", "p")
        .env("openout_any", "p")
        // One log line per message, so file:line:error lines are never wrapped.
        .env("max_print_line", "1000")
        .env("error_line", "254")
        .env("half_error_line", "238")
        .stdin(Stdio::null())
        .stdout(console)
        .stderr(console_err)
        .kill_on_drop(true);
    #[cfg(unix)]
    {
        let cpu_seconds = timeout.as_secs() + 5;
        cmd.process_group(0);
        // SAFETY: setrlimit is async-signal-safe and the closure touches no shared state.
        unsafe {
            cmd.pre_exec(move || {
                for (resource, limit) in [(libc::RLIMIT_FSIZE, MAX_FILE_BYTES), (libc::RLIMIT_CPU, cpu_seconds)] {
                    let rl = libc::rlimit { rlim_cur: limit, rlim_max: limit };
                    if libc::setrlimit(resource, &rl) != 0 {
                        return Err(std::io::Error::last_os_error());
                    }
                }
                Ok(())
            });
        }
    }
    let mut child = cmd.spawn().map_err(|e| format!("could not start {}: {e}", argv[0]))?;
    let pid = child.id();
    match tokio::time::timeout(timeout, child.wait()).await {
        Ok(status) => Ok(Some(status.map_err(|e| e.to_string())?.code().unwrap_or(-1))),
        Err(_) => {
            #[cfg(unix)]
            if let Some(pid) = pid {
                // SAFETY: signals the process group this function created above.
                unsafe { libc::killpg(pid as libc::pid_t, libc::SIGKILL) };
            }
            let _ = child.kill().await;
            Ok(None)
        }
    }
}

fn content_key(engine: Engine, tex: &str, bib: &str) -> String {
    let mut hasher = Sha256::new();
    for part in [engine.name(), tex, bib] {
        hasher.update((part.len() as u64).to_le_bytes());
        hasher.update(part);
    }
    hasher.finalize().iter().map(|b| format!("{b:02x}")).collect()
}

async fn store(path: &Path, pdf: &[u8]) -> std::io::Result<()> {
    if let Some(dir) = path.parent() {
        tokio::fs::create_dir_all(dir).await?;
    }
    let partial = path.with_extension("partial");
    tokio::fs::write(&partial, pdf).await?;
    tokio::fs::rename(&partial, path).await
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
        let c = Compiler::new(None, Duration::from_secs(timeout_secs), 2);
        if c.engine().is_none() {
            eprintln!("skipped: no TeX engine on PATH");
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
        let c = Compiler::new(Some(cache.path().into()), Duration::from_secs(60), 1);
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

    #[tokio::test]
    async fn runaway_documents_are_stopped() {
        let Some(c) = compiler(3) else { return };
        let tex = doc::replace_body(&paper(), "introduction", "\\def\\x{\\x}\\x").unwrap();
        let started = Instant::now();
        let out = c.compile(&tex, BIBLIOGRAPHY).await;
        assert!(out.pdf.is_none());
        assert!(out.errors[0].message.contains("stopped"), "{:?}", out.errors);
        assert!(started.elapsed() < Duration::from_secs(20));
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
        let key = |tex, bib| content_key(Engine::Latexmk, tex, bib);
        assert_ne!(key("ab", "c"), key("a", "bc"));
        assert_ne!(content_key(Engine::Pdflatex, "a", "b"), key("a", "b"));
        assert_eq!(key("a", "b").len(), 64);
    }
}
