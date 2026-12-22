//! Unicode to ASCII LaTeX, so pdfLaTeX never meets a character it cannot typeset.

use unicode_normalization::UnicodeNormalization;

/// Escapes plain text (a title, a name) for use in LaTeX or a BibTeX field.
pub fn escape_text(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 8);
    for c in s.nfc() {
        match c {
            '\\' => out.push_str(r"\textbackslash{}"),
            '~' => out.push_str(r"\textasciitilde{}"),
            '^' => out.push_str(r"\textasciicircum{}"),
            '{' | '}' | '$' | '&' | '#' | '_' | '%' => {
                out.push('\\');
                out.push(c);
            }
            _ => push_char(&mut out, c),
        }
    }
    out
}

/// Whether every letter of `s` survives `escape_text`. Text in a script that cannot be set here does not,
/// and would be printed with holes in it.
pub fn is_typesettable(s: &str) -> bool {
    s.chars().filter(|c| c.is_alphabetic() && !c.is_ascii()).all(|c| {
        let mut out = String::new();
        push_char(&mut out, c);
        !out.is_empty()
    })
}

/// Rewrites every non-ASCII character in LaTeX source. ASCII passes through
/// untouched, so existing markup keeps its meaning.
pub fn asciify(s: &str) -> String {
    if s.is_ascii() {
        return s.to_owned();
    }
    let mut out = String::with_capacity(s.len() + 16);
    for c in s.nfc() {
        push_char(&mut out, c);
    }
    out
}

fn push_char(out: &mut String, c: char) {
    if c.is_ascii() {
        out.push(c);
    } else if let Some(t) = text_symbol(c) {
        out.push_str(t);
    } else if let Some(m) = math_symbol(c) {
        out.push_str(r"\ensuremath{");
        out.push_str(m);
        out.push('}');
    } else {
        push_accented(out, c);
    }
}

/// Decomposes a letter into its base and combining marks and nests one accent
/// macro per mark. Anything that cannot be expressed is dropped.
fn push_accented(out: &mut String, c: char) {
    let mut parts = c.nfd();
    let Some(base) = parts.next() else { return };
    let base = match base {
        b if b.is_ascii_alphabetic() => b.to_string(),
        b => match text_symbol(b) {
            Some(t) => t.to_owned(),
            None => return,
        },
    };
    let mut body = base;
    for mark in parts {
        if let Some(macro_name) = accent(mark) {
            body = format!("\\{macro_name}{{{body}}}");
        }
    }
    out.push_str(&body);
}

fn accent(mark: char) -> Option<&'static str> {
    Some(match mark {
        '\u{300}' => "`",
        '\u{301}' => "'",
        '\u{302}' => "^",
        '\u{303}' => "~",
        '\u{304}' => "=",
        '\u{306}' => "u",
        '\u{307}' => ".",
        '\u{308}' => "\"",
        '\u{30a}' => "r",
        '\u{30b}' => "H",
        '\u{30c}' => "v",
        '\u{323}' => "d",
        '\u{327}' => "c",
        '\u{328}' => "k",
        _ => return None,
    })
}

fn text_symbol(c: char) -> Option<&'static str> {
    Some(match c {
        '\u{a0}' => "~",
        '\u{2009}' | '\u{202f}' => r"\,",
        '\u{2002}' | '\u{2003}' => " ",
        '\u{ad}' | '\u{200b}' | '\u{200c}' | '\u{200d}' | '\u{2060}' | '\u{feff}' => "",
        '‘' => "`",
        '’' => "'",
        '‚' => ",",
        '“' => "``",
        '”' => "''",
        '„' => ",,",
        '«' => r"\guillemotleft{}",
        '»' => r"\guillemotright{}",
        '‐' | '‑' => "-",
        '–' => "--",
        '—' | '―' => "---",
        '…' => r"\ldots{}",
        '•' => r"\textbullet{}",
        '¡' => r"!`",
        '¿' => r"?`",
        '§' => r"\S{}",
        '¶' => r"\P{}",
        '©' => r"\copyright{}",
        '®' => r"\textregistered{}",
        '™' => r"\texttrademark{}",
        '€' => r"\texteuro{}",
        '£' => r"\pounds{}",
        'ß' => r"{\ss}",
        'æ' => r"{\ae}",
        'Æ' => r"{\AE}",
        'œ' => r"{\oe}",
        'Œ' => r"{\OE}",
        'ø' => r"{\o}",
        'Ø' => r"{\O}",
        'ł' => r"{\l}",
        'Ł' => r"{\L}",
        'đ' => r"{\dj}",
        'Đ' => r"{\DJ}",
        'ð' => r"{\dh}",
        'Ð' => r"{\DH}",
        'þ' => r"{\th}",
        'Þ' => r"{\TH}",
        'ı' => r"{\i}",
        _ => return None,
    })
}

fn math_symbol(c: char) -> Option<&'static str> {
    Some(match c {
        '×' => r"\times",
        '÷' => r"\div",
        '±' => r"\pm",
        '−' => "-",
        '·' | '⋅' => r"\cdot",
        '∘' => r"\circ",
        '°' => r"^\circ",
        '′' => "'",
        '″' => "''",
        '¹' => "^{1}",
        '²' => "^{2}",
        '³' => "^{3}",
        '½' => r"\frac{1}{2}",
        '≤' => r"\leq",
        '≥' => r"\geq",
        '≠' => r"\neq",
        '≈' => r"\approx",
        '≡' => r"\equiv",
        '∼' => r"\sim",
        '≪' => r"\ll",
        '≫' => r"\gg",
        '∝' => r"\propto",
        '∞' => r"\infty",
        '→' => r"\rightarrow",
        '←' => r"\leftarrow",
        '↔' => r"\leftrightarrow",
        '⇒' => r"\Rightarrow",
        '⇐' => r"\Leftarrow",
        '⇔' => r"\Leftrightarrow",
        '↦' => r"\mapsto",
        '∈' => r"\in",
        '∉' => r"\notin",
        '⊂' => r"\subset",
        '⊆' => r"\subseteq",
        '∪' => r"\cup",
        '∩' => r"\cap",
        '∅' => r"\emptyset",
        '∀' => r"\forall",
        '∃' => r"\exists",
        '¬' => r"\neg",
        '∧' => r"\wedge",
        '∨' => r"\vee",
        '⊕' => r"\oplus",
        '⊗' => r"\otimes",
        '∑' => r"\sum",
        '∏' => r"\prod",
        '∫' => r"\int",
        '√' => r"\surd",
        '∂' => r"\partial",
        '∇' => r"\nabla",
        '⟨' => r"\langle",
        '⟩' => r"\rangle",
        '‖' => r"\|",
        'ℓ' => r"\ell",
        'ℝ' => r"\mathbb{R}",
        'ℕ' => r"\mathbb{N}",
        'ℤ' => r"\mathbb{Z}",
        'ℚ' => r"\mathbb{Q}",
        'ℂ' => r"\mathbb{C}",
        'µ' | 'μ' => r"\mu",
        'α' => r"\alpha",
        'β' => r"\beta",
        'γ' => r"\gamma",
        'δ' => r"\delta",
        'ε' | 'ϵ' => r"\epsilon",
        'ζ' => r"\zeta",
        'η' => r"\eta",
        'θ' | 'ϑ' => r"\theta",
        'ι' => r"\iota",
        'κ' => r"\kappa",
        'λ' => r"\lambda",
        'ν' => r"\nu",
        'ξ' => r"\xi",
        'π' => r"\pi",
        'ρ' => r"\rho",
        'σ' => r"\sigma",
        'ς' => r"\varsigma",
        'τ' => r"\tau",
        'υ' => r"\upsilon",
        'φ' | 'ϕ' => r"\phi",
        'χ' => r"\chi",
        'ψ' => r"\psi",
        'ω' => r"\omega",
        'Γ' => r"\Gamma",
        'Δ' | '∆' => r"\Delta",
        'Θ' => r"\Theta",
        'Λ' => r"\Lambda",
        'Ξ' => r"\Xi",
        'Π' => r"\Pi",
        'Σ' => r"\Sigma",
        'Φ' => r"\Phi",
        'Ψ' => r"\Psi",
        'Ω' => r"\Omega",
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_text_that_keeps_all_its_letters_is_typesettable() {
        assert!(is_typesettable("Łódź, Gödel and Ñandú: a naïve α–β study"));
        assert!(!is_typesettable("深度学习 for vision"));
        assert!(!is_typesettable("Сергей Князев"));
        assert!(is_typesettable(""));
    }

    #[test]
    fn accents_become_macros() {
        assert_eq!(asciify("Schrödinger"), r#"Schr\"{o}dinger"#);
        assert_eq!(asciify("café naïve"), r#"caf\'{e} na\"{i}ve"#);
        assert_eq!(asciify("Ångström"), r#"\r{A}ngstr\"{o}m"#);
        assert_eq!(asciify("Łukasz Đorđe Weiß"), r"{\L}ukasz {\DJ}or{\dj}e Wei{\ss}");
    }

    #[test]
    fn stacked_and_decomposed_marks() {
        assert_eq!(asciify("e\u{301}"), r"\'{e}");
        assert_eq!(asciify("ế"), r"\'{\^{e}}");
    }

    #[test]
    fn punctuation_and_math() {
        assert_eq!(asciify("“a” – b — c…"), r"``a'' -- b --- c\ldots{}");
        assert_eq!(asciify("x ≤ y × β"), r"x \ensuremath{\leq} y \ensuremath{\times} \ensuremath{\beta}");
        assert_eq!(asciify("10\u{a0}km"), "10~km");
    }

    #[test]
    fn unmappable_characters_are_dropped() {
        assert_eq!(asciify("深度学习 Deep\u{200b}Net 🙂"), " DeepNet ");
    }

    #[test]
    fn ascii_source_is_untouched() {
        let src = r"\section{A & B} 50\% $x_1^2$ ~\cite{k} % note";
        assert_eq!(asciify(src), src);
    }

    #[test]
    fn plain_text_specials_are_escaped() {
        assert_eq!(
            escape_text(r"50% of R&D_budget #1 {a} ~ ^ \ $"),
            r"50\% of R\&D\_budget \#1 \{a\} \textasciitilde{} \textasciicircum{} \textbackslash{} \$"
        );
        assert_eq!(escape_text("Müller & Søn"), r#"M\"{u}ller \& S{\o}n"#);
    }

    #[test]
    fn output_is_always_ascii() {
        let sample: String = ('\u{80}'..'\u{3000}').collect();
        assert!(asciify(&sample).is_ascii());
        assert!(escape_text(&sample).is_ascii());
    }
}
