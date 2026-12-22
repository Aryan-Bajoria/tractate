//! Structure of a paper's LaTeX source: its parts, and edits scoped to one part.

use std::ops::Range;

use crate::unicode::{asciify, escape_text};

pub const ABSTRACT: &str = "abstract";

const VERBATIM: [&str; 4] = ["verbatim", "verbatim*", "lstlisting", "minted"];
/// Commands that end the last section's body.
const STOPS: [&str; 4] = ["bibliography", "bibliographystyle", "printbibliography", "aistatement"];
/// Lines a model may wrap around a fragment that belong to the document, not to a section.
const WRAPPER_LINES: [&str; 12] = [
    r"\documentclass",
    r"\usepackage",
    r"\maketitle",
    r"\bibliographystyle",
    r"\bibliography{",
    r"\printbibliography",
    r"\title{",
    r"\author{",
    r"\date{",
    r"\begin{abstract}",
    r"\end{abstract}",
    r"\aistatement",
];

/// The abstract or one top-level section.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Part {
    /// `abstract`, or the section's `\label{sec:<slug>}`.
    pub slug: String,
    pub title: String,
    /// Offset of the command that opens the part.
    pub start: usize,
    /// The content, trimmed.
    pub body: Range<usize>,
    /// Everything between the heading and whatever follows the part.
    outer: Range<usize>,
}

/// Control words outside comments and verbatim blocks, with their offsets.
fn commands(tex: &str) -> Vec<(usize, &str)> {
    let bytes = tex.as_bytes();
    let mut out = Vec::new();
    let mut verbatim: Option<&str> = None;
    let mut i = 0;
    while i < bytes.len() {
        match bytes[i] {
            b'%' if verbatim.is_none() => {
                i = tex[i..].find('\n').map_or(bytes.len(), |n| i + n);
            }
            b'\\' => {
                let start = i;
                let name_start = i + 1;
                i = name_start;
                while i < bytes.len() && bytes[i].is_ascii_alphabetic() {
                    i += 1;
                }
                if i == name_start {
                    i += 1;
                    continue;
                }
                let name = &tex[name_start..i];
                let env = || group(tex, i).map(|g| &tex[g]);
                match verbatim {
                    Some(open) if name == "end" && env() == Some(open) => verbatim = None,
                    Some(_) => continue,
                    None if name == "begin" => {
                        verbatim = env().filter(|e| VERBATIM.contains(e));
                    }
                    None => {}
                }
                out.push((start, name));
            }
            _ => i += 1,
        }
    }
    out
}

/// The inside of the brace group that starts at `at`, ignoring leading whitespace.
fn group(tex: &str, at: usize) -> Option<Range<usize>> {
    let bytes = tex.as_bytes();
    let mut i = at;
    while bytes.get(i).is_some_and(u8::is_ascii_whitespace) {
        i += 1;
    }
    if bytes.get(i) != Some(&b'{') {
        return None;
    }
    let open = i + 1;
    let mut depth = 1usize;
    i = open;
    while i < bytes.len() {
        match bytes[i] {
            b'\\' => i += 1,
            b'{' => depth += 1,
            b'}' => {
                depth -= 1;
                if depth == 0 {
                    return Some(open..i);
                }
            }
            _ => {}
        }
        i += 1;
    }
    None
}

/// Skips a `*` and any `[...]` arguments after a command name.
fn skip_optional(tex: &str, mut at: usize) -> usize {
    let bytes = tex.as_bytes();
    if bytes.get(at) == Some(&b'*') {
        at += 1;
    }
    while bytes.get(at) == Some(&b'[') {
        match tex[at..].find(']') {
            Some(n) => at += n + 1,
            None => break,
        }
    }
    at
}

fn trimmed(tex: &str, range: Range<usize>) -> Range<usize> {
    let s = &tex[range.clone()];
    let lead = s.len() - s.trim_start().len();
    let len = s.trim().len();
    range.start + lead..range.start + lead + len
}

pub fn slugify(title: &str) -> String {
    let mut slug = String::new();
    for c in title.chars() {
        if c.is_ascii_alphanumeric() {
            slug.push(c.to_ascii_lowercase());
        } else if !slug.is_empty() && !slug.ends_with('-') {
            slug.push('-');
        }
    }
    let slug = slug.trim_end_matches('-');
    if slug.is_empty() { "section".into() } else { slug.into() }
}

/// The abstract (if any) followed by every top-level section, in document order.
pub fn outline(tex: &str) -> Vec<Part> {
    let cmds = commands(tex);
    let env_at = |pos: usize, name: &str| group(tex, pos + 1 + name.len()).map(|g| &tex[g]);
    let mut parts: Vec<Part> = Vec::new();
    let mut heads: Vec<(usize, usize, String, Option<String>)> = Vec::new();
    let mut stops: Vec<usize> = Vec::new();
    let mut abstract_open = None;
    let doc_start =
        cmds.iter().find(|&&(pos, name)| name == "begin" && env_at(pos, name) == Some("document")).map_or(0, |c| c.0);

    for (k, &(pos, name)) in cmds.iter().enumerate() {
        if pos < doc_start {
            continue;
        }
        match name {
            "section" => {
                let Some(g) = group(tex, skip_optional(tex, pos + 8)) else { continue };
                let mut after = g.end + 1;
                let mut label = None;
                if let Some(&(lpos, "label")) = cmds.get(k + 1)
                    && tex[after..lpos].trim().is_empty()
                    && let Some(lg) = group(tex, lpos + 6)
                {
                    label = Some(tex[lg.clone()].trim().trim_start_matches("sec:").to_owned());
                    after = lg.end + 1;
                }
                heads.push((pos, after, tex[g].trim().to_owned(), label));
            }
            "begin" if env_at(pos, name) == Some(ABSTRACT) => {
                abstract_open = group(tex, pos + 6).map(|g| (pos, g.end + 1));
            }
            "end" => match (env_at(pos, name), abstract_open.take()) {
                (Some(ABSTRACT), Some((start, after))) => parts.push(Part {
                    slug: ABSTRACT.into(),
                    title: "Abstract".into(),
                    start,
                    body: trimmed(tex, after..pos),
                    outer: after..pos,
                }),
                (Some("document"), open) => {
                    abstract_open = open;
                    stops.push(pos);
                }
                (_, open) => abstract_open = open,
            },
            _ if STOPS.contains(&name) => stops.push(pos),
            _ => {}
        }
    }

    for (i, (start, after, title, label)) in heads.iter().enumerate() {
        let next_head = heads.get(i + 1).map_or(tex.len(), |h| h.0);
        let stop = stops.iter().copied().find(|&s| s >= *after).unwrap_or(tex.len());
        let outer = *after..next_head.min(stop).max(*after);
        let base = label.clone().filter(|l| !l.is_empty()).unwrap_or_else(|| slugify(title));
        let mut slug = base.clone();
        let mut n = 2;
        while parts.iter().any(|p| p.slug == slug) {
            slug = format!("{base}-{n}");
            n += 1;
        }
        parts.push(Part { slug, title: title.clone(), start: *start, body: trimmed(tex, outer.clone()), outer });
    }
    parts
}

pub fn part(tex: &str, slug: &str) -> Option<Part> {
    outline(tex).into_iter().find(|p| p.slug == slug)
}

/// Replaces one part's content, leaving the rest of the source byte-for-byte intact.
pub fn replace_body(tex: &str, slug: &str, body: &str) -> Option<String> {
    let part = part(tex, slug)?;
    let tail = if slug == ABSTRACT { "\n" } else { "\n\n" };
    Some(format!("{}\n{}{tail}{}", &tex[..part.outer.start], body.trim(), &tex[part.outer.end..]))
}

pub fn title(tex: &str) -> Option<String> {
    title_group(tex).map(|g| tex[g].trim().to_owned())
}

/// Sets the document title from plain text.
pub fn set_title(tex: &str, title: &str) -> String {
    match title_group(tex) {
        Some(g) => format!("{}{}{}", &tex[..g.start], escape_text(title.trim()), &tex[g.end..]),
        None => tex.to_owned(),
    }
}

fn title_group(tex: &str) -> Option<Range<usize>> {
    commands(tex).into_iter().find(|&(_, name)| name == "title").and_then(|(pos, _)| group(tex, pos + 6))
}

/// Everything before `\begin{document}`.
pub fn preamble(tex: &str) -> &str {
    tex.find(r"\begin{document}").map_or("", |i| &tex[..i])
}

/// 1-based line number of a byte offset.
pub fn line_of(tex: &str, offset: usize) -> usize {
    tex.as_bytes()[..offset.min(tex.len())].iter().filter(|&&b| b == b'\n').count() + 1
}

/// Approximate count of prose words: comments, commands and their keys do not count.
pub fn word_count(tex: &str) -> usize {
    const KEYED: [&str; 12] = [
        "cite",
        "citep",
        "citet",
        "citealp",
        "label",
        "ref",
        "eqref",
        "begin",
        "end",
        "includegraphics",
        "url",
        "bibliographystyle",
    ];
    let mut prose = String::with_capacity(tex.len());
    let mut last = 0;
    for (pos, name) in commands(tex) {
        if pos < last {
            continue;
        }
        prose.push_str(&tex[last..pos]);
        prose.push(' ');
        last = pos + 1 + name.len();
        if KEYED.contains(&name)
            && let Some(g) = group(tex, skip_optional(tex, last))
        {
            last = g.end + 1;
        }
    }
    prose.push_str(&tex[last..]);
    prose
        .replace(r"\%", " ")
        .lines()
        .map(|line| line.split('%').next().unwrap_or(""))
        .flat_map(str::split_whitespace)
        .filter(|w| w.chars().any(char::is_alphanumeric))
        .count()
}

pub struct Skeleton<'a> {
    pub title: &'a str,
    pub brand: &'a str,
    /// (slug, title) per section.
    pub sections: &'a [(String, String)],
    /// Plain-text statement that the paper was machine-written. Empty for none.
    pub ai_statement: &'a str,
}

/// A complete, compilable document with empty parts for the swarm to fill.
pub fn skeleton(s: &Skeleton) -> String {
    let mut tex = format!(
        r"\documentclass[11pt]{{article}}
\usepackage[T1]{{fontenc}}
\usepackage{{lmodern}}
\usepackage[margin=1in]{{geometry}}
\usepackage{{amsmath,amssymb}}
\usepackage{{graphicx}}
\usepackage{{booktabs}}
\usepackage{{microtype}}
\usepackage[round]{{natbib}}
\usepackage[hidelinks,pdfusetitle]{{hyperref}}
\usepackage{{doi}}
\hypersetup{{pdfcreator={{{brand}}},pdfkeywords={{AI-generated text}}}}
\newcommand{{\aistatement}}[1]{{\section*{{AI-generation statement}}#1}}

\title{{{title}}}
\author{{}}
\date{{\today}}

\begin{{document}}
\maketitle

\begin{{abstract}}
\end{{abstract}}

",
        brand = escape_text(s.brand),
        title = escape_text(s.title.trim()),
    );
    for (slug, title) in s.sections {
        tex.push_str(&format!("\\section{{{}}}\\label{{sec:{slug}}}\n\n", escape_text(title.trim())));
    }
    tex.push_str("\\bibliographystyle{plainnat}\n\\bibliography{references}\n\\end{document}\n");
    set_ai_statement(&tex, s.ai_statement)
}

/// Sets the AI-generation statement, adding it before the bibliography when the
/// document has none. An empty statement leaves the document unchanged.
pub fn set_ai_statement(tex: &str, statement: &str) -> String {
    let statement = escape_text(statement.trim());
    if statement.is_empty() {
        return tex.to_owned();
    }
    let cmds = commands(tex);
    if let Some(g) = cmds.iter().rev().find(|c| c.1 == "aistatement").and_then(|c| group(tex, c.0 + 12)) {
        return format!("{}{statement}{}", &tex[..g.start], &tex[g.end..]);
    }
    let end = cmds.iter().rev().find(|c| c.1 == "end" && group(tex, c.0 + 4).is_some_and(|g| &tex[g] == "document"));
    let at = cmds.iter().find(|c| c.1 == "bibliographystyle").or(end).map_or(tex.len(), |c| c.0);
    format!("{}\\aistatement{{{statement}}}\n\n{}", &tex[..at], &tex[at..])
}

/// Reduces model output to a section body: no code fences, no document
/// wrapper, no top-level headings, ASCII only.
pub fn clean_fragment(raw: &str) -> String {
    let mut text = unfence(raw);
    if let Some(i) = text.find(r"\begin{document}") {
        text = &text[i + r"\begin{document}".len()..];
    }
    if let Some(i) = text.find(r"\end{document}") {
        text = &text[..i];
    }
    let mut lines: Vec<&str> =
        text.lines().filter(|line| !WRAPPER_LINES.iter().any(|w| line.trim_start().starts_with(w))).collect();
    if let Some(first) = lines.iter().position(|l| !l.trim().is_empty())
        && is_section_heading(lines[first].trim_start())
    {
        lines.remove(first);
    }
    let body = lines.join("\n");
    let mut out = String::with_capacity(body.len());
    let mut rest = body.as_str();
    while let Some(i) = rest.find(r"\section") {
        let (before, at) = rest.split_at(i);
        out.push_str(before);
        out.push_str(if is_section_heading(at) { r"\subsection" } else { r"\section" });
        rest = &at[r"\section".len()..];
    }
    out.push_str(rest);
    asciify(out.trim())
}

fn is_section_heading(s: &str) -> bool {
    s.strip_prefix(r"\section").is_some_and(|r| r.starts_with(['{', '*', '[']))
}

/// The contents of the first fenced code block, or the text itself.
fn unfence(raw: &str) -> &str {
    let Some(open) = raw.find("```") else { return raw };
    let after = &raw[open + 3..];
    let body = after.find('\n').map_or(after, |n| &after[n + 1..]);
    body.find("```").map_or(body, |close| &body[..close])
}

/// Last-resort rewrite of a body that will not compile. Paragraphs, subsection
/// headings and citations survive; every other piece of markup is removed.
pub fn flatten(body: &str) -> String {
    const HEADINGS: [&str; 3] = ["subsection", "subsubsection", "paragraph"];
    const DROPPED: [&str; 9] =
        ["begin", "end", "label", "ref", "eqref", "includegraphics", "input", "include", "vspace"];
    let bytes = body.as_bytes();
    let mut out = String::with_capacity(body.len());
    let mut i = 0;
    while i < bytes.len() {
        let c = body[i..].chars().next().unwrap_or(' ');
        let name_len = bytes[i + 1..].iter().take_while(|b| b.is_ascii_alphabetic()).count();
        match c {
            '%' => i = body[i..].find('\n').map_or(bytes.len(), |n| i + n),
            '\\' if name_len == 0 => {
                let symbol = body[i + 1..].chars().next().unwrap_or(' ');
                match symbol {
                    '%' | '&' | '$' | '#' | '_' | '{' | '}' => out.extend(['\\', symbol]),
                    '\\' | ' ' | ',' | ';' | ':' | '\n' => out.push(' '),
                    _ => {}
                }
                i += 1 + symbol.len_utf8();
            }
            '\\' => {
                let name = &body[i + 1..i + 1 + name_len];
                let arg = group(body, skip_optional(body, i + 1 + name_len));
                i = arg.as_ref().map_or(i + 1 + name_len, |g| g.end + 1);
                match arg {
                    Some(g) if crate::cite::COMMANDS.contains(&name) => {
                        let keys: String =
                            body[g].chars().filter(|k| k.is_ascii_alphanumeric() || ":_-./, ".contains(*k)).collect();
                        if !keys.trim().is_empty() {
                            out.push_str(&format!("\\{name}{{{}}}", keys.trim()));
                        }
                    }
                    Some(g) if HEADINGS.contains(&name) => {
                        out.push_str(&format!("\n\n\\subsection{{{}}}\n\n", flatten(&body[g])));
                    }
                    Some(_) if DROPPED.contains(&name) => {}
                    Some(g) => out.push_str(&flatten(&body[g])),
                    None => {}
                }
            }
            '{' | '}' | '$' | '^' => i += 1,
            '&' | '#' | '_' => {
                out.extend(['\\', c]);
                i += 1;
            }
            '~' => {
                out.push(' ');
                i += 1;
            }
            _ => {
                out.push(c);
                i += c.len_utf8();
            }
        }
    }
    let paragraphs: Vec<String> = out
        .split("\n\n")
        .map(|p| p.split_whitespace().collect::<Vec<_>>().join(" "))
        .filter(|p| !p.is_empty())
        .collect();
    asciify(&paragraphs.join("\n\n"))
}

/// Structural problems that would stop LaTeX: unbalanced braces, environments or math.
pub fn lint(body: &str) -> Vec<String> {
    let mut problems = Vec::new();
    let mut depth = 0i64;
    let mut dollars = 0usize;
    let bytes = body.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        match bytes[i] {
            b'\\' => i += 1,
            b'%' => i = body[i..].find('\n').map_or(bytes.len(), |n| i + n),
            b'{' => depth += 1,
            b'}' => {
                depth -= 1;
                if depth < 0 {
                    problems.push(format!("line {}: closing brace without an opening brace", line_of(body, i)));
                    depth = 0;
                }
            }
            b'$' => dollars += 1,
            _ => {}
        }
        i += 1;
    }
    if depth > 0 {
        problems.push(format!("{depth} opening brace(s) never closed"));
    }
    if dollars % 2 == 1 {
        problems.push("an odd number of $ signs: math mode is opened but not closed".into());
    }
    let mut open: Vec<(&str, usize)> = Vec::new();
    for (pos, name) in commands(body) {
        let Some(env) = group(body, pos + 1 + name.len()).map(|g| &body[g]) else { continue };
        match name {
            "begin" => open.push((env, pos)),
            "end" => match open.pop() {
                Some((opened, _)) if opened == env => {}
                Some((opened, at)) => problems.push(format!(
                    "line {}: \\end{{{env}}} closes \\begin{{{opened}}} from line {}",
                    line_of(body, pos),
                    line_of(body, at)
                )),
                None => problems.push(format!("line {}: \\end{{{env}}} without \\begin", line_of(body, pos))),
            },
            _ => {}
        }
    }
    problems.extend(
        open.into_iter().map(|(env, at)| format!("line {}: \\begin{{{env}}} is never closed", line_of(body, at))),
    );
    problems
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn flatten_keeps_prose_headings_and_citations_only() {
        let body = "Costs fell by 40\\% \\citep[p.~3]{lee2020, kim_2019}. % note\n\n\\subsection{R&D \\emph{spend}}\n\
                    \\begin{tabular}{ll} a & b \\\\ \\end{tabular} $x^2_i$ \\textbf{bold {nested}} \\LaTeX{} done } {";
        let flat = flatten(body);
        assert_eq!(
            flat,
            "Costs fell by 40\\% \\citep{lee2020, kim_2019}.\n\n\\subsection{R\\&D spend}\n\n\
             ll a \\& b x2\\_i bold nested done"
        );
        assert!(lint(&flat).is_empty());
    }

    fn sample() -> String {
        skeleton(&Skeleton {
            title: "Trees & Graphs",
            brand: "Brand",
            sections: &[("introduction".into(), "Introduction".into()), ("methods".into(), "Methods".into())],
            ai_statement: "Written by models A_1 and B.",
        })
    }

    #[test]
    fn skeleton_outline_has_abstract_and_sections() {
        let tex = sample();
        let parts = outline(&tex);
        let slugs: Vec<_> = parts.iter().map(|p| p.slug.as_str()).collect();
        assert_eq!(slugs, ["abstract", "introduction", "methods"]);
        assert!(parts.iter().all(|p| p.body.is_empty()));
        assert_eq!(title(&tex).as_deref(), Some(r"Trees \& Graphs"));
        assert!(tex.contains(r"\aistatement{Written by models A\_1 and B.}"));
    }

    #[test]
    fn replace_body_touches_only_that_part() {
        let tex = sample();
        let a = replace_body(&tex, "introduction", "Intro text.\n\nSecond paragraph.").unwrap();
        let b = replace_body(&a, "methods", "  We measure.  ").unwrap();
        let c = replace_body(&b, ABSTRACT, "Short summary.").unwrap();
        let body = |slug| {
            let p = part(&c, slug).unwrap();
            c[p.body].to_owned()
        };
        assert_eq!(body("introduction"), "Intro text.\n\nSecond paragraph.");
        assert_eq!(body("methods"), "We measure.");
        assert_eq!(body(ABSTRACT), "Short summary.");
        assert!(c.contains("We measure.\n\n\\aistatement{"));
        let again = replace_body(&c, "methods", "We measure.").unwrap();
        assert_eq!(again, c, "replacing with the same body is a no-op");
    }

    #[test]
    fn replace_body_unknown_slug_is_none() {
        assert!(replace_body(&sample(), "nope", "x").is_none());
    }

    #[test]
    fn sections_in_comments_and_verbatim_are_ignored() {
        let tex = "\\begin{document}\n% \\section{Ghost}\n\\section{Real}\nText 50\\% done.\n\
                   \\begin{verbatim}\n\\section{Code}\n% not a comment\n\\end{verbatim}\nMore.\n\\end{document}\n";
        let parts = outline(tex);
        assert_eq!(parts.len(), 1);
        assert_eq!(parts[0].slug, "real");
        assert!(tex[parts[0].body.clone()].ends_with("More."));
    }

    #[test]
    fn slugs_come_from_labels_then_titles_and_stay_unique() {
        let tex = "\\section{Results}\\label{sec:findings}\nA\n\\section*{Results}\nB\n\\section[short]{Results}\nC\n";
        let slugs: Vec<_> = outline(tex).into_iter().map(|p| p.slug).collect();
        assert_eq!(slugs, ["findings", "results", "results-2"]);
        assert_eq!(slugify("  Related Work: A Survey! "), "related-work-a-survey");
        assert_eq!(slugify("§§"), "section");
    }

    #[test]
    fn nested_braces_in_titles() {
        let parts = outline("\\section{The \\textbf{bold} case of $x_{i}$}\nBody\n");
        assert_eq!(parts[0].title, r"The \textbf{bold} case of $x_{i}$");
    }

    #[test]
    fn set_title_and_statement_escape_input() {
        let tex = set_title(&sample(), "100% of A_B");
        assert_eq!(title(&tex).as_deref(), Some(r"100\% of A\_B"));
        let tex = set_ai_statement(&tex, "By C & D.");
        assert!(tex.contains(r"\aistatement{By C \& D.}"));
        assert_eq!(outline(&tex).len(), 3);
    }

    #[test]
    fn statement_is_optional_and_can_be_added_later() {
        let bare =
            skeleton(&Skeleton { title: "T", brand: "B", sections: &[("a".into(), "A".into())], ai_statement: "" });
        assert_eq!(bare.matches("\\aistatement").count(), 1, "only the macro definition");
        let with = set_ai_statement(&replace_body(&bare, "a", "Body.").unwrap(), "By X.");
        assert!(with.contains("Body.\n\n\\aistatement{By X.}\n\n\\bibliographystyle{plainnat}"));
        let p = part(&with, "a").unwrap();
        assert_eq!(&with[p.body], "Body.");
    }

    #[test]
    fn clean_fragment_strips_wrappers() {
        let raw = "Here you go:\n```latex\n\\documentclass{article}\n\\begin{document}\n\\section{Methods}\\label{sec:methods}\n\
                   We use “quotes” — fine.\n\\section{Extra}\nMore.\n\\bibliography{references}\n\\end{document}\n```\nHope it helps";
        assert_eq!(clean_fragment(raw), "We use ``quotes'' --- fine.\n\\subsection{Extra}\nMore.");
        assert_eq!(clean_fragment("  plain body  "), "plain body");
        assert_eq!(clean_fragment("\\sectionmark{x} stays"), "\\sectionmark{x} stays");
    }

    #[test]
    fn lint_finds_structural_problems() {
        assert!(lint("Fine $x$ and \\{ escaped \\} 50\\% \\begin{itemize}\\item a\\end{itemize}").is_empty());
        assert_eq!(lint("a } b").len(), 1);
        assert_eq!(lint("\\textbf{open").len(), 1);
        assert_eq!(lint("cost is $5").len(), 1);
        assert_eq!(lint("\\begin{itemize}\\item a\\end{enumerate}").len(), 1);
        assert_eq!(lint("\\begin{table} x").len(), 1);
        assert!(lint("% a { in a comment\nok").is_empty());
    }

    #[test]
    fn word_count_ignores_markup() {
        let tex = "Two words \\citep{smith2020deep} and \\textbf{three more} here, 50\\% done. % not these words\n";
        assert_eq!(word_count(tex), 8);
    }

    #[test]
    fn line_and_preamble() {
        let tex = sample();
        assert!(preamble(&tex).ends_with("\\date{\\today}\n\n"));
        assert_eq!(line_of("a\nb\nc", 4), 3);
    }
}
