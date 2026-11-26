//! `JsRegex`: a JavaScript `RegExp` on top of the `regex` crate.
//!
//! No TypeScript file is ported here; this type replaces `new RegExp(pattern, flags)` and the
//! `RegExp.prototype` methods the ZCodium code calls (`test`, `exec`, `matchAll`, `source`,
//! `flags`, `split`). The dialect and its differences from JavaScript are documented in
//! [`crate::translate`]; replacement patterns are in [`crate::replace`].
//!
//! A `JsRegex` is immutable and has no `lastIndex`: every search that JavaScript continues from
//! `lastIndex` takes its start offset as an argument (`find_at`, `captures_at`), and the global
//! iteration (`matchAll`, the loop of `replace` with `g`) is [`JsRegex::find_iter`]. The `g`
//! flag only matters to [`JsRegex::replace`]; the `y` (sticky) flag is honoured by every search:
//! a match must start exactly at the start offset.
//!
//! Match positions are byte offsets into the searched `&str`. [`Match::utf16_start`] and
//! friends give the UTF-16 offsets JavaScript would report; [`utf16_to_byte`] converts a
//! JavaScript `lastIndex` into a start offset. (`zc_json::utf16` has the same conversions;
//! this crate depends on `regex` only, so it carries its own two small functions.)

use std::fmt;
use std::ops::Range;
use std::sync::Arc;

use crate::backtrack;
use crate::translate::{Flags, translate};

/// Why a pattern could not become a [`JsRegex`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RegexError {
    /// The pattern is not valid JavaScript regular expression syntax (a `SyntaxError`).
    Syntax {
        /// The pattern as given.
        pattern: String,
        /// The flags as canonicalised.
        flags: String,
        /// V8's message text, for example `Nothing to repeat`.
        message: String,
    },
    /// The flag string has a repeated or unknown letter.
    InvalidFlags {
        /// The flag string as given.
        flags: String,
    },
    /// Valid JavaScript that the `regex` crate cannot express: `lookahead`, `lookbehind`,
    /// `backreference` or the `v flag`.
    Unsupported {
        /// The name of the feature.
        feature: String,
    },
    /// The `regex` crate refused the translated pattern (for example it is too large).
    Engine {
        /// The `regex` crate's message.
        message: String,
    },
}

impl fmt::Display for RegexError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            RegexError::Syntax {
                pattern,
                flags,
                message,
            } => {
                write!(
                    f,
                    "Invalid regular expression: /{pattern}/{flags}: {message}"
                )
            }
            RegexError::InvalidFlags { flags } => {
                write!(f, "Invalid flags supplied to RegExp constructor '{flags}'")
            }
            RegexError::Unsupported { feature } => {
                write!(f, "Unsupported regular expression feature: {feature}")
            }
            RegexError::Engine { message } => {
                write!(f, "Regular expression could not be compiled: {message}")
            }
        }
    }
}

impl std::error::Error for RegexError {}

/// The UTF-16 offset of byte offset `byte_index` in `text` (an offset inside a character counts
/// that character as not yet started; an offset past the end is the length in code units).
pub fn byte_to_utf16(text: &str, byte_index: usize) -> usize {
    let mut units = 0usize;
    for (byte, c) in text.char_indices() {
        if byte + c.len_utf8() > byte_index {
            return units;
        }
        units += c.len_utf16();
    }
    units
}

/// The byte offset of the character that contains UTF-16 offset `unit_index` (an offset inside
/// a surrogate pair maps to the start of the character; one past the end is `text.len()`).
pub fn utf16_to_byte(text: &str, unit_index: usize) -> usize {
    let mut units = 0usize;
    for (byte, c) in text.char_indices() {
        if units + c.len_utf16() > unit_index {
            return byte;
        }
        units += c.len_utf16();
    }
    text.len()
}

/// One match: a byte range of the searched text.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Match<'t> {
    text: &'t str,
    start: usize,
    end: usize,
}

impl<'t> Match<'t> {
    pub(crate) fn new(text: &'t str, start: usize, end: usize) -> Self {
        Match { text, start, end }
    }

    /// Byte offset of the first matched byte.
    pub fn start(&self) -> usize {
        self.start
    }

    /// Byte offset one past the last matched byte.
    pub fn end(&self) -> usize {
        self.end
    }

    /// The byte range of the match.
    pub fn range(&self) -> Range<usize> {
        self.start..self.end
    }

    /// The matched text.
    pub fn as_str(&self) -> &'t str {
        &self.text[self.start..self.end]
    }

    /// True for an empty match.
    pub fn is_empty(&self) -> bool {
        self.start == self.end
    }

    /// Length of the match in bytes.
    pub fn len(&self) -> usize {
        self.end - self.start
    }

    /// The text that was searched.
    pub fn haystack(&self) -> &'t str {
        self.text
    }

    /// JavaScript's `match.index`: the start as a UTF-16 offset.
    pub fn utf16_start(&self) -> usize {
        byte_to_utf16(self.text, self.start)
    }

    /// The end as a UTF-16 offset.
    pub fn utf16_end(&self) -> usize {
        byte_to_utf16(self.text, self.end)
    }

    /// The match as a range of UTF-16 offsets.
    pub fn utf16_range(&self) -> Range<usize> {
        self.utf16_start()..self.utf16_end()
    }
}

/// The groups of one match, like the array and `groups` object that `RegExp.prototype.exec`
/// returns. Group 0 is the whole match; a group that did not take part is `None`.
#[derive(Debug)]
pub struct Captures<'t> {
    text: &'t str,
    inner: Groups<'t>,
    names: Arc<[Option<String>]>,
}

/// The group spans of a match, as the engine that found it reports them.
#[derive(Debug)]
enum Groups<'t> {
    Automaton(regex::Captures<'t>),
    Backtrack(backtrack::Spans),
}

impl<'t> Captures<'t> {
    /// Group `index` (0 is the whole match), or `None` when it did not participate or does not
    /// exist.
    pub fn get(&self, index: usize) -> Option<Match<'t>> {
        match &self.inner {
            Groups::Automaton(inner) => inner
                .get(index)
                .map(|m| Match::new(self.text, m.start(), m.end())),
            Groups::Backtrack(spans) => spans
                .get(index)
                .copied()
                .flatten()
                .map(|(start, end)| Match::new(self.text, start, end)),
        }
    }

    /// The named group, like `match.groups[name]`.
    pub fn name(&self, name: &str) -> Option<Match<'t>> {
        // A name may be reused in different alternatives; the one that took part wins.
        self.names
            .iter()
            .enumerate()
            .filter(|(_, candidate)| candidate.as_deref() == Some(name))
            .find_map(|(index, _)| self.get(index))
    }

    /// The whole match (group 0).
    pub fn whole(&self) -> Match<'t> {
        match self.get(0) {
            Some(found) => found,
            None => Match::new(self.text, 0, 0),
        }
    }

    /// Number of groups including group 0.
    pub fn len(&self) -> usize {
        match &self.inner {
            Groups::Automaton(inner) => inner.len(),
            Groups::Backtrack(spans) => spans.len(),
        }
    }

    /// Always false: group 0 exists in every match.
    pub fn is_empty(&self) -> bool {
        false
    }

    /// All groups in order, group 0 first.
    pub fn iter(&self) -> impl Iterator<Item = Option<Match<'t>>> + '_ {
        (0..self.len()).map(|index| self.get(index))
    }

    /// The named groups, in order of appearance, with what each matched (`groups` of `exec`).
    pub fn named(&self) -> Vec<(&str, Option<Match<'t>>)> {
        let mut out: Vec<(&str, Option<Match<'t>>)> = Vec::new();
        for (index, name) in self.names.iter().enumerate() {
            let Some(name) = name.as_deref() else {
                continue;
            };
            match out.iter_mut().find(|(known, _)| *known == name) {
                // A reused name reports the group that took part.
                Some(entry) => {
                    if entry.1.is_none() {
                        entry.1 = self.get(index);
                    }
                }
                None => out.push((name, self.get(index))),
            }
        }
        out
    }

    /// True when the pattern has at least one named group.
    pub fn has_named_groups(&self) -> bool {
        self.names.iter().any(Option::is_some)
    }

    /// The text that was searched.
    pub fn haystack(&self) -> &'t str {
        self.text
    }
}

/// A compiled JavaScript regular expression.
#[derive(Debug, Clone)]
pub struct JsRegex {
    pattern: String,
    source: String,
    flags: Flags,
    flags_text: String,
    engine: Engine,
    names: Arc<[Option<String>]>,
}

/// The engine behind a [`JsRegex`].
#[derive(Debug, Clone)]
enum Engine {
    /// The `regex` crate (every pattern it can express).
    Automaton(regex::Regex),
    /// [`crate::backtrack`] (lookahead, lookbehind, backreferences).
    Backtrack(Arc<backtrack::Program>),
}

impl PartialEq for JsRegex {
    /// Two regular expressions are equal when pattern text and flags are.
    fn eq(&self, other: &Self) -> bool {
        self.pattern == other.pattern && self.flags == other.flags
    }
}

impl Eq for JsRegex {}

impl fmt::Display for JsRegex {
    /// `/source/flags`, as `String(regex)` prints it.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "/{}/{}", self.source, self.flags_text)
    }
}

/// `RegExp.prototype.source`: the pattern with `/` and line terminators escaped so that it can
/// sit between slashes; an empty pattern is `(?:)`.
fn escape_source(pattern: &str) -> String {
    if pattern.is_empty() {
        return "(?:)".to_owned();
    }
    let mut out = String::with_capacity(pattern.len() + 2);
    let mut in_class = false;
    let mut chars = pattern.chars();
    while let Some(c) = chars.next() {
        match c {
            '\\' => {
                out.push('\\');
                match chars.next() {
                    Some('\n') => out.push('n'),
                    Some('\r') => out.push('r'),
                    Some('\u{2028}') => out.push_str("u2028"),
                    Some('\u{2029}') => out.push_str("u2029"),
                    Some(next) => out.push(next),
                    None => {}
                }
            }
            '/' if !in_class => out.push_str("\\/"),
            '[' => {
                in_class = true;
                out.push('[');
            }
            ']' => {
                in_class = false;
                out.push(']');
            }
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\u{2028}' => out.push_str("\\u2028"),
            '\u{2029}' => out.push_str("\\u2029"),
            other => out.push(other),
        }
    }
    out
}

/// The byte offset of the character boundary at or after `start`, if `start` is not past the
/// end of `text`.
fn boundary_from(text: &str, start: usize) -> Option<usize> {
    if start > text.len() {
        return None;
    }
    let mut at = start;
    while !text.is_char_boundary(at) {
        at += 1;
    }
    Some(at)
}

/// The offset after the character that starts at `at`, or `None` at the end of `text`.
pub(crate) fn advance_one(text: &str, at: usize) -> Option<usize> {
    text[at..].chars().next().map(|c| at + c.len_utf8())
}

impl JsRegex {
    /// Compiles `new RegExp(pattern, flags)`.
    ///
    /// Flags are `d g i m s u y` (`v` is `RegexError::Unsupported`). A pattern the `regex`
    /// crate can express runs on it; a pattern with lookahead, lookbehind or a backreference
    /// runs on the backtracking matcher of [`crate::backtrack`] ([`JsRegex::uses_backtracking`]).
    pub fn new(pattern: &str, flags: &str) -> Result<JsRegex, RegexError> {
        let parsed = Flags::parse(flags)?;
        let (engine, group_names) = match translate(pattern, &parsed) {
            Ok(translation) => {
                let regex = regex::Regex::new(&translation.pattern).map_err(|error| {
                    RegexError::Engine {
                        message: error.to_string(),
                    }
                })?;
                (Engine::Automaton(regex), translation.group_names)
            }
            Err(RegexError::Unsupported { feature })
                if matches!(
                    feature.as_str(),
                    "lookahead" | "lookbehind" | "backreference"
                ) =>
            {
                let (program, group_names) = backtrack::compile(pattern, &parsed)?;
                (Engine::Backtrack(Arc::new(program)), group_names)
            }
            Err(error) => return Err(error),
        };
        let mut names: Vec<Option<String>> = Vec::with_capacity(group_names.len() + 1);
        names.push(None);
        names.extend(group_names);
        Ok(JsRegex {
            pattern: pattern.to_owned(),
            source: escape_source(pattern),
            flags_text: parsed.canonical(),
            flags: parsed,
            engine,
            names: names.into(),
        })
    }

    /// True when the pattern runs on the backtracking matcher (it has lookahead, lookbehind or
    /// a backreference); false when it runs on the `regex` crate.
    pub fn uses_backtracking(&self) -> bool {
        matches!(self.engine, Engine::Backtrack(_))
    }

    /// `regex.source`: the pattern as it would sit between slashes.
    pub fn source(&self) -> &str {
        &self.source
    }

    /// The pattern text exactly as given to [`JsRegex::new`].
    pub fn pattern(&self) -> &str {
        &self.pattern
    }

    /// `regex.flags`: the flag letters in the canonical order `dgimsuy`.
    pub fn flags(&self) -> &str {
        &self.flags_text
    }

    /// The flags as a struct.
    pub fn flag_set(&self) -> Flags {
        self.flags
    }

    /// `regex.global`.
    pub fn global(&self) -> bool {
        self.flags.global
    }

    /// `regex.sticky`.
    pub fn sticky(&self) -> bool {
        self.flags.sticky
    }

    /// `regex.ignoreCase`.
    pub fn ignore_case(&self) -> bool {
        self.flags.ignore_case
    }

    /// `regex.multiline`.
    pub fn multiline(&self) -> bool {
        self.flags.multiline
    }

    /// `regex.unicode`.
    pub fn unicode(&self) -> bool {
        self.flags.unicode
    }

    /// `regex.dotAll`.
    pub fn dot_all(&self) -> bool {
        self.flags.dot_all
    }

    /// Number of capture groups, group 0 excluded.
    pub fn group_count(&self) -> usize {
        self.names.len() - 1
    }

    /// The named groups as `(name, group number)`, in order of appearance.
    pub fn group_names(&self) -> impl Iterator<Item = (&str, usize)> + '_ {
        self.names
            .iter()
            .enumerate()
            .filter_map(|(index, name)| name.as_deref().map(|name| (name, index)))
    }

    /// True when the pattern has at least one named group.
    pub fn has_named_groups(&self) -> bool {
        self.names.iter().any(Option::is_some)
    }

    pub(crate) fn names(&self) -> Arc<[Option<String>]> {
        Arc::clone(&self.names)
    }

    /// `regex.test(text)` from index 0: true when the expression matches somewhere in `text`
    /// (for a sticky expression, at the start).
    pub fn is_match(&self, text: &str) -> bool {
        match &self.engine {
            Engine::Automaton(regex) if !self.flags.sticky => regex.is_match(text),
            _ => self.find_at(text, 0).is_some(),
        }
    }

    /// [`JsRegex::is_match`], with the step budget of the backtracking matcher reported as
    /// `RegexError::Engine` instead of "no match".
    pub fn try_is_match(&self, text: &str) -> Result<bool, RegexError> {
        Ok(self.try_find_at(text, 0)?.is_some())
    }

    /// The backtracking search behind every search method: the spans of the first match at or
    /// after `start` (only at `start` when `sticky`).
    fn backtrack_at(
        program: &backtrack::Program,
        text: &str,
        start: usize,
        sticky: bool,
    ) -> Result<Option<backtrack::Spans>, RegexError> {
        match boundary_from(text, start) {
            Some(start) => program.exec(text, start, sticky),
            None => Ok(None),
        }
    }

    /// The first match, like `regex.exec(text)` with `lastIndex` 0.
    pub fn find<'t>(&self, text: &'t str) -> Option<Match<'t>> {
        self.find_at(text, 0)
    }

    /// The first match at or after byte offset `start`, like `exec` with `lastIndex` set to the
    /// UTF-16 offset of `start`. `^`, `\b` and the other context-sensitive assertions see the
    /// whole text. A sticky expression only matches at `start` itself. An offset inside a
    /// character is moved to the next character boundary; one past the end finds nothing.
    ///
    /// On the backtracking matcher a search that exhausts the step budget finds nothing; the
    /// `try_` methods report it as an error.
    pub fn find_at<'t>(&self, text: &'t str, start: usize) -> Option<Match<'t>> {
        self.try_find_at(text, start).ok().flatten()
    }

    /// [`JsRegex::find_at`], with an exhausted step budget as `RegexError::Engine`.
    pub fn try_find_at<'t>(
        &self,
        text: &'t str,
        start: usize,
    ) -> Result<Option<Match<'t>>, RegexError> {
        match &self.engine {
            Engine::Automaton(regex) => {
                let Some(start) = boundary_from(text, start) else {
                    return Ok(None);
                };
                Ok(regex
                    .find_at(text, start)
                    .filter(|found| !self.flags.sticky || found.start() == start)
                    .map(|found| Match::new(text, found.start(), found.end())))
            }
            Engine::Backtrack(program) => {
                let spans = Self::backtrack_at(program, text, start, self.flags.sticky)?;
                Ok(spans
                    .and_then(|spans| spans.first().copied().flatten())
                    .map(|(start, end)| Match::new(text, start, end)))
            }
        }
    }

    /// The first match with its groups.
    pub fn captures<'t>(&self, text: &'t str) -> Option<Captures<'t>> {
        self.captures_at(text, 0)
    }

    /// [`JsRegex::find_at`] with the groups.
    pub fn captures_at<'t>(&self, text: &'t str, start: usize) -> Option<Captures<'t>> {
        self.try_captures_at(text, start).ok().flatten()
    }

    /// [`JsRegex::captures_at`], with an exhausted step budget as `RegexError::Engine`.
    pub fn try_captures_at<'t>(
        &self,
        text: &'t str,
        start: usize,
    ) -> Result<Option<Captures<'t>>, RegexError> {
        self.captures_with(text, start, self.flags.sticky)
    }

    /// The same as [`JsRegex::captures_at`] but a sticky expression may match later than
    /// `start` (the search `String.prototype.split` runs).
    pub(crate) fn search_at<'t>(&self, text: &'t str, start: usize) -> Option<Captures<'t>> {
        self.captures_with(text, start, false).ok().flatten()
    }

    fn captures_with<'t>(
        &self,
        text: &'t str,
        start: usize,
        sticky: bool,
    ) -> Result<Option<Captures<'t>>, RegexError> {
        let inner = match &self.engine {
            Engine::Automaton(regex) => {
                let Some(start) = boundary_from(text, start) else {
                    return Ok(None);
                };
                let Some(inner) = regex.captures_at(text, start) else {
                    return Ok(None);
                };
                if sticky && inner.get(0).is_some_and(|whole| whole.start() != start) {
                    return Ok(None);
                }
                Groups::Automaton(inner)
            }
            Engine::Backtrack(program) => match Self::backtrack_at(program, text, start, sticky)? {
                Some(spans) => Groups::Backtrack(spans),
                None => return Ok(None),
            },
        };
        Ok(Some(Captures {
            text,
            inner,
            names: self.names(),
        }))
    }

    /// All matches in order with the semantics of `String.prototype.matchAll` (and of the loop
    /// behind `replace` with the `g` flag), whatever the `g` flag says: after an empty match the
    /// search resumes one character later, and a match that starts where the previous one ended
    /// is allowed (`/a*/g` on `"baaab"` finds `""`, `"aaa"`, `""`, `""`). A sticky expression
    /// stops at the first position where it does not match.
    pub fn find_iter<'r, 't>(&'r self, text: &'t str) -> FindIter<'r, 't> {
        FindIter {
            regex: self,
            text,
            next_start: 0,
            finished: false,
        }
    }

    /// [`JsRegex::find_iter`] with the groups of every match.
    pub fn captures_iter<'r, 't>(&'r self, text: &'t str) -> CapturesIter<'r, 't> {
        CapturesIter {
            regex: self,
            text,
            next_start: 0,
            finished: false,
        }
    }

    /// `text.split(regex)`: the pieces between matches, with the text of every capture group
    /// after each separator; a group that did not take part is left out. Use
    /// [`JsRegex::split_js`] to keep those positions and to pass a limit.
    pub fn split(&self, text: &str) -> Vec<String> {
        self.split_js(text, None).into_iter().flatten().collect()
    }

    /// `text.split(regex, limit)` exactly: `None` entries are the `undefined` of a group that did
    /// not take part. `limit` of `Some(0)` gives no pieces. The `g` and `y` flags do not matter,
    /// as in JavaScript.
    pub fn split_js(&self, text: &str, limit: Option<u32>) -> Vec<Option<String>> {
        let limit = limit.map_or(usize::MAX, |n| usize::try_from(n).unwrap_or(usize::MAX));
        let mut pieces: Vec<Option<String>> = Vec::new();
        if limit == 0 {
            return pieces;
        }
        if text.is_empty() {
            // The empty string splits into itself unless the expression matches it.
            if self.search_at(text, 0).is_none() {
                pieces.push(Some(String::new()));
            }
            return pieces;
        }
        let mut piece_start = 0usize;
        let mut search_from = 0usize;
        while search_from < text.len() {
            let Some(found) = self.search_at(text, search_from) else {
                break;
            };
            let whole = found.whole();
            if whole.start() >= text.len() {
                break;
            }
            if whole.end() == piece_start {
                // An empty match right after the previous separator does not split.
                match advance_one(text, whole.start()) {
                    Some(next) => search_from = next,
                    None => break,
                }
                continue;
            }
            pieces.push(Some(text[piece_start..whole.start()].to_owned()));
            if pieces.len() == limit {
                return pieces;
            }
            piece_start = whole.end();
            for index in 1..found.len() {
                pieces.push(found.get(index).map(|group| group.as_str().to_owned()));
                if pieces.len() == limit {
                    return pieces;
                }
            }
            search_from = piece_start;
        }
        pieces.push(Some(text[piece_start..].to_owned()));
        pieces
    }
}

/// The iterator of [`JsRegex::find_iter`].
#[derive(Debug, Clone)]
pub struct FindIter<'r, 't> {
    regex: &'r JsRegex,
    text: &'t str,
    next_start: usize,
    finished: bool,
}

impl<'t> Iterator for FindIter<'_, 't> {
    type Item = Match<'t>;

    fn next(&mut self) -> Option<Match<'t>> {
        if self.finished {
            return None;
        }
        let Some(found) = self.regex.find_at(self.text, self.next_start) else {
            self.finished = true;
            return None;
        };
        if found.is_empty() {
            match advance_one(self.text, found.end()) {
                Some(next) => self.next_start = next,
                None => self.finished = true,
            }
        } else {
            self.next_start = found.end();
        }
        Some(found)
    }
}

/// The iterator of [`JsRegex::captures_iter`].
#[derive(Debug, Clone)]
pub struct CapturesIter<'r, 't> {
    regex: &'r JsRegex,
    text: &'t str,
    next_start: usize,
    finished: bool,
}

impl<'t> Iterator for CapturesIter<'_, 't> {
    type Item = Captures<'t>;

    fn next(&mut self) -> Option<Captures<'t>> {
        if self.finished {
            return None;
        }
        let Some(found) = self.regex.captures_at(self.text, self.next_start) else {
            self.finished = true;
            return None;
        };
        let whole = found.whole();
        if whole.is_empty() {
            match advance_one(self.text, whole.end()) {
                Some(next) => self.next_start = next,
                None => self.finished = true,
            }
        } else {
            self.next_start = whole.end();
        }
        Some(found)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn compile(pattern: &str, flags: &str) -> JsRegex {
        match JsRegex::new(pattern, flags) {
            Ok(regex) => regex,
            Err(error) => panic!("/{pattern}/{flags} did not compile: {error}"),
        }
    }

    type Groups = &'static [Option<&'static str>];
    type Named = &'static [(&'static str, Option<&'static str>)];
    type Expected = Option<(usize, &'static str, Groups, Named)>;

    /// `exec` with `lastIndex` (in UTF-16 units) on one case.
    fn check(pattern: &str, flags: &str, text: &str, last_index: usize, expected: &Expected) {
        let regex = compile(pattern, flags);
        // A `lastIndex` past the end of the string finds nothing in JavaScript.
        let start = if last_index > text.encode_utf16().count() {
            text.len() + 1
        } else {
            utf16_to_byte(text, last_index)
        };
        let context = format!("/{pattern}/{flags}.exec({text:?}) at {last_index}");
        let found = regex.captures_at(text, start);
        match (found, expected) {
            (None, None) => {}
            (Some(found), Some((index, matched, groups, named))) => {
                assert_eq!(found.whole().utf16_start(), *index, "{context}: index");
                assert_eq!(found.whole().as_str(), *matched, "{context}: match");
                assert_eq!(found.len(), groups.len() + 1, "{context}: group count");
                for (position, expected_group) in groups.iter().enumerate() {
                    let actual = found.get(position + 1).map(|m| m.as_str());
                    assert_eq!(actual, *expected_group, "{context}: group {}", position + 1);
                }
                for (name, expected_group) in named.iter() {
                    let actual = found.name(name).map(|m| m.as_str());
                    assert_eq!(actual, *expected_group, "{context}: group {name}");
                }
                assert_eq!(
                    found.named().len(),
                    named.len(),
                    "{context}: named group count"
                );
            }
            (Some(found), None) => panic!(
                "{context}: expected no match, found {:?}",
                found.whole().as_str()
            ),
            (None, Some(_)) => panic!("{context}: expected a match, found none"),
        }
    }

    #[test]
    fn exec_matches_observed_javascript() {
        let cases: &[(&str, &str, &str, usize, Expected)] = &[
            ("abc", "", "xxabcxx", 0, Some((2, "abc", &[], &[]))),
            ("a|ab", "", "abc", 0, Some((0, "a", &[], &[]))),
            (
                "(a)|(b)",
                "",
                "b",
                0,
                Some((0, "b", &[None, Some("b")], &[])),
            ),
            ("(?:a|b)+", "", "abab", 0, Some((0, "abab", &[], &[]))),
            ("a*?", "", "aaa", 0, Some((0, "", &[], &[]))),
            ("a+?", "", "aaa", 0, Some((0, "a", &[], &[]))),
            (
                "(a+)(b+)?",
                "",
                "aac",
                0,
                Some((0, "aa", &[Some("aa"), None], &[])),
            ),
            ("a{2,3}", "", "aaaa", 0, Some((0, "aaa", &[], &[]))),
            ("a{,3}", "", "a{,3}", 0, Some((0, "a{,3}", &[], &[]))),
            ("a{", "", "a{", 0, Some((0, "a{", &[], &[]))),
            ("x{1", "", "x{1", 0, Some((0, "x{1", &[], &[]))),
            ("{", "", "{", 0, Some((0, "{", &[], &[]))),
            ("}", "", "}", 0, Some((0, "}", &[], &[]))),
            ("]", "", "]", 0, Some((0, "]", &[], &[]))),
            ("a{2}", "", "caab", 0, Some((1, "aa", &[], &[]))),
            ("a{2,}", "", "aaaa", 0, Some((0, "aaaa", &[], &[]))),
            ("a{0}", "", "a", 0, Some((0, "", &[], &[]))),
            ("a{1,2}?", "", "aa", 0, Some((0, "a", &[], &[]))),
            ("\\d+", "", "abc 123 def", 0, Some((4, "123", &[], &[]))),
            ("\\d+", "u", "\u{663}\u{664} 7", 0, Some((3, "7", &[], &[]))),
            ("\\w+", "", "h\u{e9}llo", 0, Some((0, "h", &[], &[]))),
            ("\\w+", "u", "h\u{e9}llo", 0, Some((0, "h", &[], &[]))),
            ("\\W", "", "\u{e9}", 0, Some((0, "\u{e9}", &[], &[]))),
            ("\\w", "iu", "\u{17f}", 0, Some((0, "\u{17f}", &[], &[]))),
            ("\\w", "iu", "\u{212a}", 0, Some((0, "\u{212a}", &[], &[]))),
            ("\\w", "u", "\u{17f}", 0, None),
            ("\\bfoo\\b", "", "a foo b", 0, Some((2, "foo", &[], &[]))),
            ("\\b\u{e9}", "", "\u{e9}", 0, None),
            ("\\B\u{e9}", "", "\u{e9}", 0, Some((0, "\u{e9}", &[], &[]))),
            ("\\bfoo", "u", "foo", 0, Some((0, "foo", &[], &[]))),
            ("\\b", "", "", 0, None),
            ("\\B", "", "", 0, Some((0, "", &[], &[]))),
            ("\\b", "", "!", 0, None),
            ("a\\b", "", "a\u{e9}", 0, Some((0, "a", &[], &[]))),
            (
                "\\s+",
                "",
                "a\u{a0}\u{feff}\u{2028}b",
                0,
                Some((1, "\u{a0}\u{feff}\u{2028}", &[], &[])),
            ),
            ("\\s", "", "\u{85}", 0, None),
            ("\\S", "", "\u{85}", 0, Some((0, "\u{85}", &[], &[]))),
            ("\\s", "", "\u{180e}", 0, None),
            ("\\s", "", "\u{200b}", 0, None),
            (
                "\\s+",
                "",
                " \t\n\u{b}\u{c}\r\u{1680}\u{2000}\u{200a}\u{202f}\u{205f}\u{3000}x",
                0,
                Some((
                    0,
                    " \t\n\u{b}\u{c}\r\u{1680}\u{2000}\u{200a}\u{202f}\u{205f}\u{3000}",
                    &[],
                    &[],
                )),
            ),
            ("\\S+", "", "  ab\u{a0}cd", 0, Some((2, "ab", &[], &[]))),
            (".", "", "\n", 0, None),
            (".", "", "\r", 0, None),
            (".", "", "\u{2028}", 0, None),
            (".", "", "\u{2029}", 0, None),
            (".", "", "\u{85}", 0, Some((0, "\u{85}", &[], &[]))),
            (".", "s", "\n", 0, Some((0, "\n", &[], &[]))),
            (".+", "", "ab\ncd", 0, Some((0, "ab", &[], &[]))),
            (".+", "s", "ab\ncd", 0, Some((0, "ab\ncd", &[], &[]))),
            (".+", "", "ab\rcd", 0, Some((0, "ab", &[], &[]))),
            ("^b", "", "a\nb", 0, None),
            ("^b", "m", "a\nb", 0, Some((2, "b", &[], &[]))),
            ("a$", "m", "a\nb", 0, Some((0, "a", &[], &[]))),
            ("a$", "", "a\nb", 0, None),
            ("a$", "", "a\n", 0, None),
            ("^b", "m", "a\rb", 0, Some((2, "b", &[], &[]))),
            ("a$", "m", "a\rb", 0, Some((0, "a", &[], &[]))),
            ("a$", "m", "a\r\nb", 0, Some((0, "a", &[], &[]))),
            ("^b", "m", "a\r\nb", 0, Some((3, "b", &[], &[]))),
            ("^", "", "", 0, Some((0, "", &[], &[]))),
            ("$", "", "", 0, Some((0, "", &[], &[]))),
            ("^$", "m", "\n", 0, Some((0, "", &[], &[]))),
            ("^\\s*$", "m", "a\n  \nb", 0, Some((2, "  ", &[], &[]))),
            ("\\u00e9", "", "\u{e9}", 0, Some((0, "\u{e9}", &[], &[]))),
            (
                "\\u{1F600}",
                "u",
                "\u{1f600}",
                0,
                Some((0, "\u{1f600}", &[], &[])),
            ),
            (
                "\\u{1F600}",
                "",
                "u{1F600}",
                0,
                Some((0, "u{1F600}", &[], &[])),
            ),
            (
                "\\ud83d\\ude00",
                "",
                "\u{1f600}",
                0,
                Some((0, "\u{1f600}", &[], &[])),
            ),
            (
                "\\ud83d\\ude00",
                "u",
                "\u{1f600}",
                0,
                Some((0, "\u{1f600}", &[], &[])),
            ),
            ("\\u{41}", "u", "A", 0, Some((0, "A", &[], &[]))),
            (
                "\\u{41}",
                "",
                "uuuuuuuuuuuuuuuuuuuuuuuuuuuuuuuuuuuuuuuuuuuuuuuuuuuuuuuuuuuuuuuuu",
                0,
                Some((0, "uuuuuuuuuuuuuuuuuuuuuuuuuuuuuuuuuuuuuuuuu", &[], &[])),
            ),
            ("\\x41", "", "A", 0, Some((0, "A", &[], &[]))),
            ("\\x4", "", "x4", 0, Some((0, "x4", &[], &[]))),
            ("\\xg1", "", "xg1", 0, Some((0, "xg1", &[], &[]))),
            ("\\u12", "", "u12", 0, Some((0, "u12", &[], &[]))),
            ("\\cJ", "", "\n", 0, Some((0, "\n", &[], &[]))),
            ("\\c", "", "\\c", 0, Some((0, "\\c", &[], &[]))),
            ("\\c1", "", "\\c1", 0, Some((0, "\\c1", &[], &[]))),
            ("[\\c1]", "", "\u{11}", 0, Some((0, "\u{11}", &[], &[]))),
            ("[\\c_]", "", "\u{1f}", 0, Some((0, "\u{1f}", &[], &[]))),
            ("\\0", "", "\u{0}", 0, Some((0, "\u{0}", &[], &[]))),
            ("\\012", "", "\n", 0, Some((0, "\n", &[], &[]))),
            ("[\\0]", "", "\u{0}", 0, Some((0, "\u{0}", &[], &[]))),
            ("[\\012]", "", "\n", 0, Some((0, "\n", &[], &[]))),
            ("\\1", "", "\u{1}", 0, Some((0, "\u{1}", &[], &[]))),
            ("\\08", "", "\u{0}8", 0, Some((0, "\u{0}8", &[], &[]))),
            ("\\8", "", "8", 0, Some((0, "8", &[], &[]))),
            ("\\9", "", "9", 0, Some((0, "9", &[], &[]))),
            ("\\400", "", " 0", 0, Some((0, " 0", &[], &[]))),
            ("\\377", "", "\u{ff}", 0, Some((0, "\u{ff}", &[], &[]))),
            ("\\-", "", "-", 0, Some((0, "-", &[], &[]))),
            ("\\a", "", "a", 0, Some((0, "a", &[], &[]))),
            ("\\_", "", "_", 0, Some((0, "_", &[], &[]))),
            ("\\/", "", "/", 0, Some((0, "/", &[], &[]))),
            ("a/b", "", "a/b", 0, Some((0, "a/b", &[], &[]))),
            ("\\k", "", "k", 0, Some((0, "k", &[], &[]))),
            ("\\p{L}", "", "p{L}", 0, Some((0, "p{L}", &[], &[]))),
            ("\\P", "", "P", 0, Some((0, "P", &[], &[]))),
            ("[\\b]", "", "\u{8}", 0, Some((0, "\u{8}", &[], &[]))),
            (
                "\\t\\n\\v\\f\\r",
                "",
                "\t\n\u{b}\u{c}\r",
                0,
                Some((0, "\t\n\u{b}\u{c}\r", &[], &[])),
            ),
            ("[a-z]+", "i", "ABC", 0, Some((0, "ABC", &[], &[]))),
            ("[^a-z]", "", "ab1", 0, Some((2, "1", &[], &[]))),
            ("[^]", "", "\n", 0, Some((0, "\n", &[], &[]))),
            ("[]", "", "a", 0, None),
            ("[^]+", "", "a\nb", 0, Some((0, "a\nb", &[], &[]))),
            ("[\\d-x]+", "", "1-x", 0, Some((0, "1-x", &[], &[]))),
            ("[a-\\d]+", "", "a-5", 0, Some((0, "a-5", &[], &[]))),
            ("[\\w-]+", "", "ab-c d", 0, Some((0, "ab-c", &[], &[]))),
            ("[a\\-z]+", "", "a-z", 0, Some((0, "a-z", &[], &[]))),
            ("[+--]+", "", ",+-", 0, Some((0, ",+-", &[], &[]))),
            ("[\\]]", "", "]", 0, Some((0, "]", &[], &[]))),
            ("[[]", "", "[", 0, Some((0, "[", &[], &[]))),
            ("[a-]+", "", "a-", 0, Some((0, "a-", &[], &[]))),
            ("[-a]+", "", "-a", 0, Some((0, "-a", &[], &[]))),
            ("[\\^a]+", "", "^a", 0, Some((0, "^a", &[], &[]))),
            ("[^\\]]+", "", "ab]", 0, Some((0, "ab", &[], &[]))),
            ("[a&&b]+", "", "a&b", 0, Some((0, "a&b", &[], &[]))),
            ("[a~~b]+", "", "a~b", 0, Some((0, "a~b", &[], &[]))),
            ("[a||b]+", "", "a|b", 0, Some((0, "a|b", &[], &[]))),
            ("[\\s\\S]+", "", "a\nb", 0, Some((0, "a\nb", &[], &[]))),
            ("[\\S\\s]", "", "\n", 0, Some((0, "\n", &[], &[]))),
            ("[^\\s\\d]+", "", "12ab34", 0, Some((2, "ab", &[], &[]))),
            ("[\\W]+", "", "ab!?cd", 0, Some((2, "!?", &[], &[]))),
            ("[^\\W]+", "", "!!ab", 0, Some((2, "ab", &[], &[]))),
            ("[\\D]+", "", "12ab34", 0, Some((2, "ab", &[], &[]))),
            (
                "[a-c\\u00e9]+",
                "",
                "\u{e9}ab",
                0,
                Some((0, "\u{e9}ab", &[], &[])),
            ),
            (
                "[\u{e9}-\u{ff}]+",
                "",
                "a\u{e9}\u{ff}b",
                0,
                Some((1, "\u{e9}\u{ff}", &[], &[])),
            ),
            (
                "[\\u{1F600}-\\u{1F64F}]",
                "u",
                "x\u{1f602}",
                0,
                Some((1, "\u{1f602}", &[], &[])),
            ),
            (
                "[\u{1f600}]",
                "u",
                "\u{1f600}",
                0,
                Some((0, "\u{1f600}", &[], &[])),
            ),
            (
                "\\p{L}+",
                "u",
                "h\u{e9}llo w\u{f6}rld",
                0,
                Some((0, "h\u{e9}llo", &[], &[])),
            ),
            ("\\p{Lu}", "u", "abC", 0, Some((2, "C", &[], &[]))),
            ("\\P{L}+", "u", "ab12cd", 0, Some((2, "12", &[], &[]))),
            (
                "\\p{Script=Greek}+",
                "u",
                "ab\u{3b1}\u{3b2}\u{3b3}c",
                0,
                Some((2, "\u{3b1}\u{3b2}\u{3b3}", &[], &[])),
            ),
            (
                "\\p{Emoji}",
                "u",
                "a\u{1f600}",
                0,
                Some((1, "\u{1f600}", &[], &[])),
            ),
            (
                "[\\p{L}\\d]+",
                "u",
                "!ab12!",
                0,
                Some((1, "ab12", &[], &[])),
            ),
            ("\\p{Letter}", "u", "1a", 0, Some((1, "a", &[], &[]))),
            (
                "\\p{sc=Latin}+",
                "u",
                "\u{3b1}ab",
                0,
                Some((1, "ab", &[], &[])),
            ),
            ("\\p{ASCII}+", "u", "\u{e9}ab", 0, Some((1, "ab", &[], &[]))),
            ("\\p{Any}", "u", "\n", 0, Some((0, "\n", &[], &[]))),
            (
                "\\p{Nd}+",
                "u",
                "ab\u{663}\u{664}",
                0,
                Some((2, "\u{663}\u{664}", &[], &[])),
            ),
            ("[^\\p{L}]", "u", "a1", 0, Some((1, "1", &[], &[]))),
            ("\\P{Lu}", "u", "Ab", 0, Some((1, "b", &[], &[]))),
            ("\\p{Lu}", "iu", "a", 0, Some((0, "a", &[], &[]))),
            ("\\p{Ll}", "iu", "A", 0, Some((0, "A", &[], &[]))),
            ("stra\u{df}e", "i", "STRASSE", 0, None),
            ("\u{e9}", "i", "\u{c9}", 0, Some((0, "\u{c9}", &[], &[]))),
            ("\u{3c3}", "i", "\u{3c2}", 0, Some((0, "\u{3c2}", &[], &[]))),
            ("i", "i", "\u{130}", 0, None),
            ("\u{131}", "i", "I", 0, None),
            ("k", "iu", "\u{212a}", 0, Some((0, "\u{212a}", &[], &[]))),
            ("\u{212a}", "iu", "k", 0, Some((0, "k", &[], &[]))),
            ("[a-z]", "iu", "\u{17f}", 0, Some((0, "\u{17f}", &[], &[]))),
            (
                "\u{df}",
                "iu",
                "\u{1e9e}",
                0,
                Some((0, "\u{1e9e}", &[], &[])),
            ),
            (
                "[\u{e0}-\u{ff}]+",
                "i",
                "\u{c0}\u{c9}",
                0,
                Some((0, "\u{c0}\u{c9}", &[], &[])),
            ),
            ("\\u00c9", "i", "\u{e9}", 0, Some((0, "\u{e9}", &[], &[]))),
            ("Z", "i", "z", 0, Some((0, "z", &[], &[]))),
            (
                "(?<year>\\d{4})-(?<m>\\d\\d)",
                "",
                "on 2024-05-06",
                0,
                Some((
                    3,
                    "2024-05",
                    &[Some("2024"), Some("05")],
                    &[("year", Some("2024")), ("m", Some("05"))],
                )),
            ),
            (
                "(?<a>x)|(?<b>y)",
                "",
                "y",
                0,
                Some((0, "y", &[None, Some("y")], &[("a", None), ("b", Some("y"))])),
            ),
            (
                "(?<$a_1>x)",
                "",
                "x",
                0,
                Some((0, "x", &[Some("x")], &[("$a_1", Some("x"))])),
            ),
            (
                "(?<\u{e9}t\u{e9}>x)",
                "",
                "x",
                0,
                Some((0, "x", &[Some("x")], &[("\u{e9}t\u{e9}", Some("x"))])),
            ),
            ("(?:)", "", "abc", 0, Some((0, "", &[], &[]))),
            ("a|", "", "b", 0, Some((0, "", &[], &[]))),
            ("|a", "", "a", 0, Some((0, "", &[], &[]))),
            ("()", "", "x", 0, Some((0, "", &[Some("")], &[]))),
            ("(a)|b", "", "b", 0, Some((0, "b", &[None], &[]))),
            ("(a*)+", "", "b", 0, Some((0, "", &[Some("")], &[]))),
            (
                "(a|ab)(c|bcd)(d*)",
                "",
                "abcd",
                0,
                Some((0, "abcd", &[Some("a"), Some("bcd"), Some("")], &[])),
            ),
            (
                "(.*)(\\d+)",
                "",
                "abc123",
                0,
                Some((0, "abc123", &[Some("abc12"), Some("3")], &[])),
            ),
            (
                "(.*?)(\\d+)",
                "",
                "abc123",
                0,
                Some((0, "abc123", &[Some("abc"), Some("123")], &[])),
            ),
            ("(?:a+)+b", "", "aaab", 0, Some((0, "aaab", &[], &[]))),
            ("^(?:a|ab)+$", "", "aab", 0, Some((0, "aab", &[], &[]))),
            ("x*", "", "abc", 0, Some((0, "", &[], &[]))),
            ("a{2,3}?", "", "aaaa", 0, Some((0, "aa", &[], &[]))),
            (
                "(a)(b)(c)(d)(e)(f)(g)(h)(i)(j)(k)",
                "",
                "abcdefghijk",
                0,
                Some((
                    0,
                    "abcdefghijk",
                    &[
                        Some("a"),
                        Some("b"),
                        Some("c"),
                        Some("d"),
                        Some("e"),
                        Some("f"),
                        Some("g"),
                        Some("h"),
                        Some("i"),
                        Some("j"),
                        Some("k"),
                    ],
                    &[],
                )),
            ),
            (
                "((((((((((a))))))))))",
                "",
                "a",
                0,
                Some((
                    0,
                    "a",
                    &[
                        Some("a"),
                        Some("a"),
                        Some("a"),
                        Some("a"),
                        Some("a"),
                        Some("a"),
                        Some("a"),
                        Some("a"),
                        Some("a"),
                        Some("a"),
                    ],
                    &[],
                )),
            ),
            (
                "\\d{3}-\\d{4}",
                "",
                "call 555-1234 now",
                0,
                Some((5, "555-1234", &[], &[])),
            ),
            (
                "[\\u4e00-\\u9fa5]+",
                "",
                "ab\u{4e2d}\u{6587}cd",
                0,
                Some((2, "\u{4e2d}\u{6587}", &[], &[])),
            ),
            ("\\.", "", "a.b", 0, Some((1, ".", &[], &[]))),
            (
                "\\$\\{(\\w+)\\}",
                "",
                "x ${name} y",
                0,
                Some((2, "${name}", &[Some("name")], &[])),
            ),
            (
                "[.*+?^${}()|[\\]\\\\]",
                "",
                "a.b",
                0,
                Some((1, ".", &[], &[])),
            ),
            (
                "\\bcat\\b",
                "i",
                "The CAT sat",
                0,
                Some((4, "CAT", &[], &[])),
            ),
            ("^\\s+|\\s+$", "g", "  hi  ", 0, Some((0, "  ", &[], &[]))),
            ("\\r?\\n", "", "a\r\nb", 0, Some((1, "\r\n", &[], &[]))),
            (
                "(\\d+)\\.(\\d+)",
                "",
                "v1.22",
                0,
                Some((1, "1.22", &[Some("1"), Some("22")], &[])),
            ),
            (
                "\\/\\*[\\s\\S]*?\\*\\/",
                "",
                "a /* c */ b",
                0,
                Some((2, "/* c */", &[], &[])),
            ),
            ("^#{1,6}\\s", "", "## title", 0, Some((0, "## ", &[], &[]))),
        ];
        for (pattern, flags, text, last_index, expected) in cases {
            check(pattern, flags, text, *last_index, expected);
        }
    }

    #[test]
    fn sticky_and_last_index_match_observed_javascript() {
        let cases: &[(&str, &str, &str, usize, Expected)] = &[
            ("a", "y", "ba", 0, None),
            ("a", "y", "ba", 1, Some((1, "a", &[], &[]))),
            ("a", "gy", "aab", 1, Some((1, "a", &[], &[]))),
            ("a", "gy", "aab", 2, None),
            ("a", "g", "aab", 2, None),
            ("\\bb", "y", "ab", 1, None),
            ("^b", "y", "ab", 1, None),
            ("^b", "my", "a\nb", 2, Some((2, "b", &[], &[]))),
            ("b", "y", "ab", 5, None),
            ("a*", "y", "baa", 0, Some((0, "", &[], &[]))),
            ("a*", "y", "baa", 1, Some((1, "aa", &[], &[]))),
            ("a*", "g", "baa", 3, Some((3, "", &[], &[]))),
            ("a*", "g", "baa", 4, None),
            ("\\b", "g", "ab cd", 1, Some((2, "", &[], &[]))),
            ("\\b", "g", "ab cd", 2, Some((2, "", &[], &[]))),
            ("\\w+", "gy", "ab cd", 2, None),
            ("\\w+", "gy", "ab cd", 3, Some((3, "cd", &[], &[]))),
            ("x", "g", "\u{1f600}x", 1, Some((2, "x", &[], &[]))),
            ("x", "gu", "\u{1f600}x", 2, Some((2, "x", &[], &[]))),
        ];
        for (pattern, flags, text, last_index, expected) in cases {
            check(pattern, flags, text, *last_index, expected);
        }
    }

    #[test]
    fn find_iter_matches_observed_match_all() {
        type Found = &'static [(usize, &'static str)];
        let cases: &[(&str, &str, &str, Found)] = &[
            ("a*", "", "baaab", &[(0, ""), (1, "aaa"), (4, ""), (5, "")]),
            ("a*", "", "", &[(0, "")]),
            ("\\b", "", "ab cd", &[(0, ""), (2, ""), (3, ""), (5, "")]),
            ("(?:)", "u", "\u{1f600}", &[(0, ""), (2, "")]),
            (
                "(?:)",
                "u",
                "a\u{1f600}b",
                &[(0, ""), (1, ""), (3, ""), (4, "")],
            ),
            ("^", "m", "a\nb\n", &[(0, ""), (2, ""), (4, "")]),
            ("$", "m", "a\nb", &[(1, ""), (3, "")]),
            ("", "", "ab", &[(0, ""), (1, ""), (2, "")]),
            ("\\d+", "", "1 22 333", &[(0, "1"), (2, "22"), (5, "333")]),
            (
                "(a)|b",
                "",
                "abab",
                &[(0, "a"), (1, "b"), (2, "a"), (3, "b")],
            ),
            ("a|ab", "", "abab", &[(0, "a"), (2, "a")]),
            ("[a-c]", "i", "AbCd", &[(0, "A"), (1, "b"), (2, "C")]),
            ("\\s*", "", "a b", &[(0, ""), (1, " "), (2, ""), (3, "")]),
            (
                "x*",
                "u",
                "\u{1f600}x\u{1f600}",
                &[(0, ""), (2, "x"), (3, ""), (5, "")],
            ),
            ("\\B", "", "abc", &[(1, ""), (2, "")]),
            ("a??", "", "aa", &[(0, ""), (1, ""), (2, "")]),
            (
                ".",
                "u",
                "a\u{1f600}b",
                &[(0, "a"), (1, "\u{1f600}"), (3, "b")],
            ),
            (
                "\\w+|\\W+",
                "",
                "ab, cd",
                &[(0, "ab"), (2, ", "), (4, "cd")],
            ),
            ("a*?", "", "aa", &[(0, ""), (1, ""), (2, "")]),
            ("(?:a|)", "", "ba", &[(0, ""), (1, "a"), (2, "")]),
        ];
        for (pattern, flags, text, expected) in cases {
            let regex = compile(pattern, flags);
            let actual: Vec<(usize, String)> = regex
                .find_iter(text)
                .map(|m| (m.utf16_start(), m.as_str().to_owned()))
                .collect();
            let wanted: Vec<(usize, String)> = expected
                .iter()
                .map(|(i, s)| (*i, (*s).to_owned()))
                .collect();
            assert_eq!(actual, wanted, "/{pattern}/{flags} over {text:?}");
            let from_captures: Vec<(usize, String)> = regex
                .captures_iter(text)
                .map(|c| (c.whole().utf16_start(), c.whole().as_str().to_owned()))
                .collect();
            assert_eq!(
                from_captures, wanted,
                "captures_iter of /{pattern}/{flags} over {text:?}"
            );
        }
    }

    #[test]
    fn split_matches_observed_javascript() {
        type SplitCase = (
            &'static str,
            &'static str,
            &'static str,
            Option<u32>,
            &'static [Option<&'static str>],
        );
        let cases: &[SplitCase] = &[
            (",", "", "a,b,c", None, &[Some("a"), Some("b"), Some("c")]),
            (",", "", "", None, &[Some("")]),
            (",", "", ",", None, &[Some(""), Some("")]),
            (",", "", "a,", None, &[Some("a"), Some("")]),
            (",", "", ",a", None, &[Some(""), Some("a")]),
            ("x*", "", "", None, &[]),
            ("x*", "", "abc", None, &[Some("a"), Some("b"), Some("c")]),
            ("", "", "abc", None, &[Some("a"), Some("b"), Some("c")]),
            ("", "", "", None, &[]),
            (
                "(?:)",
                "u",
                "a\u{1f600}b",
                None,
                &[Some("a"), Some("\u{1f600}"), Some("b")],
            ),
            (
                "\\s*,\\s*",
                "",
                "a , b,c ,d",
                None,
                &[Some("a"), Some("b"), Some("c"), Some("d")],
            ),
            ("(,)", "", "a,b", None, &[Some("a"), Some(","), Some("b")]),
            (
                "(-)|(\\+)",
                "",
                "1-2+3",
                None,
                &[
                    Some("1"),
                    Some("-"),
                    None,
                    Some("2"),
                    None,
                    Some("+"),
                    Some("3"),
                ],
            ),
            (
                "(a)|b",
                "",
                "xaybz",
                None,
                &[Some("x"), Some("a"), Some("y"), None, Some("z")],
            ),
            ("\\d", "", "a1b2c", None, &[Some("a"), Some("b"), Some("c")]),
            (",", "", "a,b,c", Some(2), &[Some("a"), Some("b")]),
            (",", "", "a,b,c", Some(0), &[]),
            (
                ",",
                "",
                "a,b,c",
                Some(10),
                &[Some("a"), Some("b"), Some("c")],
            ),
            (
                "(,)",
                "",
                "a,b,c",
                Some(3),
                &[Some("a"), Some(","), Some("b")],
            ),
            (
                "\\s+",
                "",
                "  a  b  ",
                None,
                &[Some(""), Some("a"), Some("b"), Some("")],
            ),
            ("a*", "", "baab", None, &[Some("b"), Some("b")]),
            ("a*?", "", "ab", None, &[Some("a"), Some("b")]),
            ("b", "i", "aBc", None, &[Some("a"), Some("c")]),
            (
                "\\r?\\n",
                "",
                "a\r\nb\nc",
                None,
                &[Some("a"), Some("b"), Some("c")],
            ),
            ("$", "", "ab", None, &[Some("ab")]),
            ("^", "m", "a\nb", None, &[Some("a\n"), Some("b")]),
            (
                "\\b",
                "",
                "ab cd",
                None,
                &[Some("ab"), Some(" "), Some("cd")],
            ),
            ("z", "", "abc", None, &[Some("abc")]),
            (
                "[,;]",
                "",
                "a,b;c",
                None,
                &[Some("a"), Some("b"), Some("c")],
            ),
            (",", "y", "a,b", None, &[Some("a"), Some("b")]),
            ("a|b", "", "xaybz", None, &[Some("x"), Some("y"), Some("z")]),
            (
                "(a)?b",
                "",
                "xbyabz",
                None,
                &[Some("x"), None, Some("y"), Some("a"), Some("z")],
            ),
        ];
        for (pattern, flags, text, limit, expected) in cases {
            let regex = compile(pattern, flags);
            let actual = regex.split_js(text, *limit);
            let wanted: Vec<Option<String>> = expected
                .iter()
                .map(|piece| piece.map(str::to_owned))
                .collect();
            assert_eq!(
                actual, wanted,
                "{text:?}.split(/{pattern}/{flags}, {limit:?})"
            );
        }
    }

    #[test]
    fn split_without_a_limit_drops_missing_groups() {
        let regex = compile("(-)|(\\+)", "");
        assert_eq!(regex.split("1-2+3"), ["1", "-", "2", "+", "3"]);
        assert_eq!(compile(",", "").split("a,b"), ["a", "b"]);
    }

    #[test]
    fn source_and_flags_match_observed_javascript() {
        let cases: &[(&str, &str, &str, &str)] = &[
            ("", "", "(?:)", ""),
            ("a/b", "", "a\\/b", ""),
            ("a\\/b", "", "a\\/b", ""),
            ("[/]", "", "[/]", ""),
            ("\n", "", "\\n", ""),
            ("\\n", "", "\\n", ""),
            ("a\rb", "", "a\\rb", ""),
            ("\u{2028}", "", "\\u2028", ""),
            ("abc", "yg", "abc", "gy"),
            ("abc", "mi", "abc", "im"),
            ("abc", "suimgy", "abc", "gimsuy"),
            ("abc", "dgimsuy", "abc", "dgimsuy"),
            ("[\\/]", "", "[\\/]", ""),
            ("\\\\/", "", "\\\\\\/", ""),
            ("/", "g", "\\/", "g"),
            ("[/\\]/]", "", "[/\\]/]", ""),
        ];
        for (pattern, flags, source, canonical) in cases {
            let regex = compile(pattern, flags);
            assert_eq!(regex.source(), *source, "source of /{pattern}/{flags}");
            assert_eq!(regex.flags(), *canonical, "flags of /{pattern}/{flags}");
            assert_eq!(regex.pattern(), *pattern);
            assert_eq!(regex.to_string(), format!("/{source}/{canonical}"));
        }
    }

    #[test]
    fn flag_accessors_and_equality() {
        let regex = compile("a", "gimsuy");
        assert!(regex.global() && regex.ignore_case() && regex.multiline());
        assert!(regex.dot_all() && regex.unicode() && regex.sticky());
        assert_eq!(compile("a", "gi"), compile("a", "ig"));
        assert_ne!(compile("a", "g"), compile("a", ""));
        assert_ne!(compile("a", ""), compile("b", ""));
    }

    #[test]
    fn errors_and_unsupported_features() {
        assert!(matches!(
            JsRegex::new("(", ""),
            Err(RegexError::Syntax { .. })
        ));
        assert!(matches!(
            JsRegex::new("a", "gg"),
            Err(RegexError::InvalidFlags { .. })
        ));
        // The features the automaton cannot express run on the backtracking matcher.
        for pattern in [
            "(?=a)",
            "(?!a)",
            "(?<=a)",
            "(?<!a)",
            "(a)\\1",
            "(?<n>a)\\k<n>",
        ] {
            let regex = JsRegex::new(pattern, "").expect("compiles on the backtracking matcher");
            assert!(regex.uses_backtracking(), "/{pattern}/");
        }
        assert!(!compile("a(b)c", "").uses_backtracking());
        let message = JsRegex::new("a**", "g").err().map(|e| e.to_string());
        assert_eq!(
            message.as_deref(),
            Some("Invalid regular expression: /a**/g: Nothing to repeat")
        );
        let message = JsRegex::new("a", "v").err().map(|e| e.to_string());
        assert_eq!(
            message.as_deref(),
            Some("Unsupported regular expression feature: v flag (unicode sets)")
        );
        let message = JsRegex::new("a", "q").err().map(|e| e.to_string());
        assert_eq!(
            message.as_deref(),
            Some("Invalid flags supplied to RegExp constructor 'q'")
        );
    }

    #[test]
    fn engine_limits_become_errors() {
        let huge = JsRegex::new("(?:a{1000}){1000}{1000}", "");
        assert!(matches!(
            huge,
            Err(RegexError::Syntax { .. }) | Err(RegexError::Engine { .. })
        ));
        let huge = JsRegex::new("((a{1000}){1000}){1000}", "");
        assert!(matches!(huge, Err(RegexError::Engine { .. })), "{huge:?}");
    }

    #[test]
    fn utf16_offsets_of_matches() {
        let regex = compile("b+", "");
        let text = "\u{1f600}a\u{e9}bb";
        let found = regex.find(text);
        assert_eq!(found.map(|m| (m.start(), m.end())), Some((7, 9)));
        assert_eq!(found.map(|m| m.utf16_range()), Some(4..6));
        assert_eq!(found.map(|m| m.as_str()), Some("bb"));
        assert_eq!(utf16_to_byte(text, 4), 7);
        assert_eq!(utf16_to_byte(text, 1), 0);
        assert_eq!(utf16_to_byte(text, 99), text.len());
        assert_eq!(byte_to_utf16(text, 7), 4);
        assert_eq!(byte_to_utf16(text, 2), 0);
        assert_eq!(byte_to_utf16(text, 99), 6);
    }

    #[test]
    fn find_at_handles_odd_offsets() {
        let regex = compile(".", "");
        let text = "a\u{e9}b";
        // Offset 2 is inside the two-byte e-acute: the search starts at the next character.
        assert_eq!(regex.find_at(text, 2).map(|m| m.as_str()), Some("b"));
        assert_eq!(regex.find_at(text, text.len()).map(|m| m.as_str()), None);
        assert_eq!(
            regex.find_at(text, text.len() + 1).map(|m| m.as_str()),
            None
        );
        assert!(compile("^", "").find_at(text, text.len()).is_none());
    }

    #[test]
    fn is_match_is_stateless_for_global_and_sticky() {
        let global = compile("a", "g");
        assert!(global.is_match("a"));
        assert!(global.is_match("a"));
        let sticky = compile("a", "y");
        assert!(sticky.is_match("ab"));
        assert!(!sticky.is_match("ba"));
    }

    #[test]
    fn regex_types_cross_threads() {
        fn assert_send_sync<T: Send + Sync>() {}
        assert_send_sync::<JsRegex>();
        assert_send_sync::<RegexError>();
        assert_send_sync::<Flags>();
        let regex = std::sync::Arc::new(compile("(\\d+)", "g"));
        let handles: Vec<_> = (0..4)
            .map(|n| {
                let regex = std::sync::Arc::clone(&regex);
                std::thread::spawn(move || regex.replace(&format!("a{n}b"), "<$1>"))
            })
            .collect();
        let results: Vec<String> = handles
            .into_iter()
            .map(|h| h.join().unwrap_or_default())
            .collect();
        assert_eq!(results, ["a<0>b", "a<1>b", "a<2>b", "a<3>b"]);
    }

    /// The pseudo-random generator of `lanes/f03/obs_regex_fuzz.mjs` (mulberry32).
    struct Prng(u32);

    impl Prng {
        fn next(&mut self) -> f64 {
            self.0 = self.0.wrapping_add(0x6d2b_79f5);
            let seed = self.0;
            let mut t = (seed ^ (seed >> 15)).wrapping_mul(1 | seed);
            t = t.wrapping_add((t ^ (t >> 7)).wrapping_mul(61 | t)) ^ t;
            f64::from(t ^ (t >> 14)) / 4_294_967_296.0
        }

        /// `Math.floor(rnd() * len)`.
        fn index(&mut self, len: usize) -> usize {
            (self.next() * len as f64) as usize
        }

        fn pick<'a>(&mut self, items: &[&'a str]) -> &'a str {
            items[self.index(items.len())]
        }
    }

    const FUZZ_ATOMS: [&str; 43] = [
        "a",
        "b",
        "c",
        "1",
        "_",
        " ",
        "-",
        "\\.",
        ".",
        "\\d",
        "\\w",
        "\\s",
        "\\D",
        "\\W",
        "\\S",
        "[ab]",
        "[^a]",
        "[a-c]",
        "[\\d_]",
        "[^\\s]",
        "[b-]",
        "\u{e9}",
        "\\u00e9",
        "\\x61",
        "[^\\d\\s]",
        "[\\w-]",
        "[a\\-c]",
        "[\\]x]",
        "\\/",
        "\\-",
        "\\u{61}",
        "\\x4",
        "\\cJ",
        "\\0",
        "\\p{L}",
        "\\P{L}",
        "[\\p{Ll}\\d]",
        "\\u00C9",
        "[\\u00e0-\\u00ff]",
        "\u{c9}",
        "\u{3c3}",
        "\\k",
        "\\8",
    ];
    const FUZZ_QUANTS: [&str; 12] = [
        "", "", "", "*", "+", "?", "*?", "+?", "{2}", "{1,2}", "{0,}", "??",
    ];
    const FUZZ_TEXTS: [&str; 21] = [
        "",
        "a",
        "ab",
        "abc",
        "aab b",
        "a1_b-c",
        "AB c",
        "ab\nab",
        "a.b",
        "\u{e9}a\u{c9}",
        "a\u{1f600}b",
        "  a  ",
        "b1",
        "abcabc",
        "a\r\nb",
        "_ a_1 ",
        "\u{c9}\u{e9}",
        "\u{3c3}\u{3c2}",
        "p{L}Lu",
        "/-",
        "\u{1}J\n0",
    ];
    const FUZZ_FLAGS: [&str; 8] = ["", "", "i", "s", "m", "u", "iu", "im"];

    fn fuzz_quant_is_nullable(quant: &str) -> bool {
        matches!(quant, "*" | "?" | "*?" | "??" | "{0,}")
    }

    /// One term of a fuzz pattern and whether it can match the empty string. Capture groups
    /// never sit under a quantifier, and a quantifier is dropped from a group whose body can
    /// match the empty string (JavaScript rejects an empty iteration and backtracks into the
    /// body, the regex crate accepts it: a documented difference this test must avoid).
    fn fuzz_term(rng: &mut Prng, depth: u32, captures: bool) -> (String, bool) {
        let r = rng.next();
        if r < 0.62 {
            let atom = rng.pick(&FUZZ_ATOMS);
            let quant = rng.pick(&FUZZ_QUANTS);
            return (format!("{atom}{quant}"), fuzz_quant_is_nullable(quant));
        }
        if r < 0.70 {
            return (rng.pick(&["^", "$", "\\b", "\\B"]).to_owned(), true);
        }
        if depth > 1 {
            return (rng.pick(&FUZZ_ATOMS).to_owned(), false);
        }
        if r < 0.82 || !captures {
            let (body, body_empty) = fuzz_seq(rng, depth + 1, false);
            let (second, second_empty) = fuzz_seq(rng, depth + 1, false);
            let use_second = rng.index(2) == 1;
            let quant = rng.pick(&FUZZ_QUANTS);
            let empty = body_empty || (use_second && second_empty);
            let applied = if empty { "" } else { quant };
            let tail = if use_second {
                format!("|{second}")
            } else {
                String::new()
            };
            return (
                format!("(?:{body}{tail}){applied}"),
                empty || fuzz_quant_is_nullable(applied),
            );
        }
        if r < 0.92 {
            let (body, body_empty) = fuzz_seq(rng, depth + 1, true);
            let (second, second_empty) = fuzz_seq(rng, depth + 1, true);
            let use_second = rng.index(2) == 1;
            let tail = if use_second {
                format!("|{second}")
            } else {
                String::new()
            };
            return (
                format!("({body}{tail})"),
                body_empty || (use_second && second_empty),
            );
        }
        let number = rng.index(90);
        let (body, body_empty) = fuzz_seq(rng, depth + 1, true);
        (format!("(?<n{number}>{body})"), body_empty)
    }

    fn fuzz_seq(rng: &mut Prng, depth: u32, captures: bool) -> (String, bool) {
        let count = 1 + rng.index(3);
        let mut text = String::new();
        let mut empty = true;
        for _ in 0..count {
            let (term, nullable) = fuzz_term(rng, depth, captures);
            text.push_str(&term);
            empty = empty && nullable;
        }
        (text, empty)
    }

    /// The result lines of the fuzz cases, in the format of `obs_regex_fuzz.mjs`.
    fn fuzz_lines(cases: usize) -> Vec<String> {
        let mut rng = Prng(20_261_124);
        let mut seen = std::collections::HashSet::new();
        let mut lines = Vec::with_capacity(cases);
        while lines.len() < cases {
            let (first, _) = fuzz_seq(&mut rng, 0, true);
            let (second, _) = fuzz_seq(&mut rng, 0, true);
            let pattern = match rng.index(3) {
                2 => format!("{first}|{second}"),
                _ => first,
            };
            let flags = rng.pick(&FUZZ_FLAGS);
            let text = rng.pick(&FUZZ_TEXTS);
            if !seen.insert(format!("{pattern}/{flags}/{text}")) {
                continue;
            }
            let astral = text.chars().any(|c| u32::from(c) > 0xFFFF);
            if !flags.contains('u') && astral && pattern.contains(['.', '[', '\\']) {
                continue;
            }
            if flags.contains('m') && text.contains('\r') && pattern.contains(['^', '$']) {
                continue;
            }
            let line = match JsRegex::new(&pattern, flags) {
                Err(_) => "ERR".to_owned(),
                Ok(regex) if regex.uses_backtracking() => {
                    // The generator writes no lookaround and no backreference: every case must
                    // stay on the automaton engine it was observed with.
                    format!("BACKTRACKING {pattern}")
                }
                Ok(regex) => match regex.captures(text) {
                    None => "NONE".to_owned(),
                    Some(found) => {
                        let mut parts = vec![
                            found.whole().utf16_start().to_string(),
                            found.whole().as_str().to_owned(),
                        ];
                        for index in 1..found.len() {
                            parts.push(
                                found
                                    .get(index)
                                    .map_or("\u{2}".to_owned(), |m| m.as_str().to_owned()),
                            );
                        }
                        parts.join("\u{1}")
                    }
                },
            };
            lines.push(line);
        }
        lines
    }

    fn fnv1a(bytes: &[u8], start: u64) -> u64 {
        bytes.iter().fold(start, |hash, byte| {
            (hash ^ u64::from(*byte)).wrapping_mul(0x100_0000_01b3)
        })
    }

    const FNV_OFFSET: u64 = 0xcbf2_9ce4_8422_2325;

    #[test]
    fn fuzz_digest_matches_javascript() {
        // 3000 random patterns, flags and texts; the digest was computed by running the same
        // generator and `new RegExp(...).exec(...)` in bun (`./x js lanes/f03/obs_regex_fuzz.mjs`).
        let lines = fuzz_lines(3000);
        let digest = lines.iter().fold(FNV_OFFSET, |hash, line| {
            fnv1a(format!("{line}\n").as_bytes(), hash)
        });
        let none = lines.iter().filter(|line| *line == "NONE").count();
        let errors = lines.iter().filter(|line| *line == "ERR").count();
        assert_eq!(
            (lines.len(), none, errors),
            (3000, 1378, 468),
            "case counts"
        );
        assert_eq!(
            format!("{digest:#018x}"),
            "0xc7d381cf5d8739b0",
            "digest of the result lines"
        );
    }

    /// Prints one hash per fuzz case so that a digest mismatch can be bisected with `diff`
    /// against `./x js lanes/f03/obs_regex_fuzz.mjs lines`:
    /// `./x test -p zc-regex dump_fuzz_lines -- --ignored --nocapture`.
    #[test]
    #[ignore = "diagnostic: prints per-case hashes for diffing against bun"]
    fn dump_fuzz_lines() {
        for (index, line) in fuzz_lines(3000).iter().enumerate() {
            println!(
                "{index} {:08x}",
                fnv1a(line.as_bytes(), FNV_OFFSET) & 0xffff_ffff
            );
        }
    }

    #[test]
    fn duplicate_named_groups_match_observed_javascript() {
        // ES2025: a name may repeat when the groups sit in different alternatives.
        let cases: &[(&str, &str, usize, Expected)] = &[
            (
                "(?<a>x)|(?<a>y)",
                "y",
                0,
                Some((0, "y", &[None, Some("y")], &[("a", Some("y"))])),
            ),
            (
                "(?<a>x)|(?<a>y)",
                "x",
                0,
                Some((0, "x", &[Some("x"), None], &[("a", Some("x"))])),
            ),
            (
                "(?<a>x)|(?<b>y)|(?<a>z)",
                "z",
                0,
                Some((
                    0,
                    "z",
                    &[None, None, Some("z")],
                    &[("a", Some("z")), ("b", None)],
                )),
            ),
            (
                "(?:(?<a>x)|(?<a>y))(?<b>z)",
                "yz",
                0,
                Some((
                    0,
                    "yz",
                    &[None, Some("y"), Some("z")],
                    &[("a", Some("y")), ("b", Some("z"))],
                )),
            ),
            (
                "(?<a>x(?<b>1))|(?<a>y(?<b>2))",
                "y2",
                0,
                Some((
                    0,
                    "y2",
                    &[None, None, Some("y2"), Some("2")],
                    &[("a", Some("y2")), ("b", Some("2"))],
                )),
            ),
            (
                "(?<a>x)|(?:(?<a>y)|(?<a>z))",
                "z",
                0,
                Some((0, "z", &[None, None, Some("z")], &[("a", Some("z"))])),
            ),
            (
                "(?:(?<a>x)|(?<b>y))|(?<a>z)",
                "z",
                0,
                Some((
                    0,
                    "z",
                    &[None, None, Some("z")],
                    &[("a", Some("z")), ("b", None)],
                )),
            ),
        ];
        for (pattern, text, last_index, expected) in cases {
            check(pattern, "", text, *last_index, expected);
        }
        for pattern in [
            "(?<a>x)(?<a>y)",
            "(?:(?<a>x)|y)(?<a>z)",
            "(?:(?<a>x)|(?<a>y))(?<a>z)",
            "((?<a>x)|(?<a>y))((?<a>z)|(?<a>w))",
        ] {
            assert!(
                matches!(JsRegex::new(pattern, ""), Err(RegexError::Syntax { .. })),
                "/{pattern}/ must be a duplicate name error"
            );
        }
        let regex = compile("(?<a>x)|(?<a>y)", "");
        let names: Vec<(&str, usize)> = regex.group_names().collect();
        assert_eq!(names, [("a", 1), ("a", 2)]);
        assert_eq!(regex.replace("y", "[$<a>]"), "[y]");
    }

    #[test]
    fn named_group_access() {
        let regex = compile("(?<key>\\w+)=(?<value>\\w*)", "");
        let names: Vec<(&str, usize)> = regex.group_names().collect();
        assert_eq!(names, [("key", 1), ("value", 2)]);
        assert_eq!(regex.group_count(), 2);
        assert!(regex.has_named_groups());
        let captures = regex.captures("a=").unwrap_or_else(|| panic!("no match"));
        assert_eq!(captures.name("key").map(|m| m.as_str()), Some("a"));
        assert_eq!(captures.name("value").map(|m| m.as_str()), Some(""));
        assert_eq!(captures.name("missing").map(|m| m.as_str()), None);
        let named: Vec<(&str, Option<&str>)> = captures
            .named()
            .into_iter()
            .map(|(n, m)| (n, m.map(|m| m.as_str())))
            .collect();
        assert_eq!(named, [("key", Some("a")), ("value", Some(""))]);
        assert_eq!(captures.iter().count(), 3);
        assert!(!compile("(a)", "").has_named_groups());
    }

    #[test]
    fn documented_deviations_from_javascript() {
        // The engine works on code points: `.` takes a whole astral character without `u`
        // (JavaScript: false), and a lone surrogate escape can never match.
        assert!(compile("^.$", "").is_match("\u{1f600}"));
        assert!(!compile("\\ud83d", "").is_match("\u{1f600}"));
        // Not a difference any more: `i` without `u` follows the uppercase Canonicalize of
        // JavaScript (U+212A and U+017F keep themselves); with `iu`, simple case folding.
        assert!(!compile("k", "i").is_match("\u{212a}"));
        assert!(!compile("\\w", "i").is_match("\u{17f}"));
        assert!(compile("k", "iu").is_match("\u{212a}"));
        // `\b` sees the ASCII word set even with `iu` (JavaScript adds U+017F and U+212A).
        assert_eq!(
            compile("\\bS", "iu").find("\u{17f}S").map(|m| m.start()),
            Some(2)
        );
        // `m` treats a CRLF as one line break, so there is no line start between CR and LF
        // (JavaScript: `^` also matches there), and U+2028 is not a line break.
        assert_eq!(
            compile("^$", "m")
                .find_iter("a\r\n\r\nb")
                .map(|m| m.start())
                .collect::<Vec<_>>(),
            [3]
        );
        assert!(!compile("^b", "m").is_match("a\u{2028}b"));
        // Captures of an earlier loop iteration are kept (JavaScript resets them).
        let kept = compile("(?:(a)|b)*", "")
            .captures("ab")
            .and_then(|c| c.get(1).map(|m| m.as_str()));
        assert_eq!(kept, Some("a"));
        // A group that only matched the empty string in a `*` loop is reported as empty
        // (JavaScript: undefined, because it rejects empty iterations).
        let looped = compile("(a*)*", "")
            .captures("b")
            .and_then(|c| c.get(1).map(|m| m.as_str()));
        assert_eq!(looped, Some(""));
        // `\P{X}` under `iu` folds then negates here, negates then folds in JavaScript (true).
        assert!(!compile("\\P{Lu}", "iu").is_match("A"));
        assert!(compile("\\P{L}", "iu").is_match("1"));
        // A repeated group that can match empty leaves the loop at the empty iteration here;
        // JavaScript rejects the empty iteration and backtracks into the body (match "b1").
        let empty_body = compile("(?:(?: c\\W|a??){1,2}\\w*?)+", "u").find("b1");
        assert_eq!(empty_body.map(|m| m.as_str()), Some(""));
    }
}
