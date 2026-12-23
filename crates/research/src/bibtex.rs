//! BibTeX citation keys and entries.

use std::collections::HashSet;

use tex::unicode::escape_text;

use crate::Source;
use crate::text::{arxiv_id, collapse_ws, fold_ascii, listed, name_parts, percent_encode};

/// Function words of four letters or more, which say nothing about a title.
const STOPWORDS: &str = "about above across after against along among around based been before \
    behind below between beyond does during from have into onto over since some such than that \
    their these this those through toward towards under upon using what when where which while \
    with within";

/// Words that mark a corporate author, which BibTeX must not split into given
/// and family names. Words that are also surnames (Press, Bank) are left out.
const ORGANISATION_WORDS: &str = "academy agency alliance association authority bureau center \
    centre collaboration college commission committee company consortium corporation council \
    department federation foundation gmbh group hospital inc initiative institut institute \
    international laboratory library llc ltd ministry museum national network observatory \
    organisation organization programme project research school society team universität university";

/// Gives every source without a key one of the form `<family><year><word>`
/// (`bran2024augmenting`), unique within the slice. Existing keys are kept.
pub fn assign_keys(sources: &mut [Source]) {
    // BibTeX compares keys without regard to case.
    let mut taken: HashSet<String> =
        sources.iter().filter(|s| !s.key.is_empty()).map(|s| s.key.to_ascii_lowercase()).collect();
    for source in sources.iter_mut().filter(|s| s.key.is_empty()) {
        let base = base_key(source);
        let mut key = base.clone();
        let mut attempt = 0;
        while !taken.insert(key.clone()) {
            key = format!("{base}{}", suffix(attempt));
            attempt += 1;
        }
        source.key = key;
    }
}

fn base_key(source: &Source) -> String {
    let letters = |text: &str| -> String {
        fold_ascii(text).chars().filter(char::is_ascii_alphabetic).map(|c| c.to_ascii_lowercase()).collect()
    };
    let family = source.authors.first().map(|name| letters(name_parts(name).1)).filter(|family| !family.is_empty());
    let year = source.year.map(|year| year.unsigned_abs().to_string());
    let word = source
        .title
        .split(|c: char| !c.is_alphabetic())
        .map(letters)
        .find(|word| word.len() >= 4 && !listed(STOPWORDS, word));
    format!("{}{}{}", family.as_deref().unwrap_or("anon"), year.as_deref().unwrap_or("nd"), word.unwrap_or_default())
}

/// a, b, …, z, aa, ab, …
fn suffix(mut n: usize) -> String {
    let mut letters = Vec::new();
    loop {
        letters.push(char::from(b'a' + (n % 26) as u8));
        if n < 26 {
            break;
        }
        n = n / 26 - 1;
    }
    letters.iter().rev().collect()
}

/// BibTeX's buffers are finite, and a record beyond these is damaged or hostile. Further authors become
/// "and others"; a longer name is cut.
const MAX_AUTHORS: usize = 100;
const MAX_NAME_CHARS: usize = 300;

/// One entry per source, in order, separated by a blank line. Sources whose
/// key is empty, unusable in BibTeX or already used are left out.
pub fn to_bibtex(sources: &[Source]) -> String {
    let mut seen = HashSet::new();
    let entries: Vec<String> = sources
        .iter()
        .filter(|source| is_key(&source.key) && seen.insert(source.key.to_ascii_lowercase()))
        .map(entry)
        .collect();
    entries.join("\n")
}

fn is_key(key: &str) -> bool {
    !key.is_empty() && key.chars().all(|c| c.is_ascii_alphanumeric() || "-_.:+/".contains(c))
}

fn entry(source: &Source) -> String {
    let (entry_type, venue_field) = match source.kind.as_str() {
        "article" => ("article", "journal"),
        "book" => ("book", "publisher"),
        "chapter" => ("incollection", "booktitle"),
        "proceedings" => ("inproceedings", "booktitle"),
        _ => ("misc", "howpublished"),
    };
    let text = |value: &Option<String>| value.as_deref().map(field_text).unwrap_or_default();
    let mut authors: Vec<String> = source.authors.iter().take(MAX_AUTHORS).filter_map(|name| author(name)).collect();
    if source.authors.len() > MAX_AUTHORS && !authors.is_empty() {
        authors.push("others".into());
    }
    let year = source.year.map(|year| year.to_string()).unwrap_or_default();
    // Outside @article, `number` numbers a book in a series, which an issue is not.
    let number = if entry_type == "article" { text(&source.issue) } else { String::new() };
    let doi = source.doi.as_deref().filter(|doi| is_literal_safe(doi)).unwrap_or_default();
    let eprint = source.doi.as_deref().filter(|_| source.kind == "preprint").and_then(arxiv_id);
    let eprint = eprint.map(field_text).unwrap_or_default();

    let mut out = format!("@{entry_type}{{{},\n", source.key);
    let mut field = |name: &str, value: &str| {
        if !value.is_empty() {
            out += &format!("  {name} = {{{value}}},\n");
        }
    };
    field("author", &authors.join(" and "));
    // The second pair of braces keeps the capitalisation the index recorded.
    field("title", &braced(field_text(&source.title)));
    field(venue_field, &text(&source.venue));
    field("year", &year);
    field("volume", &text(&source.volume));
    field("number", &number);
    field("pages", &text(&source.pages));
    field("doi", doi);
    // The DOI is printed as a link already, so a resolver address for it would only repeat it.
    let link = source.url.as_deref().filter(|link| doi.is_empty() || !is_doi_link(link));
    field("url", &link.map(url).unwrap_or_default());
    field("eprint", &eprint);
    field("archiveprefix", if eprint.is_empty() { "" } else { "arXiv" });
    if authors.is_empty() {
        // natbib then builds the citation label from `key`: a short title, braced
        // so that a `]` or `(` in it cannot end the label early.
        let words: Vec<&str> = source.title.split_whitespace().take(4).collect();
        field("key", &braced(field_text(&words.join(" "))));
    }
    out + "}\n"
}

fn braced(text: String) -> String {
    if text.is_empty() { text } else { format!("{{{text}}}") }
}

/// Text for a brace-delimited field. BibTeX counts `\{` and `\}` when it
/// matches braces, so escaped braces are spelled out as macros.
fn field_text(raw: &str) -> String {
    let visible = raw.replace(|c: char| c.is_control() && !c.is_whitespace(), "");
    let escaped = escape_text(&collapse_ws(&visible));
    collapse_ws(&escaped.replace(r"\{", r"\textbraceleft{}").replace(r"\}", r"\textbraceright{}"))
}

fn is_doi_link(link: &str) -> bool {
    ["https://doi.org/", "http://doi.org/", "https://dx.doi.org/", "http://dx.doi.org/"]
        .iter()
        .any(|prefix| link.starts_with(prefix))
}

/// A DOI is written as it is, so one with a character TeX acts on is left out. That includes `^`: TeX reads
/// `^^7d` as a closing brace, which would let an index record end the field and add commands of its own.
fn is_literal_safe(doi: &str) -> bool {
    doi.chars().all(|c| c.is_ascii_graphic() && !r"{}\^%&$".contains(c))
}

/// A URL stays literal: `_`, `~` and `&` are fine inside `\url`, while `%`
/// and `#` are escaped so the entry survives being read as a macro argument.
fn url(raw: &str) -> String {
    percent_encode(raw.trim(), "").replace('%', r"\%").replace('#', r"\#")
}

/// One name of the `author` field, or `None` when nothing of it can be typeset.
fn author(raw: &str) -> Option<String> {
    let raw: String = raw.chars().take(MAX_NAME_CHARS).collect();
    let raw = raw.as_str();
    let whole = field_text(raw);
    if !whole.contains(|c: char| c.is_ascii_alphanumeric()) {
        return None;
    }
    let (given, family, suffix) = name_parts(raw);
    let given = given.join(" ");
    if must_stay_whole(raw) || given.contains(',') || family.contains(',') {
        return Some(format!("{{{whole}}}"));
    }
    let (given, family) = (protect_accents(&field_text(&given)), protect_accents(&field_text(family)));
    Some(match suffix {
        // BibTeX reads a trailing "Jr." as the family name unless it is given in this order.
        Some(suffix) if !given.is_empty() && !family.is_empty() => {
            format!("{family}, {}, {given}", field_text(suffix))
        }
        _ => collapse_ws(&format!("{given} {family}")),
    })
}

/// Whether BibTeX must take a name as one unit: a corporate name, or one with
/// characters that would end a natbib citation label early.
fn must_stay_whole(name: &str) -> bool {
    name.contains(|c: char| c.is_ascii_digit() || "&/()[]".contains(c))
        || name.split_whitespace().any(|word| {
            let bare = word.trim_matches(|c: char| !c.is_alphanumeric()).to_lowercase();
            // BibTeX splits the author list at any "and", whatever its case.
            bare == "and"
                || ["of", "for", "the", "und", "et", "für"].contains(&word)
                || listed(ORGANISATION_WORDS, &bare)
        })
}

/// Rewrites each accent macro outside braces as `{\'{e}}`, the one form in
/// which BibTeX's name parser reads an accented letter as a letter. Left as
/// `\'{E}lodie`, a name counts as lowercase and is taken for a "von" part.
fn protect_accents(escaped: &str) -> String {
    let mut out = String::with_capacity(escaped.len() + 8);
    let mut depth = 0usize;
    let mut rest = escaped;
    while let Some(c) = rest.chars().next() {
        let len = match accent_macro_len(rest).filter(|_| depth == 0) {
            Some(len) => {
                out += &format!("{{{}}}", &rest[..len]);
                len
            }
            None => {
                match c {
                    '{' => depth += 1,
                    '}' => depth = depth.saturating_sub(1),
                    _ => {}
                }
                out.push(c);
                c.len_utf8()
            }
        };
        rest = &rest[len..];
    }
    out
}

/// Length of the accent macro with its argument (`\'{e}`, `\c{c}`,
/// `\'{\^{e}}`) at the start of `s`.
fn accent_macro_len(s: &str) -> Option<usize> {
    let mut chars = s.chars();
    let is_accent = chars.next() == Some('\\')
        && chars.next().is_some_and(|c| "`'^~=.\"urHvdck".contains(c))
        && chars.next() == Some('{');
    let mut depth = 0usize;
    for (at, c) in s.char_indices().skip(2).take_while(|_| is_accent) {
        match c {
            '{' => depth += 1,
            '}' if depth == 1 => return Some(at + 1),
            '}' => depth -= 1,
            _ => {}
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    fn source(author: &str, year: Option<i32>, title: &str) -> Source {
        Source {
            key: "k".into(),
            title: title.into(),
            authors: Some(author).filter(|a| !a.is_empty()).map(str::to_owned).into_iter().collect(),
            year,
            kind: "article".into(),
            ..Source::default()
        }
    }

    fn keys(sources: &[Source]) -> Vec<String> {
        let mut sources: Vec<Source> = sources.iter().map(|s| Source { key: String::new(), ..s.clone() }).collect();
        assign_keys(&mut sources);
        sources.into_iter().map(|s| s.key).collect()
    }

    #[test]
    fn keys_are_family_year_and_first_telling_title_word() {
        for (author, year, title, key) in [
            ("Andres M. Bran", Some(2024), "Augmenting large language models", "bran2024augmenting"),
            ("Andres M Bran", Some(2023), "ChemCrow: Augmenting models", "bran2023chemcrow"),
            ("Aurora Ramírez", Some(2024), "Towards Explainable Tests", "ramirez2024explainable"),
            ("Odhran O’Donoghue", Some(2023), "The role of AI in ecology’s", "odonoghue2023role"),
            ("Martin Luther King Jr.", Some(1963), "I Have a Dream", "king1963dream"),
            ("Ludwig van Beethoven", Some(1808), "Über die Müllerin", "beethoven1808uber"),
            ("Jan Łukasiewicz", Some(1920), "O logice trójwartościowej", "lukasiewicz1920logice"),
            ("Zoë O'Neil-Smith", Some(-44), "Naïve $x^2$ \\alpha_{i}: 100%", "oneilsmith44naive"),
            ("J. R. R. Tolkien\n", Some(1954), "The\tFellowship\nof the Ring", "tolkien1954fellowship"),
            // Fallbacks: no author, no Latin letters, no year, no telling word, nothing at all.
            ("", Some(2020), "Global Ecology", "anon2020global"),
            ("王伟", Some(2021), "深度学习综述", "anon2021"),
            ("Иван Петров", Some(1999), "Теория всего and beyond", "anon1999"),
            ("Wei Wang", None, "On the use of AI", "wangnd"),
            ("Ann Lee", Some(2020), "A B C", "lee2020"),
            ("", None, "", "anonnd"),
        ] {
            assert_eq!(keys(&[source(author, year, title)]), [key], "{author}: {title}");
            assert!(key.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit()));
        }
    }

    #[test]
    fn colliding_keys_get_letter_suffixes_in_order() {
        let same = vec![source("Kai Lee", Some(2020), "Of AI"); 30];
        assert_eq!(keys(&same[..4]), ["lee2020", "lee2020a", "lee2020b", "lee2020c"]);
        let all = keys(&same);
        assert_eq!(all[26..], ["lee2020z", "lee2020aa", "lee2020ab", "lee2020ac"]);
        assert_eq!(all.iter().collect::<HashSet<_>>().len(), 30);
        assert_eq!(all, keys(&same));
        assert_eq!([0, 25, 26, 51, 52, 701, 702].map(suffix), ["a", "z", "aa", "az", "ba", "zz", "aaa"]);
    }

    #[test]
    fn existing_keys_are_kept_and_never_reused() {
        let unkeyed = Source { key: String::new(), ..source("Kai Lee", Some(2020), "Of AI") };
        let mut sources = vec![
            unkeyed.clone(),
            Source { key: "Lee2020".into(), ..unkeyed.clone() },
            Source { key: "lee2020a".into(), ..unkeyed.clone() },
            unkeyed,
        ];
        assign_keys(&mut sources);
        let assigned: Vec<&str> = sources.iter().map(|s| s.key.as_str()).collect();
        // BibTeX would take `lee2020` for a repeat of `Lee2020`.
        assert_eq!(assigned, ["lee2020b", "Lee2020", "lee2020a", "lee2020c"]);

        let before = sources.clone();
        assign_keys(&mut sources);
        assert_eq!(sources, before);
    }

    #[test]
    fn an_article_entry_lists_every_known_field() {
        let article = Source {
            key: "bran2024augmenting".into(),
            title: "Augmenting large language models with chemistry tools".into(),
            authors: vec!["Andres M. Bran".into(), "Sam Cox".into(), "Philippe Schwaller".into()],
            year: Some(2024),
            venue: Some("Nature Machine Intelligence".into()),
            volume: Some("6".into()),
            issue: Some("5".into()),
            pages: Some("525--535".into()),
            doi: Some("10.1038/s42256-024-00832-8".into()),
            url: Some("https://doi.org/10.1038/s42256-024-00832-8".into()),
            abstract_text: Some("Not part of a BibTeX entry.".into()),
            kind: "article".into(),
            origin: "openalex".into(),
            cited_by: Some(236),
        };
        let expected = r"@article{bran2024augmenting,
  author = {Andres M. Bran and Sam Cox and Philippe Schwaller},
  title = {{Augmenting large language models with chemistry tools}},
  journal = {Nature Machine Intelligence},
  year = {2024},
  volume = {6},
  number = {5},
  pages = {525--535},
  doi = {10.1038/s42256-024-00832-8},
}
";
        assert_eq!(to_bibtex(&[article]), expected);
    }

    #[test]
    fn each_kind_has_its_entry_type_and_venue_field() {
        let of_kind = |kind: &str, doi: &str| {
            to_bibtex(&[Source {
                kind: kind.into(),
                venue: Some("Venue".into()),
                issue: Some("3".into()),
                doi: Some(doi.into()),
                ..source("Ann Lee", Some(2020), "T")
            }])
        };
        for (kind, opening, venue) in [
            ("article", "@article{k,\n", "  journal = {Venue},\n"),
            ("book", "@book{k,\n", "  publisher = {Venue},\n"),
            ("chapter", "@incollection{k,\n", "  booktitle = {Venue},\n"),
            ("proceedings", "@inproceedings{k,\n", "  booktitle = {Venue},\n"),
            ("preprint", "@misc{k,\n", "  howpublished = {Venue},\n"),
            ("other", "@misc{k,\n", "  howpublished = {Venue},\n"),
            ("anything else", "@misc{k,\n", "  howpublished = {Venue},\n"),
        ] {
            let entry = of_kind(kind, "10.1/x");
            assert!(entry.starts_with(opening) && entry.contains(venue), "{entry}");
            assert_eq!(entry.contains("  number = {3},\n"), kind == "article", "{entry}");
            assert!(!entry.contains("eprint"), "{entry}");
        }
        let arxiv = of_kind("preprint", "10.48550/arxiv.2304.05376");
        assert!(arxiv.contains("  eprint = {2304.05376},\n  archiveprefix = {arXiv},\n"), "{arxiv}");
        assert!(!of_kind("article", "10.48550/arxiv.2304.05376").contains("eprint"));
    }

    #[test]
    fn empty_fields_and_unusable_sources_are_left_out() {
        let bare = Source { key: "lee2020".into(), ..source("Ann Lee", None, "Only a title") };
        let entry = "@article{lee2020,\n  author = {Ann Lee},\n  title = {{Only a title}},\n}\n";
        assert_eq!(to_bibtex(std::slice::from_ref(&bare)), entry);

        let unkeyed = Source { key: String::new(), ..bare.clone() };
        let bad_key = Source { key: "lee 2020{".into(), ..bare.clone() };
        let repeated = Source { key: "LEE2020".into(), ..bare.clone() };
        let second = Source { key: "chen2021".into(), ..source("Bo Chen", Some(2021), "Second") };
        let all = to_bibtex(&[unkeyed, bare, bad_key, repeated, second]);
        assert!(all.starts_with(entry) && all[entry.len()..].starts_with("\n@article{chen2021,\n"), "{all}");
        assert_eq!(all.matches('@').count(), 2);
        assert_eq!(to_bibtex(&[]), "");
    }

    fn author_field(authors: &[&str]) -> Option<String> {
        let authors = authors.iter().map(|a| a.to_string()).collect();
        let entry = to_bibtex(&[Source { authors, ..source("", None, "T") }]);
        let line = entry.lines().find_map(|line| line.strip_prefix("  author = {"))?;
        line.strip_suffix("},").map(str::to_owned)
    }

    #[test]
    fn personal_names_are_written_so_bibtex_parses_them() {
        for (names, expected) in [
            (vec!["Ludwig van Beethoven", "John Smith,", "Plato"], "Ludwig van Beethoven and John Smith and Plato"),
            (
                vec!["Élodie Dupont", "María Ángeles Pérez"],
                r"{\'{E}}lodie Dupont and Mar{\'{i}}a {\'{A}}ngeles P{\'{e}}rez",
            ),
            (
                vec!["Jan Łukasiewicz", "Trần Đức Thế"],
                r"Jan {\L}ukasiewicz and Tr{\`{\^{a}}}n {\DJ}{\'{u}}c Th{\'{\^{e}}}",
            ),
            (vec!["Martin Luther King Jr.", "Robert Downey, Jr"], "King, Jr., Martin Luther and Downey, Jr, Robert"),
            (vec!["王伟", "Wei Wang", "🙂"], "Wei Wang"),
        ] {
            assert_eq!(author_field(&names).as_deref(), Some(expected));
        }
        assert_eq!(author_field(&["王伟"]), None);
    }

    #[test]
    fn organisations_and_names_with_commas_are_kept_whole() {
        for (name, expected) in [
            ("World Health Organization", "{World Health Organization}"),
            ("ATLAS Collaboration", "{ATLAS Collaboration}"),
            ("Barnes And Noble", "{Barnes And Noble}"),
            ("AT&T", r"{AT\&T}"),
            ("3M", "{3M}"),
            ("Smith [Ed.]", "{Smith [Ed.]}"),
            ("Bran, Andres M", "{Bran, Andres M}"),
            ("École Polytechnique (EPFL)", r"{\'{E}cole Polytechnique (EPFL)}"),
            (
                "Vinogradov Russian Language Institute, Russian Academy of Sciences",
                "{Vinogradov Russian Language Institute, Russian Academy of Sciences}",
            ),
        ] {
            assert_eq!(author_field(&[name]).as_deref(), Some(expected));
        }
    }

    #[test]
    fn an_authorless_entry_carries_a_short_title_as_its_label() {
        let report = source("", Some(2023), "Convalescent plasma and [immune] globulin: a review");
        assert!(to_bibtex(&[report]).contains("  key = {{Convalescent plasma and [immune]}},\n"));
        assert!(!to_bibtex(&[source("Ann Lee", Some(2023), "T")]).contains("key ="));
    }

    #[test]
    fn dois_and_urls_stay_literal() {
        let with = |doi: &str, url: &str| {
            let located = Source { doi: Some(doi.into()), url: Some(url.into()), ..source("Ann Lee", None, "T") };
            to_bibtex(&[located])
        };
        let sici = with(
            "10.1002/(sici)1098-1004(1998)11:5<410::aid-humu10>3.3.co;2-#",
            "https://doi.org/10.1002/(sici)1098-1004(1998)11:5%3C410::aid-humu10%3E3.3.co;2-%23",
        );
        assert!(sici.contains("  doi = {10.1002/(sici)1098-1004(1998)11:5<410::aid-humu10>3.3.co;2-#},\n"));
        assert!(!sici.contains("url ="), "a resolver link only repeats the DOI: {sici}");

        // Without a usable DOI, the resolver link is the only way to the work, so it stays.
        let unsafe_doi = with("10.1/a{b", "https://doi.org/10.1/a%7Bb");
        assert!(unsafe_doi.contains(r"  url = {https://doi.org/10.1/a\%7Bb},"), "{unsafe_doi}");

        let odd = with("10.3892/ijo_00000353", "https://example.org/~user/a_b?x=1&y=2#frag ment{}");
        assert!(odd.contains("  doi = {10.3892/ijo_00000353},\n"), "{odd}");
        assert!(odd.contains(r"  url = {https://example.org/~user/a_b?x=1&y=2\#frag\%20ment\%7B\%7D},"), "{odd}");

        assert!(!with("10.1/a{b", "https://example.org").contains("doi"));
    }

    #[test]
    fn an_index_record_cannot_smuggle_tex_commands_into_the_bibliography() {
        let hostile = "10.1234/x^^7d^^5cinput^^7b/etc/passwd^^7d";
        let located = Source {
            doi: Some(hostile.into()),
            url: Some(format!("https://doi.org/{hostile}")),
            venue: Some("Journal^^7d^^5cinput".into()),
            ..source("Ann^^7d Lee", None, "A title^^7d^^5cinput^^7b/etc/passwd^^7d")
        };
        let bib = to_bibtex(&[located]);
        assert!(!bib.contains("^^"), "TeX would read ^^7d as a closing brace: {bib}");
        assert!(!bib.contains("doi ="), "{bib}");
        for unsafe_doi in ["10.1/a%b", "10.1/a&b", "10.1/a$b", "10.1/a^b"] {
            let entry = to_bibtex(&[Source { doi: Some(unsafe_doi.into()), ..source("Ann Lee", None, "T") }]);
            assert!(!entry.contains("doi ="), "{unsafe_doi} would not survive TeX: {entry}");
        }
    }

    #[test]
    fn endless_author_lists_and_names_are_cut() {
        let letter = |n: usize| char::from(b'a' + n as u8);
        let name = |n: usize| format!("Ann Lee{}{}", letter(n / 26), letter(n % 26));
        let crowd = Source { authors: (0..150).map(name).collect(), ..source("", None, "T") };
        let bib = to_bibtex(&[crowd]);
        assert_eq!(bib.matches(" and ").count(), MAX_AUTHORS, "{bib}");
        assert!(bib.contains("Leedv") && bib.contains(" and others}") && !bib.contains("Leedw"), "{bib}");

        let endless = format!("R&D {}", "\\".repeat(5000));
        let author_line = to_bibtex(&[source(&endless, None, "T")]).lines().nth(1).unwrap().to_owned();
        assert!(author_line.len() < 20_000, "BibTeX holds at most 20,000 characters of a name: {}", author_line.len());
    }

    const HOSTILE: [&str; 13] = [
        "Braces { and } and }{ and {{{",
        "}}}} closing only",
        r"Back\slash \{ \} \\ \textbf{bold} \",
        "100% of R&D costs $5 #1 under_score ~tilde ^caret",
        "Emoji 🙂🚀 and CJK 深度学习 and kana カタカナ",
        "Accents: Ångström, naïve, Łódź, Gödel, Ñandú, Đà Nẵng, ǿ ế",
        "Line\nbreaks\r\nand\ttabs\u{b}and\u{0}controls\u{7f}\u{1b}[0m",
        "Math: α ≤ β × γ → ∞, ℝ², ½, x′",
        "Quotes “curly” ‘single’ «guillemets» \"straight\" — dashes – …",
        "%%% comment % looking",
        "@article{fake, title = {injected}}",
        "Brackets ] and [ and (parentheses) in [labels]",
        "\u{feff}\u{200b}\u{a0}\u{2009}zero width and odd spaces\u{202e}",
    ];

    fn hostile(text: &str, kind: &str) -> Source {
        Source {
            key: "k".into(),
            title: text.into(),
            authors: vec![text.into(), format!("Ann {text}"), format!("{text} Jr.")],
            year: Some(2020),
            venue: Some(text.into()),
            volume: Some(text.into()),
            issue: Some(text.into()),
            pages: Some(text.into()),
            doi: Some(format!("10.48550/arxiv.{text}")),
            url: Some(format!("https://example.org/{text}")),
            kind: kind.into(),
            ..Source::default()
        }
    }

    fn braces_balance(text: &str) -> bool {
        let mut depth = 0i32;
        let never_negative = text.chars().all(|c| {
            depth += i32::from(c == '{') - i32::from(c == '}');
            depth >= 0
        });
        never_negative && depth == 0
    }

    #[test]
    fn hostile_text_yields_ascii_with_balanced_braces() {
        for kind in ["article", "preprint", "book", "chapter", "proceedings", "other"] {
            for text in HOSTILE {
                let source = hostile(text, kind);
                let authorless = Source { authors: Vec::new(), ..source.clone() };
                for entry in [to_bibtex(&[source]), to_bibtex(&[authorless])] {
                    assert!(entry.is_ascii(), "{entry}");
                    assert!(braces_balance(&entry), "{entry}");
                    assert!(!entry.contains(r"\{") && !entry.contains(r"\}"), "{entry}");
                    assert!(entry.bytes().all(|b| b == b'\n' || !b.is_ascii_control()), "{entry:?}");
                    assert!(entry.starts_with('@') && entry.ends_with(",\n}\n"), "{entry}");
                    // One field per line, each a single balanced group: nothing was injected.
                    let fields: Vec<&str> = entry.lines().filter(|line| line.starts_with("  ")).collect();
                    assert_eq!(fields.len() + 2, entry.lines().count(), "{entry}");
                    for value in fields.iter().filter_map(|line| line.split_once(" = ")).map(|(_, value)| value) {
                        assert!(value.starts_with('{') && value.ends_with("},"), "{entry}");
                        assert!(braces_balance(value.trim_end_matches(',')), "{entry}");
                    }
                }
            }
        }
    }
}
