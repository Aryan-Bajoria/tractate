//! Feeds `to_bibtex` output to the real toolchain: pdflatex, bibtex, pdflatex.

use std::fs;
use std::path::Path;
use std::process::{Command, Output};
use std::time::Duration;

use research::{Backend, ResearchConfig, Researcher, Source, assign_keys, dedupe, set_arxiv_min_interval, to_bibtex};
use wiremock::matchers::method;
use wiremock::{Mock, MockServer, ResponseTemplate};

/// The preamble the app gives every paper, around a bibliography of everything.
const DOCUMENT: &str = r"\documentclass[11pt]{article}
\usepackage[T1]{fontenc}
\usepackage{lmodern}
\usepackage{amsmath,amssymb}
\usepackage[round]{natbib}
\usepackage[hidelinks,pdfusetitle]{hyperref}
\begin{document}
\nocite{*}
CITATIONS
\bibliographystyle{plainnat}
\bibliography{references}
\end{document}
";

const HOSTILE: [&str; 13] = [
    "Braces { and } and }{ and {{{",
    "}}}} closing only",
    r"Back\slash \{ \} \\ \textbf{bold} \",
    "100% of R&D costs $5 #1 under_score ~tilde ^caret",
    "Emoji 🙂🚀 and CJK 深度学习 and kana カタカナ",
    "Accents: Ångström, naïve, Łódź, Gödel, Ñandú, Đà Nẵng, ǿ ế þ ð ß",
    "Line\nbreaks\r\nand\ttabs\u{b}and\u{0}controls\u{7f}\u{1b}[0m",
    "Math: α ≤ β × γ → ∞, ℝ², ½, x′, 90°",
    "Quotes “curly” ‘single’ «guillemets» \"straight\" — dashes – … € £ © ® ™ § ¶ • ¿ ¡",
    "%%% comment % looking",
    "@article{fake, title = {injected}}",
    "Brackets ] and [ and (parentheses) in [labels]",
    "\u{feff}\u{200b}\u{a0}\u{2009}zero width and odd spaces\u{202e}",
];

/// Sources as the backends map them from the recorded responses.
async fn recorded(backend: Backend, fixture: &str) -> Vec<Source> {
    let server = MockServer::start().await;
    Mock::given(method("GET")).respond_with(ResponseTemplate::new(200).set_body_string(fixture)).mount(&server).await;
    set_arxiv_min_interval(Duration::from_millis(1));
    let researcher = Researcher::new(ResearchConfig {
        backends: vec![backend],
        openalex_url: server.uri(),
        crossref_url: server.uri(),
        arxiv_url: server.uri(),
        ..ResearchConfig::default()
    });
    let outcome = researcher.search("anything", 50).await;
    assert_eq!(outcome.errors, Vec::<String>::new());
    outcome.sources
}

fn hostile() -> Vec<Source> {
    let kinds = ["article", "preprint", "book", "chapter", "proceedings", "other"];
    HOSTILE
        .iter()
        .enumerate()
        .map(|(i, text)| Source {
            title: (*text).into(),
            authors: vec![(*text).into(), format!("Zoë {text}"), format!("{text} Jr.")],
            year: Some(1990 + i as i32),
            venue: Some((*text).into()),
            volume: Some((*text).into()),
            issue: Some((*text).into()),
            pages: Some((*text).into()),
            doi: Some(format!("10.48550/arxiv.{text}")),
            url: Some(format!("https://example.org/{text}")),
            kind: kinds[i % kinds.len()].into(),
            ..Source::default()
        })
        .collect()
}

fn sparse() -> Vec<Source> {
    let titled = |title: &str, kind: &str| Source { title: title.into(), kind: kind.into(), ..Source::default() };
    vec![
        titled("Nothing but a title", "article"),
        titled("A [bracketed] (title) without an author", "book"),
        Source { authors: vec!["Élodie Dupont".into(), "王伟".into()], ..titled("No year and no venue", "chapter") },
        Source { authors: vec!["王伟".into()], year: Some(2021), ..titled("深度学习综述", "proceedings") },
        Source {
            authors: vec![
                "Martin Luther King Jr.".into(),
                "World Health Organization".into(),
                "Ludwig van Beethoven".into(),
            ],
            year: Some(1963),
            doi: Some("10.1002/(sici)1098-1004(1998)11:5<410::aid-humu10>3.3.co;2-#".into()),
            url: Some("https://doi.org/10.1002/(sici)1098-1004(1998)11:5%3C410::aid-humu10%3E3.3.co;2-%23".into()),
            venue: Some("Journal of Awkward Identifiers & Names".into()),
            ..titled("Étude sur les DOIs: 100% Literal_Underscores #1", "article")
        },
    ]
}

fn run(dir: &Path, program: &str, args: &[&str]) -> Output {
    Command::new(program).args(args).current_dir(dir).output().unwrap_or_else(|e| panic!("{program}: {e}"))
}

fn pdflatex(dir: &Path) {
    let output = run(dir, "pdflatex", &["-interaction=nonstopmode", "-halt-on-error", "main.tex"]);
    let log = String::from_utf8_lossy(&output.stdout);
    assert!(output.status.success(), "pdflatex failed:\n{}", &log[log.len().saturating_sub(3000)..]);
}

#[tokio::test]
async fn the_bibliography_compiles_with_pdflatex_and_bibtex() {
    if ["pdflatex", "bibtex"].iter().any(|tool| Command::new(tool).arg("--version").output().is_err()) {
        eprintln!("skipped: pdflatex and bibtex are not on PATH");
        return;
    }
    let found = [
        recorded(Backend::OpenAlex, include_str!("fixtures/openalex_works.json")).await,
        recorded(Backend::OpenAlex, include_str!("fixtures/openalex_edge_cases.json")).await,
        recorded(Backend::Crossref, include_str!("fixtures/crossref_works.json")).await,
        recorded(Backend::Arxiv, include_str!("fixtures/arxiv_search.xml")).await,
        recorded(Backend::Arxiv, include_str!("fixtures/arxiv_old_id.xml")).await,
    ];
    let mut sources = [dedupe(found.concat()), hostile(), sparse()].concat();
    assign_keys(&mut sources);
    let bib = to_bibtex(&sources);
    assert_eq!(bib.matches("\n@").count() + 1, sources.len());

    let dir = tempfile::tempdir().unwrap();
    let citations: String = sources.iter().map(|s| format!("\\citet{{{0}}} \\citep{{{0}}}\n", s.key)).collect();
    fs::write(dir.path().join("references.bib"), &bib).unwrap();
    fs::write(dir.path().join("main.tex"), DOCUMENT.replace("CITATIONS\n", &citations)).unwrap();

    pdflatex(dir.path());
    let bibtex = run(dir.path(), "bibtex", &["main"]);
    let report = String::from_utf8_lossy(&bibtex.stdout);
    assert!(bibtex.status.success(), "bibtex failed:\n{report}");
    assert!(!report.contains("error message") && !report.contains("---line "), "bibtex reported errors:\n{report}");
    // Records that lack a field BibTeX wants are expected; anything else means a malformed entry.
    for warning in report.lines().filter(|line| line.starts_with("Warning--")) {
        assert!(
            warning.starts_with("Warning--empty ") || warning.starts_with("Warning--to sort, need author"),
            "{warning}"
        );
    }
    pdflatex(dir.path());
    pdflatex(dir.path());

    let log = String::from_utf8_lossy(&fs::read(dir.path().join("main.log")).unwrap()).into_owned();
    for problem in ["Missing character", "undefined", "multiply defined"] {
        assert!(!log.contains(problem), "the final LaTeX run reports `{problem}`");
    }
    assert!(fs::metadata(dir.path().join("main.pdf")).unwrap().len() > 10_000);

    let bbl = fs::read_to_string(dir.path().join("main.bbl")).unwrap();
    assert_eq!(bbl.matches("\\bibitem[").count(), sources.len());
    let bbl = bbl.split_whitespace().collect::<Vec<_>>().join(" ");
    for expected in [
        // OpenAlex and Crossref describe this article; it is listed once, with every field.
        r"\bibitem[Bran et~al.(2024)Bran, Cox, Schilter, Baldassari, White, and Schwaller]{bran2024augmenting}",
        r"\newblock {Augmenting large language models with chemistry tools}. \newblock \emph{Nature Machine Intelligence}, 6\penalty0 (5):\penalty0 525--535, 2024. \newblock \doi{10.1038/s42256-024-00832-8}. \newblock URL \url{https://doi.org/10.1038/s42256-024-00832-8}.",
        // The bioRxiv preprint is folded into the article it became.
        r"\bibitem[Herger et~al.(2025)Herger, Kajba, Buckley, Cunha, Strom, and Findlay]{herger2025high}",
        r"\newblock In \emph{Research and Advanced Technology for Digital Libraries}, pages 230--241. 2005. \newblock \doi{10.1007/11551362_21}.",
        r"\newblock arXiv preprint arXiv:2503.05378, 2025. \newblock URL \url{https://arxiv.org/abs/2503.05378}.",
        // BibTeX read the names as intended: accents, a suffix, an organisation and a "von" part.
        r"Aurora Ram{\'{i}}rez, Mario Berrios, Jos{\'{e}}~Ra{\'{u}}l Romero, and Robert Feldt.",
        r"\bibitem[King et~al.(1963)King, {World Health Organization}, and van Beethoven]{king1963etude}",
        r"Martin~Luther King, Jr., {World Health Organization}, and Ludwig van Beethoven.",
        r"\bibitem[Dupont()]{dupontndyear} {\'{E}}lodie Dupont.",
        r"\newblock {\'{E}tude sur les DOIs: 100\% Literal\_Underscores \#1}.",
        r"\doi{10.1002/(sici)1098-1004(1998)11:5<410::aid-humu10>3.3.co;2-#}",
        r"\url{https://doi.org/10.1002/(sici)1098-1004(1998)11:5\%3C410::aid-humu10\%3E3.3.co;2-\%23}",
        r"\bibitem[{A [bracketed] (title) without}()]{anonndbracketed}",
    ] {
        assert!(bbl.contains(expected), "missing from the bibliography: {expected}\n{bbl}");
    }
    assert_eq!(bbl.matches("{herger").count(), 1);
}
