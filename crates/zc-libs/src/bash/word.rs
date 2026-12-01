//! Port of `unbash` 4.0.1 `dist/word.js`: `WordImpl`, the word with its value.
//!
//! The original computes `parts` and `value` on first access (re-lexing the source through a
//! resolver set by the parser). Here they are computed when the word is built: the parser calls
//! the resolver right away (`parts::compute_word_parts`, `parts::compute_here_doc_body_parts`),
//! which gives the same tree because resolving reads only the immutable source.

use super::types::{Word, WordPart};

/// `dequoteValue`: the value of the children of a double-quoted part.
fn dequote_value(parts: &[WordPart]) -> String {
    let mut value = String::new();
    for part in parts {
        match part {
            WordPart::Literal { value: literal, .. } => value.push_str(literal),
            other => value.push_str(other.text()),
        }
    }
    value
}

/// The `value` getter: quotes removed, every expansion kept as written.
fn word_value(text: &str, parts: Option<&[WordPart]>) -> String {
    let Some(parts) = parts else {
        return text.to_string();
    };
    let mut value = String::new();
    for part in parts {
        match part {
            WordPart::Literal { value: v, .. }
            | WordPart::SingleQuoted { value: v, .. }
            | WordPart::AnsiCQuoted { value: v, .. } => value.push_str(v),
            WordPart::DoubleQuoted { parts, .. } | WordPart::LocaleString { parts, .. } => {
                value.push_str(&dequote_value(parts));
            }
            other => value.push_str(other.text()),
        }
    }
    value
}

impl Word {
    /// A word with the given structure (`None`: a plain word whose value is its text).
    pub fn new(text: String, pos: usize, end: usize, parts: Option<Vec<WordPart>>) -> Word {
        let value = word_value(&text, parts.as_deref());
        Word {
            text,
            pos,
            end,
            parts,
            value,
            unresolved: false,
        }
    }

    /// A word without source to resolve against (`new WordImpl(text, pos, end)`).
    pub fn plain(text: String, pos: usize, end: usize) -> Word {
        Word::new(text, pos, end, None)
    }
}
