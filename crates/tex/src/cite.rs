//! Citation commands in LaTeX source, checked against the bibliography.

use std::collections::HashSet;
use std::ops::Range;

pub(crate) const COMMANDS: [&str; 14] = [
    "cite",
    "citep",
    "citet",
    "citealp",
    "citealt",
    "citeauthor",
    "citeyear",
    "citeyearpar",
    "citenum",
    "parencite",
    "textcite",
    "autocite",
    "footcite",
    "nocite",
];

struct Cite {
    /// The whole command, from the backslash to the closing brace.
    range: Range<usize>,
    keys: Range<usize>,
}

/// Every `\cite…{keys}` and `\nocite{keys}` command, natbib variants included.
fn cites(tex: &str) -> Vec<Cite> {
    let bytes = tex.as_bytes();
    let mut out = Vec::new();
    for (start, _) in tex.match_indices('\\') {
        let rest = &tex[start + 1..];
        let name_len = rest.bytes().take_while(u8::is_ascii_alphabetic).count();
        if !COMMANDS.contains(&rest[..name_len].to_ascii_lowercase().as_str()) {
            continue;
        }
        let mut i = start + 1 + name_len;
        if bytes.get(i) == Some(&b'*') {
            i += 1;
        }
        while bytes.get(i) == Some(&b'[') {
            match tex[i..].find(']') {
                Some(n) => i += n + 1,
                None => break,
            }
        }
        if bytes.get(i) != Some(&b'{') {
            continue;
        }
        if let Some(close) = tex[i..].find('}') {
            out.push(Cite { range: start..i + close + 1, keys: i + 1..i + close });
        }
    }
    out
}

fn split_keys(keys: &str) -> impl Iterator<Item = &str> {
    keys.split(',').map(str::trim).filter(|k| !k.is_empty())
}

/// Keys cited in the source, in first-use order, without repeats.
pub fn cited_keys(tex: &str) -> Vec<String> {
    let mut seen = HashSet::new();
    cites(tex)
        .iter()
        .flat_map(|c| split_keys(&tex[c.keys.clone()]))
        .filter(|k| *k != "*" && seen.insert(*k))
        .map(str::to_owned)
        .collect()
}

/// Entry keys defined in a BibTeX file.
pub fn bib_keys(bib: &str) -> HashSet<String> {
    bib.lines()
        .filter_map(|line| {
            let entry = line.trim_start().strip_prefix('@')?;
            let (kind, rest) = entry.split_once('{')?;
            let key = rest.split(',').next()?.trim();
            let is_entry = !matches!(kind.trim().to_ascii_lowercase().as_str(), "comment" | "string" | "preamble");
            (is_entry && !key.is_empty()).then(|| key.to_owned())
        })
        .collect()
}

/// Removes citations of keys that are not in `known`. A command left with no
/// keys is removed along with the space or tie before it. Returns the new
/// source and the keys that were dropped.
pub fn strip_unknown(tex: &str, known: &HashSet<String>) -> (String, Vec<String>) {
    let mut out = String::with_capacity(tex.len());
    let mut dropped = Vec::new();
    let mut last = 0;
    for cite in cites(tex) {
        let all: Vec<&str> = split_keys(&tex[cite.keys.clone()]).collect();
        let kept: Vec<&str> = all.iter().copied().filter(|k| *k == "*" || known.contains(*k)).collect();
        if kept.len() == all.len() {
            continue;
        }
        dropped.extend(all.iter().filter(|k| !kept.contains(k)).map(|k| (*k).to_owned()));
        if kept.is_empty() {
            out.push_str(tex[last..cite.range.start].trim_end_matches([' ', '~']));
        } else {
            out.push_str(&tex[last..cite.keys.start]);
            out.push_str(&kept.join(","));
            out.push('}');
        }
        last = cite.range.end;
    }
    out.push_str(&tex[last..]);
    (out, dropped)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn known(keys: &[&str]) -> HashSet<String> {
        keys.iter().map(|k| (*k).to_owned()).collect()
    }

    #[test]
    fn finds_keys_across_variants() {
        let tex =
            r"A \citep{a2020x, b2021y} and \citet*[see][p.~3]{c2019z}; again \cite{a2020x}. \nocite{*} \citeauthor{d}";
        assert_eq!(cited_keys(tex), ["a2020x", "b2021y", "c2019z", "d"]);
        assert!(cited_keys(r"\citation{x} \citetext{see there} \cited{y}").is_empty());
    }

    #[test]
    fn bib_keys_skip_non_entries() {
        let bib =
            "@article{smith2020deep,\n title={x}\n}\n@comment{ignored,}\n  @Misc{ doe2021 ,\n}\n@string{foo = {bar}}";
        assert_eq!(bib_keys(bib), known(&["smith2020deep", "doe2021"]));
    }

    #[test]
    fn strips_only_unknown_keys() {
        let tex = r"Shown before~\citep{good, bad} and claimed \citep{worse}. Also \citet[p.~2]{good} holds.";
        let (out, dropped) = strip_unknown(tex, &known(&["good"]));
        assert_eq!(out, r"Shown before~\citep{good} and claimed. Also \citet[p.~2]{good} holds.");
        assert_eq!(dropped, ["bad", "worse"]);
    }

    #[test]
    fn unchanged_when_everything_is_known() {
        let tex = r"Fine \citep{a,b}.";
        let (out, dropped) = strip_unknown(tex, &known(&["a", "b"]));
        assert_eq!(out, tex);
        assert!(dropped.is_empty());
    }
}
