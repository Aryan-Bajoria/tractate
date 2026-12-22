//! Who wrote what: word-level attribution carried from version to version.

use std::time::{Duration, Instant};

use serde::Serialize;
use similar::{Algorithm, DiffOp, capture_diff_slices_deadline};

/// (author, length in UTF-16 code units). A document's spans cover it end to end.
pub type Span = (u32, u32);

const DIFF_BUDGET: Duration = Duration::from_secs(3);

/// Splits text into words, LaTeX control words, runs of blanks, single
/// newlines and single punctuation marks. Concatenating the tokens gives the text.
pub fn tokenize(text: &str) -> Vec<&str> {
    let mut tokens = Vec::new();
    let mut chars = text.char_indices().peekable();
    while let Some((start, c)) = chars.next() {
        let continues: fn(char) -> bool = match c {
            '\\' => |next| next.is_ascii_alphabetic(),
            ' ' | '\t' => |next| next == ' ' || next == '\t',
            c if c.is_alphanumeric() => char::is_alphanumeric,
            _ => |_| false,
        };
        let mut end = start + c.len_utf8();
        while let Some(&(at, next)) = chars.peek()
            && continues(next)
        {
            end = at + next.len_utf8();
            chars.next();
        }
        tokens.push(&text[start..end]);
    }
    tokens
}

fn utf16_len(s: &str) -> u32 {
    s.encode_utf16().count() as u32
}

fn diff_ops(old: &[&str], new: &[&str]) -> Vec<DiffOp> {
    capture_diff_slices_deadline(Algorithm::Myers, old, new, Some(Instant::now() + DIFF_BUDGET))
}

/// Attribution for a document with a single author.
pub fn initial(text: &str, author: u32) -> Vec<Span> {
    compress(std::iter::once((author, utf16_len(text))))
}

/// Attribution for `new_text`: text that survives from the old version keeps
/// its author, everything inserted or changed belongs to `author`.
pub fn attribute(old_text: &str, old_spans: &[Span], new_text: &str, author: u32) -> Vec<Span> {
    let old = tokenize(old_text);
    let new = tokenize(new_text);
    let old_authors = token_authors(&old, old_spans, author);
    let mut new_authors = vec![author; new.len()];
    for op in diff_ops(&old, &new) {
        if let DiffOp::Equal { old_index, new_index, len } = op {
            new_authors[new_index..new_index + len].copy_from_slice(&old_authors[old_index..old_index + len]);
        }
    }
    compress(new.iter().zip(new_authors).map(|(token, who)| (who, utf16_len(token))))
}

/// The author of each token, read from the spans at the token's first code unit.
fn token_authors(tokens: &[&str], spans: &[Span], fallback: u32) -> Vec<u32> {
    let mut spans = spans.iter().copied();
    let (mut who, mut left) = spans.next().unwrap_or((fallback, u32::MAX));
    tokens
        .iter()
        .map(|token| {
            while left == 0 {
                (who, left) = spans.next().unwrap_or((who, u32::MAX));
            }
            let owner = who;
            let mut need = utf16_len(token);
            while need > 0 {
                let take = need.min(left);
                need -= take;
                left -= take;
                if left == 0 && need > 0 {
                    (who, left) = spans.next().unwrap_or((who, u32::MAX));
                }
            }
            owner
        })
        .collect()
}

fn compress(runs: impl Iterator<Item = Span>) -> Vec<Span> {
    let mut out: Vec<Span> = Vec::new();
    for (who, len) in runs.filter(|r| r.1 > 0) {
        match out.last_mut() {
            Some(last) if last.0 == who => last.1 += len,
            _ => out.push((who, len)),
        }
    }
    out
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Op {
    Equal,
    Insert,
    Delete,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Segment {
    pub op: Op,
    pub text: String,
}

/// Word-level differences between two texts, in reading order.
pub fn diff(old_text: &str, new_text: &str) -> Vec<Segment> {
    let old = tokenize(old_text);
    let new = tokenize(new_text);
    let mut out: Vec<Segment> = Vec::new();
    let mut push = |op: Op, tokens: &[&str]| {
        if tokens.is_empty() {
            return;
        }
        match out.last_mut() {
            Some(last) if last.op == op => tokens.iter().for_each(|t| last.text.push_str(t)),
            _ => out.push(Segment { op, text: tokens.concat() }),
        }
    };
    for op in diff_ops(&old, &new) {
        match op {
            DiffOp::Equal { old_index, len, .. } => push(Op::Equal, &old[old_index..old_index + len]),
            DiffOp::Delete { old_index, old_len, .. } => push(Op::Delete, &old[old_index..old_index + old_len]),
            DiffOp::Insert { new_index, new_len, .. } => push(Op::Insert, &new[new_index..new_index + new_len]),
            DiffOp::Replace { old_index, old_len, new_index, new_len } => {
                push(Op::Delete, &old[old_index..old_index + old_len]);
                push(Op::Insert, &new[new_index..new_index + new_len]);
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Expands spans to one author per UTF-16 code unit, paired with the text.
    fn by_author(text: &str, spans: &[Span]) -> Vec<(u32, String)> {
        let units: Vec<u16> = text.encode_utf16().collect();
        let mut at = 0;
        spans
            .iter()
            .map(|&(who, len)| {
                let piece = String::from_utf16(&units[at..at + len as usize]).unwrap();
                at += len as usize;
                (who, piece)
            })
            .collect()
    }

    fn total(spans: &[Span]) -> u32 {
        spans.iter().map(|s| s.1).sum()
    }

    #[test]
    fn tokens_concatenate_to_the_text() {
        let text = "We \\emph{prove}\tthat  x_1 ≤ 2,\n\nnaïve 𝒳 café.\\\\ \\% done";
        let tokens = tokenize(text);
        assert_eq!(tokens.concat(), text);
        assert!(tokens.contains(&"\\emph"));
        assert!(tokens.contains(&"naïve"));
        assert!(tokens.contains(&"  "));
        assert_eq!(tokens.iter().filter(|t| **t == "\n").count(), 2);
        assert!(tokenize("").is_empty());
    }

    #[test]
    fn appended_text_belongs_to_the_new_author() {
        let old = "Alpha beta.";
        let spans = initial(old, 1);
        let new = "Alpha beta. Gamma delta.";
        let out = attribute(old, &spans, new, 2);
        assert_eq!(by_author(new, &out), [(1, "Alpha beta.".into()), (2, " Gamma delta.".into())]);
    }

    #[test]
    fn a_changed_word_changes_hands_and_the_rest_does_not() {
        let old = "The quick brown fox jumps.";
        let new = "The quick red fox jumps.";
        let out = attribute(old, &initial(old, 1), new, 2);
        assert_eq!(by_author(new, &out), [(1, "The quick ".into()), (2, "red".into()), (1, " fox jumps.".into())]);
    }

    #[test]
    fn attribution_survives_a_chain_of_edits() {
        let v1 = "One two three.";
        let s1 = initial(v1, 1);
        let v2 = "One two three. Four five.";
        let s2 = attribute(v1, &s1, v2, 2);
        let v3 = "Zero. One 2 three. Four five.";
        let s3 = attribute(v2, &s2, v3, 3);
        assert_eq!(
            by_author(v3, &s3),
            [
                (3, "Zero. ".into()),
                (1, "One ".into()),
                (3, "2".into()),
                (1, " three.".into()),
                (2, " Four five.".into())
            ]
        );
    }

    #[test]
    fn deleting_text_keeps_remaining_authors() {
        let old = "Keep this. Drop this. Keep that.";
        let spans = vec![(1, 10), (2, 11), (3, 11)];
        assert_eq!(total(&spans), utf16_len(old));
        let new = "Keep this. Keep that.";
        let out = by_author(new, &attribute(old, &spans, new, 9));
        assert!(out.iter().all(|(who, _)| *who != 9), "nothing new was written");
        assert_eq!(out.first(), Some(&(1, "Keep this.".into())));
        assert!(out.last().is_some_and(|(who, text)| *who == 3 && text.ends_with("Keep that.")));
    }

    #[test]
    fn lengths_are_utf16_and_cover_the_text() {
        let old = "naïve 𝒳";
        let new = "naïve 𝒳 and 😀 more";
        let out = attribute(old, &initial(old, 1), new, 2);
        assert_eq!(total(&out), utf16_len(new));
        assert_eq!(utf16_len("𝒳"), 2);
        assert_eq!(by_author(new, &out)[0], (1, "naïve 𝒳".into()));
    }

    #[test]
    fn broken_or_missing_old_spans_do_not_panic() {
        let old = "some old text here";
        for spans in [vec![], vec![(1, 3)], vec![(1, 400)], vec![(1, 0), (2, 2)]] {
            let out = attribute(old, &spans, "some new text here", 5);
            assert_eq!(total(&out), 18);
        }
        assert!(attribute("x", &[(1, 1)], "", 2).is_empty());
        assert_eq!(attribute("", &[], "fresh", 2), [(2, 5)]);
    }

    #[test]
    fn identical_text_keeps_every_span() {
        let text = "A b c d.";
        let spans = vec![(1, 2), (2, 2), (3, 4)];
        assert_eq!(attribute(text, &spans, text, 7), spans);
    }

    #[test]
    fn diff_reports_insertions_and_deletions_in_order() {
        let segments = diff("The quick brown fox.", "The slow brown fox jumps.");
        let ops: Vec<_> = segments.iter().map(|s| (s.op, s.text.as_str())).collect();
        assert_eq!(
            ops,
            [
                (Op::Equal, "The "),
                (Op::Delete, "quick"),
                (Op::Insert, "slow"),
                (Op::Equal, " brown fox"),
                (Op::Insert, " jumps"),
                (Op::Equal, "."),
            ]
        );
        let rebuilt = |keep: Op| -> String {
            segments.iter().filter(|s| s.op == Op::Equal || s.op == keep).map(|s| s.text.as_str()).collect()
        };
        assert_eq!(rebuilt(Op::Delete), "The quick brown fox.");
        assert_eq!(rebuilt(Op::Insert), "The slow brown fox jumps.");
        assert!(diff("same", "same").iter().all(|s| s.op == Op::Equal));
    }
}
