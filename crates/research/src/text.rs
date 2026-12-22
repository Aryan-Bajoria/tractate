//! Text normalisers shared by the backends, the merger and the BibTeX writer.

use unicode_normalization::UnicodeNormalization;

/// Tags that separate blocks of text; removing one leaves a space behind.
const BLOCK_TAGS: &str = "p title sec br div li list list-item label";
/// Face markup that publishers deposit entity-escaped (`&lt;i&gt;`).
const FACE_TAGS: &str = "i b u em strong sub sup scp sc tt span font italic bold";

/// Whether `word` is one of the space-separated `words`.
pub(crate) fn listed(words: &str, word: &str) -> bool {
    words.split_whitespace().any(|listed| listed == word)
}

/// Trims and collapses every run of whitespace to one space.
pub(crate) fn collapse_ws(s: &str) -> String {
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Plain text of a string that may carry JATS, HTML or MathML markup.
/// Crossref deposits hold both real tags and entity-escaped ones, so tags are
/// removed, entities decoded, and then only known face markup is removed again:
/// a decoded `a < b` or `x<y and y>z` is prose, not a tag.
pub(crate) fn strip_markup(s: &str) -> String {
    let decoded = decode_entities(&remove_tags(s, |_| true));
    collapse_ws(&remove_tags(&decoded, |tag| listed(BLOCK_TAGS, tag) || listed(FACE_TAGS, tag)))
}

fn remove_tags(s: &str, strip: impl Fn(&str) -> bool) -> String {
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    while let Some(lt) = rest.find('<') {
        out.push_str(&rest[..lt]);
        let after = &rest[lt + 1..];
        match tag(after).filter(|(name, _)| strip(name)) {
            Some((name, len)) => {
                if listed(BLOCK_TAGS, &name) {
                    out.push(' ');
                }
                rest = &after[len..];
            }
            None => {
                out.push('<');
                rest = after;
            }
        }
    }
    out.push_str(rest);
    out
}

/// Reads `name attrs>` or `/name>` following a `<`: the lowercase local name
/// and the byte length up to and including `>`.
fn tag(after: &str) -> Option<(String, usize)> {
    let end = after.find(['<', '>']).filter(|&i| after.as_bytes()[i] == b'>')?;
    let inner = after[..end].trim_start_matches('/');
    let name_len = inner.find(|c: char| !(c.is_ascii_alphanumeric() || ":-_".contains(c))).unwrap_or(inner.len());
    let (name, attrs) = inner.split_at(name_len);
    let local = name.rsplit(':').next().unwrap_or(name);
    // `a<b and c>d` is a comparison: what follows a tag name is nothing, `/`, or attributes.
    let attrs = attrs.trim_end_matches('/');
    let well_formed = local.starts_with(|c: char| c.is_ascii_alphabetic())
        && (attrs.trim().is_empty() || attrs.starts_with(char::is_whitespace) && attrs.contains('='));
    well_formed.then(|| (local.to_ascii_lowercase(), end + 1))
}

fn decode_entities(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    while let Some(amp) = rest.find('&') {
        out.push_str(&rest[..amp]);
        let after = &rest[amp + 1..];
        let decoded = after.find(';').filter(|&i| i <= 8).and_then(|i| Some((entity(&after[..i])?, i + 1)));
        match decoded {
            Some((c, len)) => {
                out.push(c);
                rest = &after[len..];
            }
            None => {
                out.push('&');
                rest = after;
            }
        }
    }
    out.push_str(rest);
    out
}

fn entity(name: &str) -> Option<char> {
    Some(match name {
        "amp" => '&',
        "lt" => '<',
        "gt" => '>',
        "quot" => '"',
        "apos" => '\'',
        "nbsp" => ' ',
        _ => {
            let code = name.strip_prefix('#')?;
            let n = match code.strip_prefix(['x', 'X']) {
                Some(hex) => u32::from_str_radix(hex, 16).ok()?,
                None => code.parse().ok()?,
            };
            char::from_u32(n)?
        }
    })
}

/// Drops a leading "Abstract" heading. Crossref keeps it as a JATS title and
/// OpenAlex as the first indexed word. It is only a heading when a new
/// sentence follows: "Abstract interpretation is…" is prose.
pub(crate) fn strip_abstract_heading(s: &str) -> &str {
    let Some(tail) = s.get(8..).filter(|_| s[..8].eq_ignore_ascii_case("abstract")) else {
        return s;
    };
    let body = tail.trim_start_matches([':', '.']).trim_start();
    let heading = tail.starts_with([':', '.'])
        || tail.starts_with(char::is_whitespace) && body.starts_with(|c: char| c.is_uppercase() || c.is_numeric())
        || tail.is_empty();
    if heading { body } else { s }
}

/// Bare lowercase DOI, without resolver prefix; `None` when it is not a DOI.
pub(crate) fn normalize_doi(raw: &str) -> Option<String> {
    let lower = raw.trim().to_lowercase();
    let doi = match lower.split_once("doi.org/") {
        Some((resolver, doi)) if resolver.starts_with("http") => doi,
        _ => lower.strip_prefix("doi:").unwrap_or(&lower),
    };
    Some(doi.trim()).filter(|doi| doi.starts_with("10.")).map(str::to_owned)
}

/// Resolver URL for a DOI. Old SICI DOIs contain `<`, `>` and `#`, which would
/// otherwise cut the URL short or start a fragment.
pub(crate) fn doi_url(doi: &str) -> String {
    format!("https://doi.org/{}", percent_encode(doi, "%#?"))
}

/// A link from an index record, kept only if it is a web address: these are shown as links to the reader.
pub(crate) fn web_link(link: Option<String>) -> Option<String> {
    link.map(|l| l.trim().to_owned()).filter(|l| l.starts_with("https://") || l.starts_with("http://"))
}

/// Percent-encodes what may not appear literally in a URL, plus `extra`.
pub(crate) fn percent_encode(s: &str, extra: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        if c.is_ascii_graphic() && !r#""<>\^`{|}"#.contains(c) && !extra.contains(c) {
            out.push(c);
        } else {
            for byte in c.encode_utf8(&mut [0; 4]).bytes() {
                out += &format!("%{byte:02X}");
            }
        }
    }
    out
}

/// The arXiv identifier inside an arXiv-registered DOI (`10.48550/arxiv.<id>`).
pub(crate) fn arxiv_id(doi: &str) -> Option<&str> {
    let prefix = doi.get(..15).filter(|p| p.eq_ignore_ascii_case("10.48550/arxiv."))?;
    Some(&doi[prefix.len()..]).filter(|id| !id.is_empty())
}

/// `first--last`, or just `first` for a single page or article number.
pub(crate) fn page_range(first: &str, last: Option<&str>) -> String {
    let (first, last) = (first.trim(), last.unwrap_or_default().trim());
    if last.is_empty() || last == first { first.to_owned() } else { format!("{first}--{last}") }
}

/// Letters and digits only, lowercase, accents removed: equal for two copies
/// of a title or name that differ in case, punctuation or typesetting.
pub(crate) fn match_key(s: &str) -> String {
    s.nfkd().filter(|c| c.is_alphanumeric()).flat_map(char::to_lowercase).collect()
}

/// Splits "Given Family" into given names, family name and a generational
/// suffix ("Jr."), which would otherwise pass for the family name.
pub(crate) fn name_parts(name: &str) -> (Vec<&str>, &str, Option<&str>) {
    let mut words: Vec<&str> = name.split_whitespace().collect();
    // "Li II" is a given and a family name; a suffix needs both before it.
    let count = words.len();
    let suffix = words.pop_if(|word| count > 2 && listed("Jr Sr II III IV", word.trim_end_matches('.')));
    let family = words.pop().unwrap_or_default();
    (words, family.trim_end_matches(','), suffix)
}

/// ASCII rendering of Latin text: accents removed, ligatures spelled out,
/// everything else dropped.
pub(crate) fn fold_ascii(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.nfd() {
        match c {
            c if c.is_ascii() => out.push(c),
            'ß' => out.push_str("ss"),
            'æ' => out.push_str("ae"),
            'Æ' => out.push_str("AE"),
            'œ' => out.push_str("oe"),
            'Œ' => out.push_str("OE"),
            'þ' => out.push_str("th"),
            'Þ' => out.push_str("Th"),
            'ø' => out.push('o'),
            'Ø' => out.push('O'),
            'ł' => out.push('l'),
            'Ł' => out.push('L'),
            'đ' | 'ð' => out.push('d'),
            'Đ' | 'Ð' => out.push('D'),
            'ı' => out.push('i'),
            _ => {}
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_web_addresses_are_kept_as_links() {
        assert_eq!(web_link(Some(" https://example.org/a ".into())).as_deref(), Some("https://example.org/a"));
        for unsafe_link in ["javascript:alert(1)", "data:text/html,x", "//example.org", "ftp://example.org", ""] {
            assert_eq!(web_link(Some(unsafe_link.into())), None, "{unsafe_link}");
        }
        assert_eq!(web_link(None), None);
    }

    #[test]
    fn markup_is_removed_and_entities_decoded() {
        assert_eq!(
            strip_markup("<jats:title>Abstract</jats:title><jats:p>Large  models</jats:p>"),
            "Abstract Large models"
        );
        assert_eq!(strip_markup("<scp>T</scp>reebase: an<scp>R</scp>package"), "Treebase: anRpackage");
        assert_eq!(strip_markup("The role of\n   <scp>AI</scp>\n   in ecology"), "The role of AI in ecology");
        assert_eq!(strip_markup("de &lt;i&gt;Tectona grandis&lt;/i&gt; L."), "de Tectona grandis L.");
        assert_eq!(strip_markup("&lt;title&gt;WIDGET&lt;/title&gt;"), "WIDGET");
        assert_eq!(strip_markup("Pitt Street &amp; Martin Place &#8211; x&#x41;"), "Pitt Street & Martin Place – xA");
        assert_eq!(strip_markup("H<sub>2</sub>O and <mml:math><mml:mi>x</mml:mi></mml:math>"), "H2O and x");
    }

    #[test]
    fn prose_with_angle_brackets_survives() {
        assert_eq!(strip_markup("p &lt; 0.05 and q &gt; 1"), "p < 0.05 and q > 1");
        assert_eq!(strip_markup("when x&lt;y and y&gt;z"), "when x<y and y>z");
        assert_eq!(strip_markup("R&D; AT&T &unknown; 5 < 6"), "R&D; AT&T &unknown; 5 < 6");
        assert_eq!(strip_markup("a<b and c>d, a&lt;i and j&gt;k"), "a<b and c>d, a<i and j>k");
        assert_eq!(
            strip_markup(r#"see <ext-link xlink:href="https://x.org/a">here</ext-link><br/>now"#),
            "see here now"
        );
    }

    #[test]
    fn abstract_heading_is_dropped_only_when_it_is_a_heading() {
        assert_eq!(strip_abstract_heading("Abstract Large language models"), "Large language models");
        assert_eq!(strip_abstract_heading("ABSTRACT Understanding the effects"), "Understanding the effects");
        assert_eq!(strip_abstract_heading("Abstract: we show"), "we show");
        assert_eq!(strip_abstract_heading("Abstract"), "");
        assert_eq!(
            strip_abstract_heading("Abstract interpretation is a theory"),
            "Abstract interpretation is a theory"
        );
        assert_eq!(strip_abstract_heading("Abstraction matters"), "Abstraction matters");
        assert_eq!(strip_abstract_heading("Übersicht"), "Übersicht");
    }

    #[test]
    fn dois_are_normalised_and_urls_stay_resolvable() {
        assert_eq!(
            normalize_doi(" https://doi.org/10.1038/S42256-024-00832-8 ").as_deref(),
            Some("10.1038/s42256-024-00832-8")
        );
        assert_eq!(normalize_doi("doi:10.1/X").as_deref(), Some("10.1/x"));
        assert_eq!(normalize_doi("http://dx.doi.org/10.1/x").as_deref(), Some("10.1/x"));
        assert_eq!(normalize_doi("10.1/doi.org/x").as_deref(), Some("10.1/doi.org/x"));
        assert_eq!(normalize_doi("https://example.org/paper"), None);
        assert_eq!(normalize_doi(""), None);
        assert_eq!(
            doi_url("10.1002/(sici)1098-1004(1998)11:5<410::aid-humu10>3.3.co;2-#"),
            "https://doi.org/10.1002/(sici)1098-1004(1998)11:5%3C410::aid-humu10%3E3.3.co;2-%23"
        );
    }

    #[test]
    fn arxiv_ids_come_from_arxiv_dois_only() {
        assert_eq!(arxiv_id("10.48550/arxiv.2304.05376"), Some("2304.05376"));
        assert_eq!(arxiv_id("10.48550/arXiv.astro-ph/0601001"), Some("astro-ph/0601001"));
        assert_eq!(arxiv_id("10.48550/arxiv."), None);
        assert_eq!(arxiv_id("10.1038/s42256-024-00832-8"), None);
    }

    #[test]
    fn page_ranges() {
        assert_eq!(page_range("525", Some("535")), "525--535");
        assert_eq!(page_range("145", Some("145")), "145");
        assert_eq!(page_range("e33693", None), "e33693");
        assert_eq!(page_range(" 7 ", Some("")), "7");
    }

    #[test]
    fn match_keys_ignore_case_accents_and_punctuation() {
        assert_eq!(
            match_key("ChemCrow: Augmenting large-language models"),
            match_key("Chemcrow – augmenting large language models.")
        );
        assert_eq!(match_key("Naïve Bayes"), "naivebayes");
        assert_eq!(match_key("深度学习"), "深度学习");
        assert_eq!(match_key("?!"), "");
    }

    #[test]
    fn names_split_into_given_family_and_suffix() {
        assert_eq!(name_parts("Andres M. Bran"), (vec!["Andres", "M."], "Bran", None));
        assert_eq!(name_parts("Martin Luther King Jr."), (vec!["Martin", "Luther"], "King", Some("Jr.")));
        assert_eq!(name_parts("Robert Downey, Jr"), (vec!["Robert"], "Downey", Some("Jr")));
        assert_eq!(name_parts("Henry Ford II"), (vec!["Henry"], "Ford", Some("II")));
        assert_eq!(name_parts("Li II"), (vec!["Li"], "II", None));
        assert_eq!(name_parts("Plato"), (vec![], "Plato", None));
        assert_eq!(name_parts(""), (vec![], "", None));
    }

    #[test]
    fn folding_keeps_latin_letters() {
        assert_eq!(
            fold_ascii("Lála Müller Øystein Weiß Łukasz Þór Æsir"),
            "Lala Muller Oystein Weiss Lukasz Thor AEsir"
        );
        assert_eq!(fold_ascii("O’Donoghue 王伟 Иван"), "ODonoghue  ");
    }
}
