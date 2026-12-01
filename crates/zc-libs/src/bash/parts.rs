//! Port of `unbash` 4.0.1 `dist/parts.js`: the structure of a word, computed by scanning its
//! span of the source again with a lexer that builds parts.
//!
//! `resolveCollected` (parsing each substitution's script, in place over the original source, or
//! over the rebuilt text of a backtick substitution with escapes) happens inside the lexer as
//! each substitution part is built (see `lexer.rs`); the result is the same tree.
//!
//! The original computes parts when a word's `parts` or `value` is first read; here they are
//! computed when the word is built, under a child `ParseCtx`. When that computation cannot finish
//! (nesting limit, or the endless loop of `readAnsiCQuoted`), the word is built `unresolved`: the
//! original throws or never returns at the moment it reads such a word, which it may never do
//! (a word the parser drops).

use super::lexer::Lexer;
use super::parser::ParseCtx;
use super::types::{Word, WordPart};

/// The parts could not be computed (see the module text).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Unresolved;

/// `computeWordParts`: the parts of the word at `[pos, end)` of `source` (`None` for a plain
/// literal word). The scan is bounded by the word's span.
pub(crate) fn compute_word_parts(
    source: &[u16],
    pos: usize,
    end: usize,
    ctx: &ParseCtx,
) -> Result<Option<Vec<WordPart>>, Unresolved> {
    let child = ctx.child();
    let parts = Lexer::new(source, pos, end, &child).build_word_parts(pos);
    finish(ctx, &child, parts)
}

/// `computeHereDocBodyParts`: the parts of an unquoted here-document body at `[pos, end)`
/// (new lines are literal; quotes have no meaning).
pub(crate) fn compute_here_doc_body_parts(
    source: &[u16],
    pos: usize,
    end: usize,
    ctx: &ParseCtx,
) -> Result<Option<Vec<WordPart>>, Unresolved> {
    let child = ctx.child();
    let parts = Lexer::new(source, pos, end, &child).build_here_doc_parts(pos, end);
    finish(ctx, &child, parts)
}

fn finish(
    ctx: &ParseCtx,
    child: &ParseCtx,
    parts: Option<Vec<WordPart>>,
) -> Result<Option<Vec<WordPart>>, Unresolved> {
    #[cfg(test)]
    ctx.note_stack(child);
    #[cfg(not(test))]
    let _ = ctx;
    if child.failed() {
        Err(Unresolved)
    } else {
        Ok(parts)
    }
}

/// A word whose parts were computed by `compute_word_parts` (or the here-document variant).
pub(crate) fn resolved_word(
    text: String,
    pos: usize,
    end: usize,
    parts: Result<Option<Vec<WordPart>>, Unresolved>,
) -> Word {
    match parts {
        Ok(parts) => Word::new(text, pos, end, parts),
        Err(Unresolved) => Word {
            value: text.clone(),
            text,
            pos,
            end,
            parts: None,
            unresolved: true,
        },
    }
}
