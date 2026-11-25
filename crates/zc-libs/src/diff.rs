//! Text diffing and unified patches: the port's replacement for the npm package `diff` (jsdiff
//! 9.0.0), as ZCodium uses it (`structuredPatch` and `applyPatch`), plus the rest of the
//! line, word and character diffs and the patch parser and formatter.
//!
//! Differences from jsdiff:
//! - Text is `&str` (UTF-8). Where jsdiff counts UTF-16 units the results are the same, because
//!   every comparison jsdiff makes is on whole characters or on ASCII/BMP whitespace.
//! - jsdiff's `timeout` option is a [`CancelToken`] (give it a deadline with
//!   `CancelToken::with_deadline`); an aborted diff returns `None`, like jsdiff's `undefined`.
//! - Not ported: `diffSentences`, `diffCss`, `diffJson`, `diffArrays`, the `convert` helpers,
//!   `reversePatch`, `applyPatches`, the callback forms, `intlSegmenter` and the `compareLine` and
//!   `comparator` hooks (no ZCodium caller uses them).
//! - `parse_patch` reports a hunk header that does not parse as an error; jsdiff would build a
//!   hunk with `NaN` positions.

use std::collections::HashMap;
use std::fmt;
use std::rc::Rc;

use zc_rt::CancelToken;

/// The context size jsdiff uses when none is given.
pub const DEFAULT_CONTEXT: usize = 4;

/// The marker line jsdiff emits after a line that has no trailing newline.
pub const NO_NEWLINE_MARKER: &str = "\\ No newline at end of file";

// ---------------------------------------------------------------------------------------------
// JavaScript string helpers
// ---------------------------------------------------------------------------------------------

/// True for the characters of the JavaScript regular expression class `\s` (and of `trim`).
fn is_js_space(c: char) -> bool {
    matches!(
        c,
        '\t' | '\n' | '\u{0B}' | '\u{0C}' | '\r' | ' ' | '\u{A0}' | '\u{1680}' | '\u{2000}'
            ..='\u{200A}'
                | '\u{2028}'
                | '\u{2029}'
                | '\u{202F}'
                | '\u{205F}'
                | '\u{3000}'
                | '\u{FEFF}'
    )
}

fn has_js_space(s: &str) -> bool {
    s.chars().any(is_js_space)
}

fn js_trim(s: &str) -> &str {
    s.trim_matches(is_js_space)
}

// ---------------------------------------------------------------------------------------------
// The Myers engine
// ---------------------------------------------------------------------------------------------

/// One run of the diff result: `count` tokens that were added, removed or kept (jsdiff's
/// `ChangeObject`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Change {
    /// The text of the run (taken from the new text for kept runs).
    pub value: String,
    /// The number of tokens in the run.
    pub count: usize,
    /// True for a run that exists only in the new text.
    pub added: bool,
    /// True for a run that exists only in the old text.
    pub removed: bool,
}

/// Options of the diff functions (the subset of jsdiff's options that has a meaning without
/// callbacks and comparator hooks).
#[derive(Clone, Default)]
pub struct DiffOptions {
    /// Compare tokens ignoring letter case.
    pub ignore_case: bool,
    /// Line diffs: compare lines with surrounding whitespace removed.
    pub ignore_whitespace: bool,
    /// Line diffs: a missing final newline does not make the last line differ.
    pub ignore_newline_at_eof: bool,
    /// Line diffs: treat `\r\n` as `\n`.
    pub strip_trailing_cr: bool,
    /// Line diffs: newlines are tokens of their own.
    pub newline_is_token: bool,
    /// One change object per token instead of one per run.
    pub one_change_per_token: bool,
    /// Give up (return `None`) when the edit distance exceeds this.
    pub max_edit_length: Option<usize>,
    /// Give up (return `None`) once this token is cancelled (jsdiff's `timeout`).
    pub cancel: Option<CancelToken>,
}

struct Comp {
    count: usize,
    added: bool,
    removed: bool,
    prev: Option<Rc<Comp>>,
}

impl Drop for Comp {
    fn drop(&mut self) {
        // Iterative drop: a chain of one component per edit can be far deeper than the stack.
        let mut next = self.prev.take();
        while let Some(rc) = next {
            match Rc::try_unwrap(rc) {
                Ok(mut comp) => next = comp.prev.take(),
                Err(_) => break,
            }
        }
    }
}

#[derive(Clone)]
struct Path {
    old_pos: isize,
    last: Option<Rc<Comp>>,
}

/// jsdiff's `bestPath` array, indexed by diagonal (negative diagonals included).
#[derive(Default)]
struct Diagonals {
    nonneg: Vec<Option<Path>>,
    neg: Vec<Option<Path>>,
}

impl Diagonals {
    fn get(&self, diagonal: isize) -> Option<&Path> {
        if diagonal >= 0 {
            self.nonneg.get(diagonal as usize).and_then(Option::as_ref)
        } else {
            self.neg
                .get((-diagonal - 1) as usize)
                .and_then(Option::as_ref)
        }
    }

    fn slot(&mut self, diagonal: isize) -> &mut Option<Path> {
        let (vec, index) = if diagonal >= 0 {
            (&mut self.nonneg, diagonal as usize)
        } else {
            (&mut self.neg, (-diagonal - 1) as usize)
        };
        if vec.len() <= index {
            vec.resize(index + 1, None);
        }
        &mut vec[index]
    }

    fn take(&mut self, diagonal: isize) -> Option<Path> {
        self.slot(diagonal).take()
    }

    fn set(&mut self, diagonal: isize, path: Option<Path>) {
        *self.slot(diagonal) = path;
    }
}

fn add_to_path(
    path: &Path,
    added: bool,
    removed: bool,
    old_pos_inc: isize,
    per_token: bool,
) -> Path {
    if let Some(last) = &path.last
        && !per_token
        && last.added == added
        && last.removed == removed
    {
        return Path {
            old_pos: path.old_pos + old_pos_inc,
            last: Some(Rc::new(Comp {
                count: last.count + 1,
                added,
                removed,
                prev: last.prev.clone(),
            })),
        };
    }
    Path {
        old_pos: path.old_pos + old_pos_inc,
        last: Some(Rc::new(Comp {
            count: 1,
            added,
            removed,
            prev: path.last.clone(),
        })),
    }
}

/// Follows the diagonal while the tokens are equal; returns the new position.
fn extract_common(
    base: &mut Path,
    new: &[u32],
    old: &[u32],
    diagonal: isize,
    per_token: bool,
) -> isize {
    let new_len = new.len() as isize;
    let old_len = old.len() as isize;
    let mut old_pos = base.old_pos;
    let mut new_pos = old_pos - diagonal;
    let mut common = 0usize;
    while new_pos + 1 < new_len
        && old_pos + 1 < old_len
        && old[(old_pos + 1) as usize] == new[(new_pos + 1) as usize]
    {
        new_pos += 1;
        old_pos += 1;
        common += 1;
        if per_token {
            base.last = Some(Rc::new(Comp {
                count: 1,
                added: false,
                removed: false,
                prev: base.last.take(),
            }));
        }
    }
    if common > 0 && !per_token {
        base.last = Some(Rc::new(Comp {
            count: common,
            added: false,
            removed: false,
            prev: base.last.take(),
        }));
    }
    base.old_pos = old_pos;
    new_pos
}

/// A component of the edit script before its text is attached.
struct Run {
    count: usize,
    added: bool,
    removed: bool,
}

fn runs_from(last: Option<&Rc<Comp>>) -> Vec<Run> {
    let mut runs = Vec::new();
    let mut cursor = last;
    while let Some(comp) = cursor {
        runs.push(Run {
            count: comp.count,
            added: comp.added,
            removed: comp.removed,
        });
        cursor = comp.prev.as_ref();
    }
    runs.reverse();
    runs
}

/// The Myers O(ND) search over interned token ids; `None` when it was aborted.
fn myers(old: &[u32], new: &[u32], opts: &DiffOptions) -> Option<Vec<Run>> {
    let new_len = new.len() as isize;
    let old_len = old.len() as isize;
    let per_token = opts.one_change_per_token;
    let mut edit_length: isize = 1;
    let mut max_edit_length = new_len + old_len;
    if let Some(limit) = opts.max_edit_length {
        max_edit_length = max_edit_length.min(limit as isize);
    }
    let mut best = Diagonals::default();
    let mut first = Path {
        old_pos: -1,
        last: None,
    };
    let new_pos = extract_common(&mut first, new, old, 0, per_token);
    if first.old_pos + 1 >= old_len && new_pos + 1 >= new_len {
        return Some(runs_from(first.last.as_ref()));
    }
    best.set(0, Some(first));
    let mut min_diagonal = isize::MIN;
    let mut max_diagonal = isize::MAX;
    while edit_length <= max_edit_length {
        if opts.cancel.as_ref().is_some_and(CancelToken::is_cancelled) {
            return None;
        }
        let mut diagonal = min_diagonal.max(-edit_length);
        // The upper bound is re-read on every step: reaching the old text's end lowers it.
        while diagonal <= max_diagonal.min(edit_length) {
            let remove_path = best.take(diagonal - 1);
            let add_path = best.get(diagonal + 1).cloned();
            let can_add = add_path.as_ref().is_some_and(|p| {
                let add_new_pos = p.old_pos - diagonal;
                0 <= add_new_pos && add_new_pos < new_len
            });
            let can_remove = remove_path
                .as_ref()
                .is_some_and(|p| p.old_pos + 1 < old_len);
            let remove_is_behind = match (&remove_path, &add_path) {
                (Some(remove), Some(add)) => remove.old_pos < add.old_pos,
                _ => false,
            };
            let use_add = !can_remove || (can_add && remove_is_behind);
            let base = if use_add {
                add_path
                    .as_ref()
                    .filter(|_| can_add)
                    .map(|p| add_to_path(p, true, false, 0, per_token))
            } else {
                remove_path
                    .as_ref()
                    .map(|p| add_to_path(p, false, true, 1, per_token))
            };
            let Some(mut base) = base else {
                // Neither move is possible: this diagonal is a dead end.
                best.set(diagonal, None);
                diagonal += 2;
                continue;
            };
            let new_pos = extract_common(&mut base, new, old, diagonal, per_token);
            if base.old_pos + 1 >= old_len && new_pos + 1 >= new_len {
                return Some(runs_from(base.last.as_ref()));
            }
            if base.old_pos + 1 >= old_len {
                max_diagonal = max_diagonal.min(diagonal - 1);
            }
            if new_pos + 1 >= new_len {
                min_diagonal = min_diagonal.max(diagonal + 1);
            }
            best.set(diagonal, Some(base));
            diagonal += 2;
        }
        edit_length += 1;
    }
    None
}

/// What a diff flavour decides: how text becomes tokens, when tokens are equal and how tokens
/// are joined back into text.
struct Flavour {
    tokenize: fn(&str, &DiffOptions) -> Vec<String>,
    key: fn(&str, &DiffOptions) -> String,
    join: fn(&[String]) -> String,
    post_process: fn(&mut [Change], &DiffOptions),
}

fn run_diff(old: &str, new: &str, flavour: &Flavour, opts: &DiffOptions) -> Option<Vec<Change>> {
    let old_tokens: Vec<String> = (flavour.tokenize)(old, opts)
        .into_iter()
        .filter(|t| !t.is_empty())
        .collect();
    let new_tokens: Vec<String> = (flavour.tokenize)(new, opts)
        .into_iter()
        .filter(|t| !t.is_empty())
        .collect();
    let mut ids: HashMap<String, u32> = HashMap::new();
    let mut intern = |token: &str| -> u32 {
        let key = (flavour.key)(token, opts);
        let next = ids.len() as u32;
        *ids.entry(key).or_insert(next)
    };
    let old_ids: Vec<u32> = old_tokens.iter().map(|t| intern(t)).collect();
    let new_ids: Vec<u32> = new_tokens.iter().map(|t| intern(t)).collect();
    let runs = myers(&old_ids, &new_ids, opts)?;
    let mut changes = Vec::with_capacity(runs.len());
    let (mut new_pos, mut old_pos) = (0usize, 0usize);
    for run in runs {
        let value = if run.removed {
            let value = (flavour.join)(&old_tokens[old_pos..old_pos + run.count]);
            old_pos += run.count;
            value
        } else {
            let value = (flavour.join)(&new_tokens[new_pos..new_pos + run.count]);
            new_pos += run.count;
            if !run.added {
                old_pos += run.count;
            }
            value
        };
        changes.push(Change {
            value,
            count: run.count,
            added: run.added,
            removed: run.removed,
        });
    }
    (flavour.post_process)(&mut changes, opts);
    Some(changes)
}

fn lower_if(text: &str, ignore_case: bool) -> String {
    if ignore_case {
        text.to_lowercase()
    } else {
        text.to_string()
    }
}

fn join_plain(tokens: &[String]) -> String {
    tokens.concat()
}

fn no_post_process(_changes: &mut [Change], _opts: &DiffOptions) {}

// ---------------------------------------------------------------------------------------------
// Character diff
// ---------------------------------------------------------------------------------------------

fn tokenize_chars(value: &str, _opts: &DiffOptions) -> Vec<String> {
    value.chars().map(String::from).collect()
}

fn key_plain(token: &str, opts: &DiffOptions) -> String {
    lower_if(token, opts.ignore_case)
}

const CHARS: Flavour = Flavour {
    tokenize: tokenize_chars,
    key: key_plain,
    join: join_plain,
    post_process: no_post_process,
};

/// Diff by characters (`diffChars`).
pub fn diff_chars(old: &str, new: &str) -> Vec<Change> {
    diff_chars_with(old, new, &DiffOptions::default()).unwrap_or_default()
}

/// [`diff_chars`] with options; `None` when aborted.
pub fn diff_chars_with(old: &str, new: &str, opts: &DiffOptions) -> Option<Vec<Change>> {
    run_diff(old, new, &CHARS, opts)
}

// ---------------------------------------------------------------------------------------------
// Line diff
// ---------------------------------------------------------------------------------------------

fn tokenize_lines(value: &str, opts: &DiffOptions) -> Vec<String> {
    let stripped;
    let value = if opts.strip_trailing_cr {
        stripped = value.replace("\r\n", "\n");
        stripped.as_str()
    } else {
        value
    };
    // `value.split(/(\n|\r\n)/)`: contents and separators alternate.
    let mut parts: Vec<&str> = Vec::new();
    let mut start = 0usize;
    let bytes = value.as_bytes();
    for (i, &b) in bytes.iter().enumerate() {
        if b == b'\n' {
            let content_end = if i > start && bytes[i - 1] == b'\r' {
                i - 1
            } else {
                i
            };
            parts.push(&value[start..content_end]);
            parts.push(&value[content_end..=i]);
            start = i + 1;
        }
    }
    parts.push(&value[start..]);
    if parts.last().is_some_and(|last| last.is_empty()) {
        parts.pop();
    }
    let mut lines: Vec<String> = Vec::new();
    for (i, part) in parts.iter().enumerate() {
        if i % 2 == 1 && !opts.newline_is_token {
            if let Some(last) = lines.last_mut() {
                last.push_str(part);
            }
        } else {
            lines.push((*part).to_string());
        }
    }
    lines
}

fn key_line(token: &str, opts: &DiffOptions) -> String {
    let mut text = token;
    if opts.ignore_whitespace {
        if !opts.newline_is_token || !text.contains('\n') {
            text = js_trim(text);
        }
    } else if opts.ignore_newline_at_eof && !opts.newline_is_token {
        text = text.strip_suffix('\n').unwrap_or(text);
    }
    lower_if(text, opts.ignore_case)
}

const LINES: Flavour = Flavour {
    tokenize: tokenize_lines,
    key: key_line,
    join: join_plain,
    post_process: no_post_process,
};

/// Diff by lines (`diffLines`). Each token is a line including its line terminator.
pub fn diff_lines(old: &str, new: &str) -> Vec<Change> {
    diff_lines_with(old, new, &DiffOptions::default()).unwrap_or_default()
}

/// [`diff_lines`] with options; `None` when aborted.
pub fn diff_lines_with(old: &str, new: &str, opts: &DiffOptions) -> Option<Vec<Change>> {
    run_diff(old, new, &LINES, opts)
}

/// Diff by lines ignoring surrounding whitespace (`diffTrimmedLines`).
pub fn diff_trimmed_lines(old: &str, new: &str) -> Vec<Change> {
    let opts = DiffOptions {
        ignore_whitespace: true,
        ..DiffOptions::default()
    };
    diff_lines_with(old, new, &opts).unwrap_or_default()
}

// ---------------------------------------------------------------------------------------------
// Word diff
// ---------------------------------------------------------------------------------------------

/// The characters jsdiff counts as part of a word.
fn is_word_char(c: char) -> bool {
    matches!(
        c,
        'a'..='z'
            | 'A'..='Z'
            | '0'..='9'
            | '_'
            | '\u{AD}'
            | '\u{C0}'..='\u{D6}'
            | '\u{D8}'..='\u{F6}'
            | '\u{F8}'..='\u{2C6}'
            | '\u{2C8}'..='\u{2D7}'
            | '\u{2DE}'..='\u{2FF}'
            | '\u{1E00}'..='\u{1EFF}'
    )
}

/// The matches of ``[W]+|\s+|[^W]``.
fn word_parts(value: &str) -> Vec<&str> {
    let mut parts = Vec::new();
    let mut rest = value;
    while let Some(first) = rest.chars().next() {
        let len = if is_word_char(first) {
            run_length(rest, is_word_char)
        } else if is_js_space(first) {
            run_length(rest, is_js_space)
        } else {
            first.len_utf8()
        };
        parts.push(&rest[..len]);
        rest = &rest[len..];
    }
    parts
}

fn run_length(text: &str, class: fn(char) -> bool) -> usize {
    text.char_indices()
        .find(|&(_, c)| !class(c))
        .map_or(text.len(), |(i, _)| i)
}

fn tokenize_words(value: &str, _opts: &DiffOptions) -> Vec<String> {
    let mut tokens: Vec<String> = Vec::new();
    let mut prev: Option<&str> = None;
    for part in word_parts(value) {
        if has_js_space(part) {
            match (prev, tokens.last_mut()) {
                (Some(_), Some(last)) => last.push_str(part),
                _ => tokens.push(part.to_string()),
            }
        } else if let Some(prev_part) = prev.filter(|p| has_js_space(p)) {
            match tokens.last_mut() {
                Some(last) if last == prev_part => last.push_str(part),
                _ => tokens.push(format!("{prev_part}{part}")),
            }
        } else {
            tokens.push(part.to_string());
        }
        prev = Some(part);
    }
    tokens
}

fn key_word(token: &str, opts: &DiffOptions) -> String {
    let text = lower_if(token, opts.ignore_case);
    js_trim(&text).to_string()
}

fn join_words(tokens: &[String]) -> String {
    let mut out = String::new();
    for (i, token) in tokens.iter().enumerate() {
        if i == 0 {
            out.push_str(token);
        } else {
            out.push_str(token.trim_start_matches(is_js_space));
        }
    }
    out
}

fn common_prefix(a: &str, b: &str) -> String {
    a.chars()
        .zip(b.chars())
        .take_while(|(x, y)| x == y)
        .map(|(x, _)| x)
        .collect()
}

fn common_suffix(a: &str, b: &str) -> String {
    let mut chars: Vec<char> = a
        .chars()
        .rev()
        .zip(b.chars().rev())
        .take_while(|(x, y)| x == y)
        .map(|(x, _)| x)
        .collect();
    chars.reverse();
    chars.into_iter().collect()
}

fn remove_prefix(text: &str, prefix: &str) -> String {
    text.strip_prefix(prefix).unwrap_or(text).to_string()
}

fn replace_prefix(text: &str, old_prefix: &str, new_prefix: &str) -> String {
    format!(
        "{new_prefix}{}",
        text.strip_prefix(old_prefix).unwrap_or(text)
    )
}

fn remove_suffix(text: &str, suffix: &str) -> String {
    replace_suffix(text, suffix, "")
}

fn replace_suffix(text: &str, old_suffix: &str, new_suffix: &str) -> String {
    if old_suffix.is_empty() {
        return format!("{text}{new_suffix}");
    }
    format!(
        "{}{new_suffix}",
        text.strip_suffix(old_suffix).unwrap_or(text)
    )
}

fn leading_ws(text: &str) -> &str {
    let len = run_length(text, is_js_space);
    &text[..len]
}

fn trailing_ws(text: &str) -> &str {
    let keep = text.trim_end_matches(is_js_space).len();
    &text[keep..]
}

/// The longest string that is a suffix of `a` and a prefix of `b` (jsdiff's `maximumOverlap`).
fn maximum_overlap(a: &str, b: &str) -> String {
    let a: Vec<char> = a.chars().collect();
    let b: Vec<char> = b.chars().collect();
    let top = a.len().min(b.len());
    for len in (1..=top).rev() {
        if a[a.len() - len..] == b[..len] {
            return b[..len].iter().collect();
        }
    }
    String::new()
}

fn post_process_words(changes: &mut [Change], opts: &DiffOptions) {
    if opts.one_change_per_token {
        return;
    }
    let mut last_keep: Option<usize> = None;
    let mut insertion: Option<usize> = None;
    let mut deletion: Option<usize> = None;
    for index in 0..changes.len() {
        if changes[index].added {
            insertion = Some(index);
        } else if changes[index].removed {
            deletion = Some(index);
        } else {
            if insertion.is_some() || deletion.is_some() {
                dedupe_whitespace(changes, last_keep, deletion, insertion, Some(index));
            }
            last_keep = Some(index);
            insertion = None;
            deletion = None;
        }
    }
    if insertion.is_some() || deletion.is_some() {
        dedupe_whitespace(changes, last_keep, deletion, insertion, None);
    }
}

/// Removes whitespace that one change object repeats from its neighbour (jsdiff's
/// `dedupeWhitespaceInChangeObjects`).
fn dedupe_whitespace(
    changes: &mut [Change],
    start_keep: Option<usize>,
    deletion: Option<usize>,
    insertion: Option<usize>,
    end_keep: Option<usize>,
) {
    match (deletion, insertion) {
        (Some(del), Some(ins)) => {
            let old_ws_prefix = leading_ws(&changes[del].value).to_string();
            let old_ws_suffix = trailing_ws(&changes[del].value).to_string();
            let new_ws_prefix = leading_ws(&changes[ins].value).to_string();
            let new_ws_suffix = trailing_ws(&changes[ins].value).to_string();
            if let Some(start) = start_keep {
                let common = common_prefix(&old_ws_prefix, &new_ws_prefix);
                changes[start].value =
                    replace_suffix(&changes[start].value, &new_ws_prefix, &common);
                changes[del].value = remove_prefix(&changes[del].value, &common);
                changes[ins].value = remove_prefix(&changes[ins].value, &common);
            }
            if let Some(end) = end_keep {
                let common = common_suffix(&old_ws_suffix, &new_ws_suffix);
                changes[end].value = replace_prefix(&changes[end].value, &new_ws_suffix, &common);
                changes[del].value = remove_suffix(&changes[del].value, &common);
                changes[ins].value = remove_suffix(&changes[ins].value, &common);
            }
        }
        (None, Some(ins)) => {
            if start_keep.is_some() {
                let ws_len = leading_ws(&changes[ins].value).len();
                changes[ins].value = changes[ins].value[ws_len..].to_string();
            }
            if let Some(end) = end_keep {
                let ws_len = leading_ws(&changes[end].value).len();
                changes[end].value = changes[end].value[ws_len..].to_string();
            }
        }
        (Some(del), None) => match (start_keep, end_keep) {
            (Some(start), Some(end)) => {
                let new_ws_full = leading_ws(&changes[end].value).to_string();
                let del_ws_start = leading_ws(&changes[del].value).to_string();
                let del_ws_end = trailing_ws(&changes[del].value).to_string();
                let new_ws_start = common_prefix(&new_ws_full, &del_ws_start);
                changes[del].value = remove_prefix(&changes[del].value, &new_ws_start);
                let remaining = remove_prefix(&new_ws_full, &new_ws_start);
                let new_ws_end = common_suffix(&remaining, &del_ws_end);
                changes[del].value = remove_suffix(&changes[del].value, &new_ws_end);
                changes[end].value = replace_prefix(&changes[end].value, &new_ws_full, &new_ws_end);
                let kept_len = new_ws_full.len() - new_ws_end.len();
                changes[start].value = replace_suffix(
                    &changes[start].value,
                    &new_ws_full,
                    &new_ws_full[..kept_len],
                );
            }
            (None, Some(end)) => {
                let end_ws_prefix = leading_ws(&changes[end].value).to_string();
                let del_ws_suffix = trailing_ws(&changes[del].value).to_string();
                let overlap = maximum_overlap(&del_ws_suffix, &end_ws_prefix);
                changes[del].value = remove_suffix(&changes[del].value, &overlap);
            }
            (Some(start), None) => {
                let start_ws_suffix = trailing_ws(&changes[start].value).to_string();
                let del_ws_prefix = leading_ws(&changes[del].value).to_string();
                let overlap = maximum_overlap(&start_ws_suffix, &del_ws_prefix);
                changes[del].value = remove_prefix(&changes[del].value, &overlap);
            }
            (None, None) => {}
        },
        (None, None) => {}
    }
}

const WORDS: Flavour = Flavour {
    tokenize: tokenize_words,
    key: key_word,
    join: join_words,
    post_process: post_process_words,
};

/// Diff by words with the surrounding whitespace folded in (`diffWords`).
pub fn diff_words(old: &str, new: &str) -> Vec<Change> {
    diff_words_with(old, new, &DiffOptions::default()).unwrap_or_default()
}

/// [`diff_words`] with options; `None` when aborted.
pub fn diff_words_with(old: &str, new: &str, opts: &DiffOptions) -> Option<Vec<Change>> {
    run_diff(old, new, &WORDS, opts)
}

fn tokenize_words_with_space(value: &str, _opts: &DiffOptions) -> Vec<String> {
    let mut tokens = Vec::new();
    let mut rest = value;
    while let Some(first) = rest.chars().next() {
        let len = if first == '\n' {
            1
        } else if first == '\r' && rest[1..].starts_with('\n') {
            2
        } else if is_word_char(first) {
            run_length(rest, is_word_char)
        } else if is_js_space(first) && first != '\r' {
            run_length(rest, |c| is_js_space(c) && c != '\n' && c != '\r')
        } else {
            first.len_utf8()
        };
        tokens.push(rest[..len].to_string());
        rest = &rest[len..];
    }
    tokens
}

const WORDS_WITH_SPACE: Flavour = Flavour {
    tokenize: tokenize_words_with_space,
    key: key_plain,
    join: join_plain,
    post_process: no_post_process,
};

/// Diff by words keeping every whitespace run and newline as its own token
/// (`diffWordsWithSpace`).
pub fn diff_words_with_space(old: &str, new: &str) -> Vec<Change> {
    diff_words_with_space_with(old, new, &DiffOptions::default()).unwrap_or_default()
}

/// [`diff_words_with_space`] with options; `None` when aborted.
pub fn diff_words_with_space_with(old: &str, new: &str, opts: &DiffOptions) -> Option<Vec<Change>> {
    run_diff(old, new, &WORDS_WITH_SPACE, opts)
}

// ---------------------------------------------------------------------------------------------
// Patches
// ---------------------------------------------------------------------------------------------

/// One hunk of a unified diff (`DiffHunk` in the contracts). `lines` carry their `+`, `-` or
/// space prefix and no line terminator; a line without trailing newline is followed by
/// [`NO_NEWLINE_MARKER`].
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Hunk {
    /// First line of the hunk in the old text (1-based).
    pub old_start: usize,
    /// Number of old lines the hunk covers.
    pub old_lines: usize,
    /// First line of the hunk in the new text (1-based).
    pub new_start: usize,
    /// Number of new lines the hunk covers.
    pub new_lines: usize,
    /// The hunk body.
    pub lines: Vec<String>,
}

/// A unified diff of one file (jsdiff's `StructuredPatch`), including the Git extensions that
/// `parse_patch` understands.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Patch {
    /// The old file name (`---` line).
    pub old_file_name: Option<String>,
    /// The new file name (`+++` line).
    pub new_file_name: Option<String>,
    /// Text after the tab on the `---` line.
    pub old_header: Option<String>,
    /// Text after the tab on the `+++` line.
    pub new_header: Option<String>,
    /// The hunks, in file order.
    pub hunks: Vec<Hunk>,
    /// The `Index:` name of the file section, when the patch has one.
    pub index: Option<String>,
    /// The section started with `diff --git`.
    pub is_git: bool,
    /// Git: the file was renamed.
    pub is_rename: bool,
    /// Git: the file was copied.
    pub is_copy: bool,
    /// Git: the file was created.
    pub is_create: bool,
    /// Git: the file was deleted.
    pub is_delete: bool,
    /// Git: a binary file differs.
    pub is_binary: bool,
    /// Git: the old file mode.
    pub old_mode: Option<String>,
    /// Git: the new file mode.
    pub new_mode: Option<String>,
}

/// Options of the patch generating functions.
#[derive(Clone)]
pub struct PatchOptions {
    /// Lines of unchanged context around each change.
    pub context: usize,
    /// Text after the tab on the `---` line.
    pub old_header: Option<String>,
    /// Text after the tab on the `+++` line.
    pub new_header: Option<String>,
    /// Options of the underlying line diff (`newline_is_token` must stay false).
    pub diff: DiffOptions,
}

impl Default for PatchOptions {
    fn default() -> Self {
        PatchOptions {
            context: DEFAULT_CONTEXT,
            old_header: None,
            new_header: None,
            diff: DiffOptions::default(),
        }
    }
}

/// Which header lines [`format_patch`] writes (jsdiff's `headerOptions`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct HeaderOptions {
    /// Write the `Index: name` line.
    pub include_index: bool,
    /// Write the `====` underline.
    pub include_underline: bool,
    /// Write the `---` and `+++` lines.
    pub include_file_headers: bool,
}

/// `Index:`, underline and file headers (the default of `createTwoFilesPatch`).
pub const INCLUDE_HEADERS: HeaderOptions = HeaderOptions {
    include_index: true,
    include_underline: true,
    include_file_headers: true,
};
/// Only the `---` and `+++` lines.
pub const FILE_HEADERS_ONLY: HeaderOptions = HeaderOptions {
    include_index: false,
    include_underline: false,
    include_file_headers: true,
};
/// Hunks only.
pub const OMIT_HEADERS: HeaderOptions = HeaderOptions {
    include_index: false,
    include_underline: false,
    include_file_headers: false,
};

/// A patch that cannot be parsed, formatted or applied (jsdiff throws `Error` with this text).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PatchError(pub String);

impl fmt::Display for PatchError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for PatchError {}

/// `text.split('\n')` with the newline kept on every line but a last one that has none.
fn split_lines(text: &str) -> Vec<String> {
    text.split_inclusive('\n').map(str::to_string).collect()
}

/// Builds the hunks of a line diff (step 1 and 2 of jsdiff's `diffLinesResultToPatch`).
fn changes_to_hunks(changes: &[Change], context: usize) -> Vec<Hunk> {
    let mut all_lines: Vec<Vec<String>> = changes.iter().map(|c| split_lines(&c.value)).collect();
    all_lines.push(Vec::new());
    let total = all_lines.len();
    let mut hunks: Vec<Hunk> = Vec::new();
    let (mut old_start, mut new_start) = (0usize, 0usize);
    let mut current: Vec<String> = Vec::new();
    let (mut old_line, mut new_line) = (1usize, 1usize);
    for i in 0..total {
        let (added, removed) = changes
            .get(i)
            .map_or((false, false), |c| (c.added, c.removed));
        let lines = &all_lines[i];
        if added || removed {
            if old_start == 0 {
                old_start = old_line;
                new_start = new_line;
                if i > 0 {
                    let prev = &all_lines[i - 1];
                    current = if context > 0 {
                        let from = prev.len().saturating_sub(context);
                        prev[from..].iter().map(|l| format!(" {l}")).collect()
                    } else {
                        Vec::new()
                    };
                    old_start = old_start.saturating_sub(current.len());
                    new_start = new_start.saturating_sub(current.len());
                }
            }
            let sign = if added { '+' } else { '-' };
            for line in lines {
                current.push(format!("{sign}{line}"));
            }
            if added {
                new_line += lines.len();
            } else {
                old_line += lines.len();
            }
        } else {
            if old_start != 0 {
                if lines.len() <= context * 2 && i + 2 < total {
                    for line in lines {
                        current.push(format!(" {line}"));
                    }
                } else {
                    let size = lines.len().min(context);
                    for line in &lines[..size] {
                        current.push(format!(" {line}"));
                    }
                    hunks.push(Hunk {
                        old_start,
                        old_lines: old_line - old_start + size,
                        new_start,
                        new_lines: new_line - new_start + size,
                        lines: std::mem::take(&mut current),
                    });
                    old_start = 0;
                    new_start = 0;
                }
            }
            old_line += lines.len();
            new_line += lines.len();
        }
    }
    for hunk in &mut hunks {
        let mut tidy = Vec::with_capacity(hunk.lines.len());
        for line in hunk.lines.drain(..) {
            match line.strip_suffix('\n') {
                Some(stripped) => tidy.push(stripped.to_string()),
                None => {
                    tidy.push(line);
                    tidy.push(NO_NEWLINE_MARKER.to_string());
                }
            }
        }
        hunk.lines = tidy;
    }
    hunks
}

/// The hunks that turn `old` into `new` with `context` lines of context
/// (`structuredPatch(old_name, new_name, old, new, undefined, undefined, { context })`).
pub fn structured_patch(
    old_name: &str,
    new_name: &str,
    old: &str,
    new: &str,
    context: usize,
) -> Patch {
    let options = PatchOptions {
        context,
        ..PatchOptions::default()
    };
    structured_patch_with(old_name, new_name, old, new, &options).unwrap_or_else(|| Patch {
        old_file_name: Some(old_name.to_string()),
        new_file_name: Some(new_name.to_string()),
        ..Patch::default()
    })
}

/// [`structured_patch`] with headers and diff options; `None` when the diff was aborted (the
/// callers of jsdiff then use `?.hunks ?? []`).
pub fn structured_patch_with(
    old_name: &str,
    new_name: &str,
    old: &str,
    new: &str,
    options: &PatchOptions,
) -> Option<Patch> {
    let mut diff_options = options.diff.clone();
    diff_options.newline_is_token = false;
    let changes = diff_lines_with(old, new, &diff_options)?;
    Some(Patch {
        old_file_name: Some(old_name.to_string()),
        new_file_name: Some(new_name.to_string()),
        old_header: options.old_header.clone(),
        new_header: options.new_header.clone(),
        hunks: changes_to_hunks(&changes, options.context),
        ..Patch::default()
    })
}

fn needs_quoting(name: &str) -> bool {
    name.chars()
        .any(|c| !('\u{20}'..='\u{7e}').contains(&c) || c == '"' || c == '\\')
}

/// C-style quotes a file name the way Git and GNU diff do, when it needs quoting.
fn quote_file_name_if_needed(name: &str) -> String {
    if !needs_quoting(name) {
        return name.to_string();
    }
    let mut out = String::from("\"");
    for &b in name.as_bytes() {
        match b {
            0x07 => out.push_str("\\a"),
            0x08 => out.push_str("\\b"),
            0x09 => out.push_str("\\t"),
            0x0a => out.push_str("\\n"),
            0x0b => out.push_str("\\v"),
            0x0c => out.push_str("\\f"),
            0x0d => out.push_str("\\r"),
            0x22 => out.push_str("\\\""),
            0x5c => out.push_str("\\\\"),
            0x20..=0x7e => out.push(char::from(b)),
            _ => out.push_str(&format!("\\{b:03o}")),
        }
    }
    out.push('"');
    out
}

/// Formats one patch as unified diff text (jsdiff's `formatPatch` for a single patch).
pub fn format_patch(patch: &Patch, header_options: &HeaderOptions) -> Result<String, PatchError> {
    let mut ret: Vec<String> = Vec::new();
    let mut header_options = *header_options;
    if patch.is_git {
        header_options = INCLUDE_HEADERS;
        let old_name = match patch.old_file_name.as_deref() {
            Some(name) if !name.is_empty() => name,
            _ => {
                return Err(PatchError(
                    "oldFileName must be specified for Git patches".into(),
                ));
            }
        };
        let new_name = match patch.new_file_name.as_deref() {
            Some(name) if !name.is_empty() => name,
            _ => {
                return Err(PatchError(
                    "newFileName must be specified for Git patches".into(),
                ));
            }
        };
        let mut git_old = old_name.to_string();
        let mut git_new = new_name.to_string();
        if patch.is_create && git_old == "/dev/null" {
            git_old = match git_new.strip_prefix("b/") {
                Some(rest) => format!("a/{rest}"),
                None => git_new.clone(),
            };
        } else if patch.is_delete && git_new == "/dev/null" {
            git_new = match git_old.strip_prefix("a/") {
                Some(rest) => format!("b/{rest}"),
                None => git_old.clone(),
            };
        }
        ret.push(format!(
            "diff --git {} {}",
            quote_file_name_if_needed(&git_old),
            quote_file_name_if_needed(&git_new)
        ));
        if patch.is_delete {
            ret.push(format!(
                "deleted file mode {}",
                patch.old_mode.as_deref().unwrap_or("100644")
            ));
        }
        if patch.is_create {
            ret.push(format!(
                "new file mode {}",
                patch.new_mode.as_deref().unwrap_or("100644")
            ));
        }
        if let (Some(old_mode), Some(new_mode)) = (&patch.old_mode, &patch.new_mode)
            && !old_mode.is_empty()
            && !new_mode.is_empty()
            && !patch.is_delete
            && !patch.is_create
        {
            ret.push(format!("old mode {old_mode}"));
            ret.push(format!("new mode {new_mode}"));
        }
        let bare_old = old_name.strip_prefix("a/").unwrap_or(old_name);
        let bare_new = new_name.strip_prefix("b/").unwrap_or(new_name);
        if patch.is_rename {
            ret.push(format!(
                "rename from {}",
                quote_file_name_if_needed(bare_old)
            ));
            ret.push(format!("rename to {}", quote_file_name_if_needed(bare_new)));
        }
        if patch.is_copy {
            ret.push(format!("copy from {}", quote_file_name_if_needed(bare_old)));
            ret.push(format!("copy to {}", quote_file_name_if_needed(bare_new)));
        }
    } else {
        if header_options.include_index
            && patch.old_file_name == patch.new_file_name
            && let Some(name) = &patch.old_file_name
        {
            ret.push(format!("Index: {name}"));
        }
        if header_options.include_underline {
            ret.push("=".repeat(67));
        }
    }
    let has_hunks = !patch.hunks.is_empty();
    if header_options.include_file_headers
        && (!patch.is_git || has_hunks)
        && let (Some(old_name), Some(new_name)) = (&patch.old_file_name, &patch.new_file_name)
    {
        let old_header = patch.old_header.as_deref().filter(|h| !h.is_empty());
        let new_header = patch.new_header.as_deref().filter(|h| !h.is_empty());
        ret.push(format!(
            "--- {}{}",
            quote_file_name_if_needed(old_name),
            old_header.map(|h| format!("\t{h}")).unwrap_or_default()
        ));
        ret.push(format!(
            "+++ {}{}",
            quote_file_name_if_needed(new_name),
            new_header.map(|h| format!("\t{h}")).unwrap_or_default()
        ));
    }
    for hunk in &patch.hunks {
        let old_start = hunk.old_start as i64 - i64::from(hunk.old_lines == 0);
        let new_start = hunk.new_start as i64 - i64::from(hunk.new_lines == 0);
        ret.push(format!(
            "@@ -{old_start},{} +{new_start},{} @@",
            hunk.old_lines, hunk.new_lines
        ));
        ret.extend(hunk.lines.iter().cloned());
    }
    Ok(format!("{}\n", ret.join("\n")))
}

/// Formats several patches one after the other (jsdiff's `formatPatch` on an array).
pub fn format_patches(
    patches: &[Patch],
    header_options: &HeaderOptions,
) -> Result<String, PatchError> {
    if patches.len() > 1
        && !header_options.include_file_headers
        && !patches.iter().all(|p| p.is_git)
    {
        return Err(PatchError(
            "Cannot omit file headers on a multi-file patch. (The result would be unparseable; \
             how would a tool trying to apply the patch know which changes are to which file?)"
                .into(),
        ));
    }
    let mut parts = Vec::with_capacity(patches.len());
    for patch in patches {
        parts.push(format_patch(patch, header_options)?);
    }
    Ok(parts.join("\n"))
}

/// A unified diff of two texts with two file names (`createTwoFilesPatch`); the aborted case of
/// a diff with a cancel token is `None`.
pub fn create_two_files_patch_with(
    old_name: &str,
    new_name: &str,
    old: &str,
    new: &str,
    options: &PatchOptions,
    header_options: &HeaderOptions,
) -> Option<String> {
    let patch = structured_patch_with(old_name, new_name, old, new, options)?;
    format_patch(&patch, header_options).ok()
}

/// A unified diff of two texts with two file names and `context` lines of context
/// (`createTwoFilesPatch` with the default headers).
pub fn create_two_files_patch(
    old_name: &str,
    new_name: &str,
    old: &str,
    new: &str,
    context: usize,
) -> String {
    let options = PatchOptions {
        context,
        ..PatchOptions::default()
    };
    create_two_files_patch_with(old_name, new_name, old, new, &options, &INCLUDE_HEADERS)
        .unwrap_or_default()
}

/// A unified diff of one file (`createPatch`).
pub fn create_patch(file_name: &str, old: &str, new: &str, context: usize) -> String {
    create_two_files_patch(file_name, file_name, old, new, context)
}

// ---------------------------------------------------------------------------------------------
// Parsing patches
// ---------------------------------------------------------------------------------------------

fn is_git_diff_header(line: &str) -> bool {
    line.starts_with("diff --git ")
}

/// `^diff(?: -r \w+)+\s`
fn is_hg_diff_header(line: &str) -> bool {
    hg_header_len(line, false).is_some()
}

/// The length of the match of `^diff(?: -r \w+)+\s` (with the trailing `\s+` when `lazy_ws`).
fn hg_header_len(line: &str, with_trailing_ws: bool) -> Option<usize> {
    let mut pos = line.strip_prefix("diff").map(|_| 4)?;
    let mut groups = 0;
    while line[pos..].starts_with(" -r ") {
        let word = run_length(&line[pos + 4..], |c| c.is_ascii_alphanumeric() || c == '_');
        if word == 0 {
            break;
        }
        pos += 4 + word;
        groups += 1;
    }
    if groups == 0 || !line[pos..].chars().next().is_some_and(is_js_space) {
        return None;
    }
    if with_trailing_ws {
        pos += run_length(&line[pos..], is_js_space);
    } else {
        pos += line[pos..].chars().next().map_or(0, char::len_utf8);
    }
    Some(pos)
}

fn is_index_header(line: &str) -> bool {
    line.strip_prefix("Index:")
        .and_then(|r| r.chars().next())
        .is_some_and(is_js_space)
}

fn is_diff_header(line: &str) -> bool {
    is_git_diff_header(line) || is_index_header(line) || is_hg_diff_header(line)
}

/// `^(---|\+\+\+)\s`
fn is_file_header(line: &str) -> bool {
    (line.starts_with("---") || line.starts_with("+++"))
        && line[3..].chars().next().is_some_and(is_js_space)
}

/// `^@@\s`
fn is_hunk_header(line: &str) -> bool {
    line.starts_with("@@") && line[2..].chars().next().is_some_and(is_js_space)
}

/// The text of a `(.*)` capture: up to the first JavaScript line terminator.
fn dot_star(text: &str) -> &str {
    let end = text
        .find(['\r', '\n', '\u{2028}', '\u{2029}'])
        .unwrap_or(text.len());
    &text[..end]
}

/// `^<prefix>(\d+)`: the leading ASCII digits after `prefix`.
fn mode_after<'a>(line: &'a str, prefix: &str) -> Option<&'a str> {
    let rest = line.strip_prefix(prefix)?;
    let len = run_length(rest, |c| c.is_ascii_digit());
    (len > 0).then(|| &rest[..len])
}

/// Parses a C-style quoted file name. Returns the name and the byte length consumed (quotes
/// included), or `None` for a malformed or unterminated name.
fn parse_quoted_file_name(text: &str) -> Option<(String, usize)> {
    let bytes = text.as_bytes();
    if bytes.first() != Some(&b'"') {
        return None;
    }
    let mut result: Vec<u8> = Vec::new();
    let mut j = 1usize;
    while j < bytes.len() {
        if bytes[j] == b'"' {
            return Some((String::from_utf8_lossy(&result).into_owned(), j + 1));
        }
        if bytes[j] == b'\\' && j + 1 < bytes.len() {
            j += 1;
            match bytes[j] {
                b'a' => result.push(0x07),
                b'b' => result.push(0x08),
                b'f' => result.push(0x0c),
                b'n' => result.push(b'\n'),
                b'r' => result.push(b'\r'),
                b't' => result.push(b'\t'),
                b'v' => result.push(0x0b),
                b'\\' => result.push(b'\\'),
                b'"' => result.push(b'"'),
                b'0'..=b'7' => {
                    let octal = |at: usize| -> Option<u8> {
                        let digits = bytes.get(at..at + 3)?;
                        if !digits.iter().all(|d| (b'0'..=b'7').contains(d)) {
                            return None;
                        }
                        let value = digits
                            .iter()
                            .fold(0u32, |acc, d| acc * 8 + u32::from(d - b'0'));
                        Some((value & 0xff) as u8)
                    };
                    let mut raw = vec![octal(j)?];
                    j += 3;
                    while bytes.get(j) == Some(&b'\\')
                        && bytes.get(j + 1).is_some_and(|d| (b'0'..=b'7').contains(d))
                    {
                        raw.push(octal(j + 1)?);
                        j += 4;
                    }
                    result.extend_from_slice(String::from_utf8_lossy(&raw).as_bytes());
                    continue;
                }
                _ => return None,
            }
            j += 1;
        } else {
            result.push(bytes[j]);
            j += 1;
        }
    }
    None
}

fn unquote_if_quoted(text: &str) -> String {
    if text.starts_with('"')
        && let Some((name, _)) = parse_quoted_file_name(text)
    {
        return name;
    }
    text.to_string()
}

/// The old and new names of a `diff --git` line, or `None` when they cannot be told apart.
fn parse_git_diff_header(line: &str) -> Option<(String, String)> {
    let rest = line.strip_prefix("diff --git ").unwrap_or(line);
    if rest.starts_with('"') {
        let (old_name, raw_len) = parse_quoted_file_name(rest)?;
        let after_old = rest.get(raw_len + 1..).unwrap_or("");
        let new_name = if after_old.starts_with('"') {
            parse_quoted_file_name(after_old)?.0
        } else {
            after_old.to_string()
        };
        return Some((old_name, new_name));
    }
    if let Some(quote) = rest.find('"').filter(|&q| q > 0) {
        let old_name = rest[..quote - 1].to_string();
        let (new_name, _) = parse_quoted_file_name(&rest[quote..])?;
        return Some((old_name, new_name));
    }
    if rest.starts_with("a/") {
        let mut splits: Vec<usize> = Vec::new();
        let mut from = 1usize;
        while let Some(found) = rest.get(from..).and_then(|tail| tail.find(" b/")) {
            splits.push(from + found);
            from = from + found + 1;
        }
        if !splits.is_empty() {
            let mid = splits[splits.len() / 2];
            return Some((rest[..mid].to_string(), rest[mid + 1..].to_string()));
        }
    }
    None
}

struct PatchParser<'a> {
    lines: Vec<&'a str>,
    i: usize,
    list: Vec<Patch>,
}

impl<'a> PatchParser<'a> {
    fn line(&self) -> Option<&'a str> {
        self.lines.get(self.i).copied()
    }

    /// One section of the patch. Mirrors jsdiff's `parseIndex`.
    fn parse_index(&mut self) -> Result<(), PatchError> {
        let mut index = Patch::default();
        let mut seen_diff_header = false;
        while let Some(line) = self.line() {
            if is_file_header(line) || is_hunk_header(line) {
                break;
            }
            if is_git_diff_header(line) {
                if seen_diff_header {
                    self.list.push(index);
                    return Ok(());
                }
                seen_diff_header = true;
                index.is_git = true;
                if let Some((old_name, new_name)) = parse_git_diff_header(line) {
                    index.old_file_name = Some(old_name);
                    index.new_file_name = Some(new_name);
                }
                self.i += 1;
                while let Some(ext) = self.line() {
                    if is_file_header(ext) || is_hunk_header(ext) || is_diff_header(ext) {
                        break;
                    }
                    apply_git_extended_header(&mut index, ext);
                    self.i += 1;
                }
                continue;
            } else if is_diff_header(line) {
                if seen_diff_header {
                    self.list.push(index);
                    return Ok(());
                }
                seen_diff_header = true;
                let prefix_len = if let Some(rest) = line.strip_prefix("Index:") {
                    Some(6 + run_length(rest, is_js_space))
                } else {
                    hg_header_len(line, true)
                };
                if let Some(len) = prefix_len {
                    index.index = Some(js_trim(&line[len..]).to_string());
                }
            }
            self.i += 1;
        }
        self.parse_file_header(&mut index);
        self.parse_file_header(&mut index);
        if index.old_file_name.is_some() != index.new_file_name.is_some() {
            let present = index
                .old_file_name
                .as_deref()
                .or(index.new_file_name.as_deref());
            return Err(PatchError(format!(
                "Missing {} file header for {}",
                if index.old_file_name.is_some() {
                    "\"+++ ...\""
                } else {
                    "\"--- ...\""
                },
                present.unwrap_or("")
            )));
        }
        while let Some(line) = self.line() {
            if is_diff_header(line)
                || is_file_header(line)
                || line.starts_with(
                    "===================================================================",
                )
            {
                break;
            } else if is_hunk_header(line) {
                let hunk = self.parse_hunk()?;
                index.hunks.push(hunk);
            } else {
                self.i += 1;
            }
        }
        self.list.push(index);
        Ok(())
    }

    /// Parses a `---` or `+++` line if the parser is on one.
    fn parse_file_header(&mut self, index: &mut Patch) {
        let Some(line) = self.line() else { return };
        let prefix = if line.starts_with("---") {
            "---"
        } else if line.starts_with("+++") {
            "+++"
        } else {
            return;
        };
        if !line[3..].chars().next().is_some_and(is_js_space) {
            return;
        }
        let mut data = js_trim(&line[3..]).split('\t');
        let first = data.next().unwrap_or("");
        let header = js_trim(data.next().unwrap_or("")).to_string();
        let file_name = if first.starts_with('"') {
            unquote_if_quoted(first)
        } else {
            first.replace("\\\\", "\\")
        };
        if prefix == "---" {
            index.old_file_name = Some(file_name);
            index.old_header = Some(header);
        } else {
            index.new_file_name = Some(file_name);
            index.new_header = Some(header);
        }
        self.i += 1;
    }

    /// Parses a hunk; the parser is on its `@@` line.
    fn parse_hunk(&mut self) -> Result<Hunk, PatchError> {
        let header_index = self.i;
        let header_line = self.lines[self.i];
        self.i += 1;
        let (old_start, old_count, new_start, new_count) = parse_hunk_header(header_line)
            .ok_or_else(|| {
                PatchError(format!(
                    "Unknown hunk header at line {}: {header_line}",
                    header_index + 1
                ))
            })?;
        let mut hunk = Hunk {
            old_start,
            old_lines: old_count.unwrap_or(1),
            new_start,
            new_lines: new_count.unwrap_or(1),
            lines: Vec::new(),
        };
        if hunk.old_lines == 0 {
            hunk.old_start += 1;
        }
        if hunk.new_lines == 0 {
            hunk.new_start += 1;
        }
        let (mut add_count, mut remove_count) = (0usize, 0usize);
        while let Some(line) = self.line() {
            let more = remove_count < hunk.old_lines
                || add_count < hunk.new_lines
                || line.starts_with('\\');
            if !more {
                break;
            }
            let operation = if line.is_empty() && self.i != self.lines.len() - 1 {
                Some(' ')
            } else {
                line.chars().next()
            };
            match operation {
                Some(op @ ('+' | '-' | ' ' | '\\')) => {
                    hunk.lines.push(line.to_string());
                    match op {
                        '+' => add_count += 1,
                        '-' => remove_count += 1,
                        ' ' => {
                            add_count += 1;
                            remove_count += 1;
                        }
                        _ => {}
                    }
                }
                _ => {
                    return Err(PatchError(format!(
                        "Hunk at line {} contained invalid line {line}",
                        header_index + 1
                    )));
                }
            }
            self.i += 1;
        }
        if add_count == 0 && hunk.new_lines == 1 {
            hunk.new_lines = 0;
        }
        if remove_count == 0 && hunk.old_lines == 1 {
            hunk.old_lines = 0;
        }
        if add_count != hunk.new_lines {
            return Err(PatchError(format!(
                "Added line count did not match for hunk at line {}",
                header_index + 1
            )));
        }
        if remove_count != hunk.old_lines {
            return Err(PatchError(format!(
                "Removed line count did not match for hunk at line {}",
                header_index + 1
            )));
        }
        if let Some(next) = self.line()
            && next.starts_with(['+', ' ', '-'])
            && !is_file_header(next)
        {
            return Err(PatchError(format!(
                "Hunk at line {} has more lines than expected \
                 (expected {} old lines and {} new lines)",
                header_index + 1,
                hunk.old_lines,
                hunk.new_lines
            )));
        }
        Ok(hunk)
    }
}

/// Reads `@@ -a[,b] +c[,d] @@` (searched anywhere in the line, as jsdiff's `split` does).
fn parse_hunk_header(line: &str) -> Option<(usize, Option<usize>, usize, Option<usize>)> {
    let number = |text: &str| -> Option<(usize, usize)> {
        let len = run_length(text, |c| c.is_ascii_digit());
        if len == 0 {
            return None;
        }
        Some((text[..len].parse().ok()?, len))
    };
    let mut from = 0usize;
    while let Some(found) = line.get(from..).and_then(|tail| tail.find("@@ -")) {
        let at = from + found;
        from = at + 1;
        let mut rest = &line[at + 4..];
        let Some((old_start, len)) = number(rest) else {
            continue;
        };
        rest = &rest[len..];
        let mut old_count = None;
        if let Some(after) = rest.strip_prefix(',') {
            let Some((count, len)) = number(after) else {
                continue;
            };
            old_count = Some(count);
            rest = &after[len..];
        }
        let Some(after) = rest.strip_prefix(" +") else {
            continue;
        };
        let Some((new_start, len)) = number(after) else {
            continue;
        };
        rest = &after[len..];
        let mut new_count = None;
        if let Some(after) = rest.strip_prefix(',') {
            let Some((count, len)) = number(after) else {
                continue;
            };
            new_count = Some(count);
            rest = &after[len..];
        }
        if rest.starts_with(" @@") {
            return Some((old_start, old_count, new_start, new_count));
        }
    }
    None
}

/// One line of the extended header block that follows `diff --git`.
fn apply_git_extended_header(index: &mut Patch, line: &str) {
    if let Some(rest) = line.strip_prefix("rename from ") {
        index.old_file_name = Some(format!("a/{}", unquote_if_quoted(dot_star(rest))));
        index.is_rename = true;
    }
    if let Some(rest) = line.strip_prefix("rename to ") {
        index.new_file_name = Some(format!("b/{}", unquote_if_quoted(dot_star(rest))));
        index.is_rename = true;
    }
    if let Some(rest) = line.strip_prefix("copy from ") {
        index.old_file_name = Some(format!("a/{}", unquote_if_quoted(dot_star(rest))));
        index.is_copy = true;
    }
    if let Some(rest) = line.strip_prefix("copy to ") {
        index.new_file_name = Some(format!("b/{}", unquote_if_quoted(dot_star(rest))));
        index.is_copy = true;
    }
    if let Some(mode) = mode_after(line, "new file mode ") {
        index.is_create = true;
        index.new_mode = Some(mode.to_string());
    }
    if let Some(mode) = mode_after(line, "deleted file mode ") {
        index.is_delete = true;
        index.old_mode = Some(mode.to_string());
    }
    if let Some(mode) = mode_after(line, "old mode ") {
        index.old_mode = Some(mode.to_string());
    }
    if let Some(mode) = mode_after(line, "new mode ") {
        index.new_mode = Some(mode.to_string());
    }
    if line.starts_with("Binary files ") {
        index.is_binary = true;
    }
}

/// Parses unified diff text, possibly of several files and in Git's dialect (`parsePatch`).
pub fn parse_patch(text: &str) -> Result<Vec<Patch>, PatchError> {
    let mut parser = PatchParser {
        lines: text.split('\n').collect(),
        i: 0,
        list: Vec::new(),
    };
    while parser.i < parser.lines.len() {
        parser.parse_index()?;
    }
    Ok(parser.list)
}

// ---------------------------------------------------------------------------------------------
// Applying patches
// ---------------------------------------------------------------------------------------------

/// Options of [`apply_patch_with`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ApplyOptions {
    /// Maximum number of mismatching context lines per hunk (0 means exact).
    pub fuzz_factor: usize,
    /// Convert the patch to the line endings of the source when one is Windows-only and the
    /// other Unix-only. jsdiff's default is true.
    pub auto_convert_line_endings: bool,
}

impl Default for ApplyOptions {
    /// jsdiff's defaults: no fuzz, line endings converted.
    fn default() -> Self {
        ApplyOptions {
            fuzz_factor: 0,
            auto_convert_line_endings: true,
        }
    }
}

fn has_only_win_line_endings(text: &str) -> bool {
    let bytes = text.as_bytes();
    text.contains("\r\n")
        && !text.starts_with('\n')
        && !bytes
            .iter()
            .enumerate()
            .any(|(i, &b)| b == b'\n' && i > 0 && bytes[i - 1] != b'\r')
}

fn has_only_unix_line_endings(text: &str) -> bool {
    !text.contains("\r\n") && text.contains('\n')
}

fn patch_is_unix(patch: &Patch) -> bool {
    !patch.hunks.iter().any(|h| {
        h.lines
            .iter()
            .any(|l| !l.starts_with('\\') && l.ends_with('\r'))
    })
}

fn patch_is_win(patch: &Patch) -> bool {
    let any_cr = patch
        .hunks
        .iter()
        .any(|h| h.lines.iter().any(|l| l.ends_with('\r')));
    any_cr
        && patch.hunks.iter().all(|h| {
            h.lines.iter().enumerate().all(|(i, l)| {
                l.starts_with('\\')
                    || l.ends_with('\r')
                    || h.lines
                        .get(i + 1)
                        .is_some_and(|next| next.starts_with('\\'))
            })
        })
}

fn unix_to_win(patch: &Patch) -> Patch {
    let mut out = patch.clone();
    for hunk in &mut out.hunks {
        let source = hunk.lines.clone();
        for (i, line) in hunk.lines.iter_mut().enumerate() {
            let keep = line.starts_with('\\')
                || line.ends_with('\r')
                || source.get(i + 1).is_some_and(|next| next.starts_with('\\'));
            if !keep {
                line.push('\r');
            }
        }
    }
    out
}

fn win_to_unix(patch: &Patch) -> Patch {
    let mut out = patch.clone();
    for hunk in &mut out.hunks {
        for line in &mut hunk.lines {
            if line.ends_with('\r') {
                line.pop();
            }
        }
    }
    out
}

/// jsdiff's `distanceIterator`: positions of `[min, max]` by growing distance from `start`.
struct DistanceIterator {
    start: i64,
    min_line: i64,
    max_line: i64,
    want_forward: bool,
    backward_exhausted: bool,
    forward_exhausted: bool,
    local_offset: i64,
}

impl DistanceIterator {
    fn new(start: i64, min_line: i64, max_line: i64) -> Self {
        DistanceIterator {
            start,
            min_line,
            max_line,
            want_forward: true,
            backward_exhausted: false,
            forward_exhausted: false,
            local_offset: 1,
        }
    }

    fn advance(&mut self) -> Option<i64> {
        loop {
            if self.want_forward && !self.forward_exhausted {
                if self.backward_exhausted {
                    self.local_offset += 1;
                } else {
                    self.want_forward = false;
                }
                if self.start + self.local_offset <= self.max_line {
                    return Some(self.start + self.local_offset);
                }
                self.forward_exhausted = true;
            }
            if !self.backward_exhausted {
                if !self.forward_exhausted {
                    self.want_forward = true;
                }
                if self.min_line <= self.start - self.local_offset {
                    let value = self.start - self.local_offset;
                    self.local_offset += 1;
                    return Some(value);
                }
                self.backward_exhausted = true;
                continue;
            }
            return None;
        }
    }
}

fn set_slot(slots: &mut Vec<String>, index: usize, value: &str) {
    if index < slots.len() {
        slots[index] = value.to_string();
    } else {
        slots.resize(index, String::new());
        slots.push(value.to_string());
    }
}

/// Where `apply_hunk` stands: the position in the old lines, the position in the hunk and
/// the mismatch budget that is left.
#[derive(Clone, Copy)]
struct FitCursor {
    to_pos: i64,
    max_errors: usize,
    hunk_i: usize,
    last_context_matched: bool,
    patched_len: usize,
}

struct HunkFitter<'a> {
    lines: &'a [&'a str],
}

impl HunkFitter<'_> {
    fn line_at(&self, pos: i64) -> Option<&str> {
        usize::try_from(pos)
            .ok()
            .and_then(|p| self.lines.get(p))
            .copied()
    }

    /// Tries to fit the hunk at the cursor with at most `max_errors` mismatches. On success the
    /// result lines are in `patched` and the index of the last old line used is returned.
    fn apply_hunk(
        &self,
        hunk_lines: &[String],
        cursor: FitCursor,
        patched: &mut Vec<String>,
    ) -> Option<i64> {
        let FitCursor {
            mut to_pos,
            max_errors,
            mut hunk_i,
            mut last_context_matched,
            mut patched_len,
        } = cursor;
        let mut consecutive_old_context = 0usize;
        let mut next_context_must_match = false;
        while hunk_i < hunk_lines.len() {
            let hunk_line = &hunk_lines[hunk_i];
            let (operation, content) = match hunk_line.chars().next() {
                Some(op) => (op, &hunk_line[op.len_utf8()..]),
                None => (' ', ""),
            };
            if operation == '-' {
                if self.line_at(to_pos) == Some(content) {
                    to_pos += 1;
                    consecutive_old_context = 0;
                } else {
                    let current = self.line_at(to_pos)?;
                    if max_errors == 0 {
                        return None;
                    }
                    set_slot(patched, patched_len, current);
                    let skipped = FitCursor {
                        to_pos: to_pos + 1,
                        max_errors: max_errors - 1,
                        hunk_i,
                        last_context_matched: false,
                        patched_len: patched_len + 1,
                    };
                    return self.apply_hunk(hunk_lines, skipped, patched);
                }
            }
            if operation == '+' {
                if !last_context_matched {
                    return None;
                }
                set_slot(patched, patched_len, content);
                patched_len += 1;
                consecutive_old_context = 0;
                next_context_must_match = true;
            }
            if operation == ' ' {
                consecutive_old_context += 1;
                set_slot(patched, patched_len, self.line_at(to_pos).unwrap_or(""));
                if self.line_at(to_pos) == Some(content) {
                    patched_len += 1;
                    last_context_matched = true;
                    next_context_must_match = false;
                    to_pos += 1;
                } else {
                    if next_context_must_match || max_errors == 0 {
                        return None;
                    }
                    // Three explanations of the mismatch, in jsdiff's order: the old text has a
                    // substitution, an insertion or a deletion that the hunk context lacks. A
                    // line that is empty counts as absent (jsdiff tests `lines[toPos] && ...`).
                    let budget = max_errors - 1;
                    if self.line_at(to_pos).is_some_and(|l| !l.is_empty()) {
                        let substitution = FitCursor {
                            to_pos: to_pos + 1,
                            max_errors: budget,
                            hunk_i: hunk_i + 1,
                            last_context_matched: false,
                            patched_len: patched_len + 1,
                        };
                        let fitted = self.apply_hunk(hunk_lines, substitution, patched);
                        if fitted.is_some() {
                            return fitted;
                        }
                        let insertion = FitCursor {
                            hunk_i,
                            ..substitution
                        };
                        let fitted = self.apply_hunk(hunk_lines, insertion, patched);
                        if fitted.is_some() {
                            return fitted;
                        }
                    }
                    let deletion = FitCursor {
                        to_pos,
                        max_errors: budget,
                        hunk_i: hunk_i + 1,
                        last_context_matched: false,
                        patched_len,
                    };
                    return self.apply_hunk(hunk_lines, deletion, patched);
                }
            }
            hunk_i += 1;
        }
        patched_len -= consecutive_old_context;
        to_pos -= consecutive_old_context as i64;
        patched.truncate(patched_len);
        Some(to_pos - 1)
    }
}

/// Applies a patch the way ZCodium calls `applyPatch(source, patch, { autoConvertLineEndings:
/// false, fuzzFactor: 0 })`: hunks must fit exactly, line endings are not converted. `None`
/// when a hunk does not fit (jsdiff returns `false`).
pub fn apply_patch(source: &str, patch: &Patch) -> Option<String> {
    let options = ApplyOptions {
        fuzz_factor: 0,
        auto_convert_line_endings: false,
    };
    apply_patch_with(source, patch, &options)
}

/// [`apply_patch`] with jsdiff's options.
pub fn apply_patch_with(source: &str, patch: &Patch, options: &ApplyOptions) -> Option<String> {
    let converted;
    let mut patch = patch;
    if options.auto_convert_line_endings {
        if has_only_win_line_endings(source) && patch_is_unix(patch) {
            converted = unix_to_win(patch);
            patch = &converted;
        } else if has_only_unix_line_endings(source) && patch_is_win(patch) {
            converted = win_to_unix(patch);
            patch = &converted;
        }
    }
    let fuzz = options.fuzz_factor;
    let mut lines: Vec<&str> = source.split('\n').collect();
    let hunks = &patch.hunks;
    let Some(last_hunk) = hunks.last() else {
        return Some(source.to_string());
    };
    let mut prev_line = "";
    let (mut remove_eofnl, mut add_eofnl) = (false, false);
    for line in &last_hunk.lines {
        if line.starts_with('\\') {
            if prev_line.starts_with('+') {
                remove_eofnl = true;
            } else if prev_line.starts_with('-') {
                add_eofnl = true;
            }
        }
        prev_line = line;
    }
    if remove_eofnl {
        if add_eofnl {
            if fuzz == 0 && lines.last() == Some(&"") {
                return None;
            }
        } else if lines.last() == Some(&"") {
            lines.pop();
        } else if fuzz == 0 {
            return None;
        }
    } else if add_eofnl {
        if lines.last() != Some(&"") {
            lines.push("");
        } else if fuzz == 0 {
            return None;
        }
    }
    let fitter = HunkFitter { lines: &lines };
    let mut result = LineJoiner::default();
    let mut min_line: i64 = 0;
    let mut prev_hunk_offset: i64 = 0;
    for hunk in hunks {
        let max_line = lines.len() as i64 - hunk.old_lines as i64 + fuzz as i64;
        let mut fit: Option<(i64, i64, Vec<String>)> = None;
        'errors: for max_errors in 0..=fuzz {
            let first = hunk.old_start as i64 + prev_hunk_offset - 1;
            let mut iterator = DistanceIterator::new(first, min_line, max_line);
            let mut candidate = Some(first);
            while let Some(to_pos) = candidate {
                let mut patched: Vec<String> = Vec::new();
                let start = FitCursor {
                    to_pos,
                    max_errors,
                    hunk_i: 0,
                    last_context_matched: true,
                    patched_len: 0,
                };
                if let Some(last) = fitter.apply_hunk(&hunk.lines, start, &mut patched) {
                    fit = Some((to_pos, last, patched));
                    break 'errors;
                }
                candidate = iterator.advance();
            }
        }
        let (to_pos, old_line_last_i, patched) = fit?;
        // Lines beyond the end of the text read as empty, as `undefined` joins to "".
        let mut i = min_line;
        while i < to_pos {
            result.push(fitter.line_at(i).unwrap_or(""));
            i += 1;
        }
        for line in &patched {
            result.push(line);
        }
        min_line = old_line_last_i + 1;
        prev_hunk_offset = to_pos + 1 - hunk.old_start as i64;
    }
    let mut i = min_line;
    while i < lines.len() as i64 {
        result.push(fitter.line_at(i).unwrap_or(""));
        i += 1;
    }
    Some(result.out)
}

/// `array.join("\n")` built piece by piece.
#[derive(Default)]
struct LineJoiner {
    out: String,
    any: bool,
}

impl LineJoiner {
    fn push(&mut self, line: &str) {
        if self.any {
            self.out.push('\n');
        }
        self.out.push_str(line);
        self.any = true;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn enc_changes(changes: &[Change]) -> String {
        changes
            .iter()
            .map(|c| {
                let sign = if c.added {
                    '+'
                } else if c.removed {
                    '-'
                } else {
                    '='
                };
                format!("{sign}{}[{}]", c.count, c.value)
            })
            .collect::<Vec<_>>()
            .join(",")
    }

    struct Rng(u32);

    impl Rng {
        fn next(&mut self) -> u32 {
            let mut x = self.0;
            x ^= x << 13;
            x ^= x >> 17;
            x ^= x << 5;
            self.0 = x;
            x
        }

        fn below(&mut self, n: usize) -> usize {
            self.next() as usize % n
        }
    }

    const VOCAB: [&str; 15] = [
        "a",
        "b",
        "c",
        "foo bar",
        "  indent",
        "",
        "x y z",
        "the quick brown fox",
        "tab\there",
        "\u{e9} \u{fc}",
        "\u{65e5}\u{672c}\u{8a9e} \u{30c6}\u{30ad}\u{30b9}\u{30c8}",
        "end.",
        "\u{1F600} smile",
        "  ",
        "foo\u{a0}bar",
    ];

    fn gen_text(r: &mut Rng) -> String {
        let n = r.below(15);
        let eol = if r.below(4) == 0 { "\r\n" } else { "\n" };
        let mut lines = Vec::new();
        for _ in 0..n {
            lines.push(VOCAB[r.below(VOCAB.len())]);
        }
        let mut text = lines.join(eol);
        if n > 0 && r.below(4) != 0 {
            text.push_str(eol);
        }
        text
    }

    fn mutate(r: &mut Rng, text: &str) -> String {
        let mut parts: Vec<String> = text.split('\n').map(str::to_string).collect();
        let ops = 1 + r.below(4);
        for _ in 0..ops {
            let at = r.below(parts.len() + 1);
            match r.below(3) {
                0 => {
                    if at < parts.len() {
                        parts.remove(at);
                    }
                }
                1 => parts.insert(at, VOCAB[r.below(VOCAB.len())].to_string()),
                _ => {
                    if at < parts.len() {
                        parts[at] = VOCAB[r.below(VOCAB.len())].to_string();
                    }
                }
            }
        }
        parts.join("\n")
    }

    fn hash(text: &str) -> String {
        let (mut h1, mut h2) = (0x811c9dc5u32, 0x9747b28cu32);
        for &b in text.as_bytes() {
            h1 = (h1 ^ u32::from(b)).wrapping_mul(16777619);
            h2 = (h2 ^ u32::from(b)).wrapping_mul(0x5bd1e995);
            h2 ^= h2 >> 13;
        }
        format!("{h1:08x}{h2:08x}")
    }

    fn apply_text(result: Option<String>) -> String {
        result.unwrap_or_else(|| "FALSE".to_string())
    }

    /// The Rust twin of `lanes/f10/diff_fuzz.mjs`: one line per case, the same hashes.
    fn fuzz_lines(cases: usize) -> (Vec<String>, String) {
        let mut r = Rng(0x2545f491);
        let mut lines = Vec::new();
        let mut all = Vec::new();
        for i in 0..cases {
            let old = gen_text(&mut r);
            let next = if r.below(5) == 0 {
                gen_text(&mut r)
            } else {
                mutate(&mut r, &old)
            };
            let ctx = [0usize, 1, 3, 4][r.below(4)];
            let damaged = mutate(&mut r, &old);
            let mut opts = DiffOptions::default();
            match i % 7 {
                1 => opts.ignore_whitespace = true,
                2 => opts.ignore_case = true,
                3 => opts.ignore_newline_at_eof = true,
                4 => opts.strip_trailing_cr = true,
                5 => opts.newline_is_token = true,
                6 => opts.one_change_per_token = true,
                _ => {}
            }
            let mut cats: Vec<(&str, String)> = Vec::new();
            let l = diff_lines_with(&old, &next, &opts).map(|c| enc_changes(&c));
            cats.push(("L", hash(&l.unwrap_or_else(|| "ABORT".into()))));
            cats.push(("T", hash(&enc_changes(&diff_trimmed_lines(&old, &next)))));
            let word_opts = DiffOptions {
                ignore_case: i % 5 == 0,
                ..DiffOptions::default()
            };
            let w = diff_words_with(&old, &next, &word_opts).map(|c| enc_changes(&c));
            cats.push(("W", hash(&w.unwrap_or_else(|| "ABORT".into()))));
            cats.push(("S", hash(&enc_changes(&diff_words_with_space(&old, &next)))));
            let short = old.encode_utf16().count() <= 80 && next.encode_utf16().count() <= 80;
            cats.push((
                "C",
                if short {
                    hash(&enc_changes(&diff_chars(&old, &next)))
                } else {
                    "-".to_string()
                },
            ));
            let options = PatchOptions {
                context: ctx,
                old_header: Some("h1".into()),
                new_header: Some("h2".into()),
                ..PatchOptions::default()
            };
            let patch_text =
                create_two_files_patch_with("a/f", "b/f", &old, &next, &options, &INCLUDE_HEADERS)
                    .unwrap_or_default();
            cats.push(("P", hash(&patch_text)));
            let sp = structured_patch("f", "f", &old, &next, ctx);
            let exact = ApplyOptions {
                fuzz_factor: 0,
                auto_convert_line_endings: false,
            };
            let fuzz2 = ApplyOptions {
                fuzz_factor: 2,
                auto_convert_line_endings: true,
            };
            let fuzz1 = ApplyOptions {
                fuzz_factor: 1,
                auto_convert_line_endings: false,
            };
            let applied = [
                apply_text(apply_patch_with(&old, &sp, &exact)),
                apply_text(apply_patch_with(&damaged, &sp, &exact)),
                apply_text(apply_patch_with(&damaged, &sp, &ApplyOptions::default())),
                apply_text(apply_patch_with(&damaged, &sp, &fuzz2)),
                apply_text(apply_patch_with(&old, &sp, &fuzz1)),
            ]
            .join("\u{1}");
            cats.push(("A", hash(&applied)));
            let reformatted =
                match parse_patch(&patch_text).and_then(|p| format_patches(&p, &INCLUDE_HEADERS)) {
                    Ok(text) => text,
                    Err(e) => format!("THROW:{e}"),
                };
            cats.push(("R", hash(&reformatted)));
            lines.push(format!(
                "{i} {}",
                cats.iter()
                    .map(|(k, v)| format!("{k}:{v}"))
                    .collect::<Vec<_>>()
                    .join(" ")
            ));
            all.push(cats.iter().map(|(_, v)| v.as_str()).collect::<String>());
        }
        let digest = hash(&all.join("\n"));
        (lines, digest)
    }

    /// 3000 generated cases through every diff flavour, patch formatting, five `applyPatch`
    /// variants and a parse round trip, compared with the digest of the real jsdiff 9.0.0 output
    /// (`./x js lanes/f10/diff_fuzz.mjs 3000`, last line). On a mismatch, run that script and
    /// this generator side by side: the first differing per-case line names the category.
    #[test]
    fn matches_jsdiff_on_generated_cases() {
        let (lines, digest) = fuzz_lines(3000);
        assert_eq!(lines.len(), 3000);
        assert_eq!(
            lines[0],
            "0 L:12257a43c76ecb4d T:12257a43c76ecb4d W:48d6c367708f84ac S:f156cb746b84defe C:fc8e2cde68aeb635 P:770d77444785ec80 A:04be85f04dfaf065 R:770d77444785ec80"
        );
        assert_eq!(digest, "04fff37add55730f");
    }

    fn hunk(
        old_start: usize,
        old_lines: usize,
        new_start: usize,
        new_lines: usize,
        body: &[&str],
    ) -> Hunk {
        Hunk {
            old_start,
            old_lines,
            new_start,
            new_lines,
            lines: body.iter().map(|l| (*l).to_string()).collect(),
        }
    }

    #[test]
    fn line_diff_keeps_line_terminators_and_marks_missing_final_newline() {
        assert_eq!(
            enc_changes(&diff_lines("a\nb\nc\n", "a\nx\nc\n")),
            "=1[a\n],-1[b\n],+1[x\n],=1[c\n]"
        );
        assert_eq!(
            enc_changes(&diff_lines("a\nb", "a\nb\n")),
            "=1[a\n],-1[b],+1[b\n]"
        );
        assert_eq!(
            enc_changes(&diff_lines("a\r\nb\r\n", "a\nb\n")),
            "-2[a\r\nb\r\n],+2[a\nb\n]"
        );
        assert_eq!(
            enc_changes(&diff_lines("a\rb", "a\rc")),
            "-1[a\rb],+1[a\rc]"
        );
        assert!(diff_lines("", "").is_empty());
    }

    #[test]
    fn word_and_char_diffs_match_jsdiff() {
        assert_eq!(
            enc_changes(&diff_words("The quick brown fox", "The slow brown  dog")),
            "=1[The ],-1[quick],+1[slow],=1[ brown ],-1[fox],+1[ dog]"
        );
        assert_eq!(enc_changes(&diff_words("a  b\tc", "a b c")), "=3[a b c]");
        assert_eq!(
            enc_changes(&diff_words("foo\nbar baz", "foo baz")),
            "=1[foo],-1[\nbar],=1[ baz]"
        );
        assert_eq!(
            enc_changes(&diff_chars("abcde", "abXde")),
            "=2[ab],-1[c],+1[X],=2[de]"
        );
        assert_eq!(
            enc_changes(&diff_chars("a\u{1F600}b", "a\u{1F601}b")),
            "=1[a],-1[\u{1F600}],+1[\u{1F601}],=1[b]"
        );
    }

    #[test]
    fn structured_patch_matches_jsdiff_hunk_headers_and_eof_markers() {
        let patch = structured_patch("f", "f", "", "x\ny\n", 3);
        assert_eq!(patch.hunks, vec![hunk(1, 0, 1, 2, &["+x", "+y"])]);
        assert_eq!(patch.old_file_name.as_deref(), Some("f"));
        assert_eq!(patch.old_header, None);
        assert_eq!(
            structured_patch("f", "f", "x\ny\n", "", 3).hunks,
            vec![hunk(1, 2, 1, 0, &["-x", "-y"])]
        );
        assert_eq!(
            structured_patch("f", "f", "a\nb", "a\nb\n", 3).hunks,
            vec![hunk(1, 2, 1, 2, &[" a", "-b", NO_NEWLINE_MARKER, "+b"])]
        );
        assert_eq!(
            structured_patch("f", "f", "a\nb\n", "a\nb", 3).hunks,
            vec![hunk(1, 2, 1, 2, &[" a", "-b", "+b", NO_NEWLINE_MARKER])]
        );
        assert_eq!(
            structured_patch("f", "f", "a\nb", "a\nc", 3).hunks,
            vec![hunk(
                1,
                2,
                1,
                2,
                &[" a", "-b", NO_NEWLINE_MARKER, "+c", NO_NEWLINE_MARKER]
            )]
        );
        assert!(
            structured_patch("f", "f", "same\n", "same\n", 3)
                .hunks
                .is_empty()
        );
    }

    #[test]
    fn two_files_patch_splits_distant_changes_into_hunks() {
        let old = "1\n2\n3\n4\n5\n6\n7\n8\n9\n10\n11\n12\n";
        let new = "1\n2\n3\nX\n5\n6\n7\n8\n9\n10\n11\nY\n";
        let options = PatchOptions {
            context: 2,
            old_header: Some("h1".into()),
            new_header: Some("h2".into()),
            ..PatchOptions::default()
        };
        let text = create_two_files_patch_with("a/f", "b/f", old, new, &options, &INCLUDE_HEADERS);
        assert_eq!(
            text.as_deref(),
            Some(
                "===================================================================\n--- a/f\th1\n+++ b/f\th2\n@@ -2,5 +2,5 @@\n 2\n 3\n-4\n+X\n 5\n 6\n@@ -10,3 +10,3 @@\n 10\n 11\n-12\n+Y\n"
            )
        );
        assert_eq!(
            create_patch("f.txt", "one\ntwo\n", "one\n2\n", 1),
            "Index: f.txt\n===================================================================\n--- f.txt\n+++ f.txt\n@@ -1,2 +1,2 @@\n one\n-two\n+2\n"
        );
        assert_eq!(
            create_patch("f.txt", "same\n", "same\n", 4),
            "Index: f.txt\n===================================================================\n--- f.txt\n+++ f.txt\n"
        );
    }

    #[test]
    fn apply_patch_fits_hunks_exactly_as_zcodium_calls_it() {
        let patch = structured_patch("f", "f", "a\nb\nc\n", "a\nx\nc\n", 3);
        assert_eq!(
            apply_patch("a\nb\nc\n", &patch).as_deref(),
            Some("a\nx\nc\n")
        );
        assert_eq!(apply_patch("a\nZ\nc\n", &patch), None);
        let shifted =
            parse_patch("--- a\n+++ b\n@@ -2,2 +2,2 @@\n b\n-c\n+C\n").unwrap_or_default();
        assert_eq!(
            apply_patch("x\ny\na\nb\nc\nd\ne\n", &shifted[0]).as_deref(),
            Some("x\ny\na\nb\nC\nd\ne\n")
        );
        let empty = Patch {
            old_file_name: Some("a".into()),
            new_file_name: Some("b".into()),
            ..Patch::default()
        };
        assert_eq!(apply_patch("keep\n", &empty).as_deref(), Some("keep\n"));
        let past_end = Patch {
            hunks: vec![hunk(6, 0, 6, 1, &["+z"])],
            ..Patch::default()
        };
        assert_eq!(
            apply_patch("a\nb\n", &past_end).as_deref(),
            Some("a\nb\n\n\n\nz")
        );
    }

    #[test]
    fn line_ending_conversion_follows_the_option() {
        let patch =
            parse_patch("--- a\n+++ b\n@@ -1,3 +1,3 @@\n a\n-b\n+B\n c\n").unwrap_or_default();
        let crlf = "a\r\nb\r\nc\r\n";
        assert_eq!(
            apply_patch_with(crlf, &patch[0], &ApplyOptions::default()).as_deref(),
            Some("a\r\nB\r\nc\r\n")
        );
        assert_eq!(apply_patch(crlf, &patch[0]), None);
    }

    #[test]
    fn fuzz_factor_tolerates_changed_context_but_not_next_to_the_change() {
        // Vectors observed with jsdiff 9.0.0 (lanes/f10/diff_apply_probe.mjs).
        let patch = structured_patch(
            "f",
            "f",
            "1\n2\n3\n4\n5\n6\n7\n",
            "1\n2\n3\nX\n5\n6\n7\n",
            3,
        );
        let with_fuzz = |fuzz_factor: usize, source: &str| {
            let options = ApplyOptions {
                fuzz_factor,
                auto_convert_line_endings: false,
            };
            apply_patch_with(source, &patch, &options)
        };
        assert_eq!(with_fuzz(0, "Q\n2\n3\n4\n5\n6\n7\n"), None);
        assert_eq!(
            with_fuzz(1, "Q\n2\n3\n4\n5\n6\n7\n").as_deref(),
            Some("Q\n2\n3\nX\n5\n6\n7\n")
        );
        assert_eq!(
            with_fuzz(2, "Q\n2\n3\n4\n5\n6\n7\n").as_deref(),
            Some("Q\n2\n3\nX\n5\n6\n7\n")
        );
        for source in [
            "1\n2\nQ\n4\n5\n6\n7\n",
            "1\n2\n3\n4\nQ\n6\n7\n",
            "1\n2\n3\nQ\n5\n6\n7\n",
        ] {
            for fuzz in 0..=2 {
                assert_eq!(with_fuzz(fuzz, source), None, "{source:?} fuzz {fuzz}");
            }
        }
        let extra = "1\n2\nextra\n3\n4\n5\n6\n7\n";
        assert_eq!(with_fuzz(0, extra), None);
        assert_eq!(
            with_fuzz(1, extra).as_deref(),
            Some("1\n2\nextra\n3\nX\n5\n6\n7\n")
        );
    }

    fn patch_json(patch: &Patch) -> serde_json::Value {
        use serde_json::{Map, Value, json};
        let mut map = Map::new();
        map.insert(
            "hunks".into(),
            Value::Array(
                patch
                    .hunks
                    .iter()
                    .map(|h| {
                        json!({"oldStart": h.old_start, "oldLines": h.old_lines,
                               "newStart": h.new_start, "newLines": h.new_lines, "lines": h.lines})
                    })
                    .collect(),
            ),
        );
        let strings = [
            ("index", &patch.index),
            ("oldFileName", &patch.old_file_name),
            ("newFileName", &patch.new_file_name),
            ("oldHeader", &patch.old_header),
            ("newHeader", &patch.new_header),
            ("oldMode", &patch.old_mode),
            ("newMode", &patch.new_mode),
        ];
        for (key, value) in strings {
            if let Some(text) = value {
                map.insert(key.into(), json!(text));
            }
        }
        let flags = [
            ("isGit", patch.is_git),
            ("isRename", patch.is_rename),
            ("isCopy", patch.is_copy),
            ("isCreate", patch.is_create),
            ("isDelete", patch.is_delete),
            ("isBinary", patch.is_binary),
        ];
        for (key, set) in flags {
            if set {
                map.insert(key.into(), json!(true));
            }
        }
        Value::Object(map)
    }

    fn parsed_json(text: &str) -> serde_json::Value {
        let patches = parse_patch(text).unwrap_or_default();
        serde_json::Value::Array(patches.iter().map(patch_json).collect())
    }

    fn json_of(text: &str) -> serde_json::Value {
        serde_json::from_str(text).unwrap_or_default()
    }

    #[test]
    fn parse_patch_understands_the_git_dialect() {
        let rename = "diff --git a/old name.txt b/new name.txt\nsimilarity index 90%\nrename from old name.txt\nrename to new name.txt\nindex 123..456 100644\n--- a/old name.txt\n+++ b/new name.txt\n@@ -1,2 +1,2 @@\n keep\n-old\n+new\n";
        assert_eq!(
            parsed_json(rename),
            json_of(
                r#"[{"hunks":[{"oldStart":1,"oldLines":2,"newStart":1,"newLines":2,"lines":[" keep","-old","+new"]}],"isGit":true,"oldFileName":"a/old name.txt","newFileName":"b/new name.txt","isRename":true,"oldHeader":"","newHeader":""}]"#
            )
        );
        let create = "diff --git a/n.txt b/n.txt\nnew file mode 100644\nindex 0000000..e69de29\n--- /dev/null\n+++ b/n.txt\n@@ -0,0 +1,2 @@\n+x\n+y\n";
        assert_eq!(
            parsed_json(create),
            json_of(
                r#"[{"hunks":[{"oldStart":1,"oldLines":0,"newStart":1,"newLines":2,"lines":["+x","+y"]}],"isGit":true,"oldFileName":"/dev/null","newFileName":"b/n.txt","isCreate":true,"newMode":"100644","oldHeader":"","newHeader":""}]"#
            )
        );
        let quoted = "diff --git \"a/caf\\303\\251.txt\" \"b/caf\\303\\251.txt\"\nindex 1..2 100644\nBinary files \"a/caf\\303\\251.txt\" and \"b/caf\\303\\251.txt\" differ\n";
        assert_eq!(
            parsed_json(quoted),
            json_of(
                "[{\"hunks\":[],\"isGit\":true,\"oldFileName\":\"a/caf\u{e9}.txt\",\"newFileName\":\"b/caf\u{e9}.txt\",\"isBinary\":true}]"
            )
        );
        let mode = "diff --git a/run.sh b/run.sh\nold mode 100644\nnew mode 100755\n";
        assert_eq!(
            parsed_json(mode),
            json_of(
                r#"[{"hunks":[],"isGit":true,"oldFileName":"a/run.sh","newFileName":"b/run.sh","oldMode":"100644","newMode":"100755"}]"#
            )
        );
        let delete = "diff --git a/gone.txt b/gone.txt\ndeleted file mode 100644\nindex e69de29..0000000\n--- a/gone.txt\n+++ /dev/null\n@@ -1 +0,0 @@\n-bye\n";
        assert_eq!(
            parsed_json(delete),
            json_of(
                r#"[{"hunks":[{"oldStart":1,"oldLines":1,"newStart":1,"newLines":0,"lines":["-bye"]}],"isGit":true,"oldFileName":"a/gone.txt","newFileName":"/dev/null","isDelete":true,"oldMode":"100644","oldHeader":"","newHeader":""}]"#
            )
        );
    }

    #[test]
    fn parse_patch_handles_several_files_and_loose_text() {
        let two = "Index: one.txt\n===================================================================\n--- one.txt\t2020-01-01\n+++ one.txt\t2020-01-02\n@@ -1,3 +1,3 @@\n a\n-b\n+B\n c\nIndex: two.txt\n===================================================================\n--- two.txt\n+++ two.txt\n@@ -1 +1,2 @@\n-x\n+x\n+y\n\\ No newline at end of file\n";
        assert_eq!(
            parsed_json(two),
            json_of(
                r#"[{"hunks":[{"oldStart":1,"oldLines":3,"newStart":1,"newLines":3,"lines":[" a","-b","+B"," c"]}],"index":"one.txt","oldFileName":"one.txt","oldHeader":"2020-01-01","newFileName":"one.txt","newHeader":"2020-01-02"},{"hunks":[{"oldStart":1,"oldLines":1,"newStart":1,"newLines":2,"lines":["-x","+x","+y","\\ No newline at end of file"]}],"index":"two.txt","oldFileName":"two.txt","oldHeader":"","newFileName":"two.txt","newHeader":""}]"#
            )
        );
        assert_eq!(
            parsed_json("@@ -1,2 +1,2 @@\n a\n-b\n+c\n"),
            json_of(
                r#"[{"hunks":[{"oldStart":1,"oldLines":2,"newStart":1,"newLines":2,"lines":[" a","-b","+c"]}]}]"#
            )
        );
        let hg = "diff -r 9117c6561b0b -r 273ce12ad8f1 .hgignore\n--- a/.hgignore\n+++ b/.hgignore\n@@ -1 +1 @@\n-x\n+y\n";
        assert_eq!(
            parsed_json(hg),
            json_of(
                r#"[{"hunks":[{"oldStart":1,"oldLines":1,"newStart":1,"newLines":1,"lines":["-x","+y"]}],"index":".hgignore","oldFileName":"a/.hgignore","oldHeader":"","newFileName":"b/.hgignore","newHeader":""}]"#
            )
        );
        let junk =
            "Only in dir: file\n--- a\n+++ b\n@@ -1 +1 @@\n-x\n+y\nsome prose after the hunk\n";
        assert_eq!(
            parsed_json(junk),
            json_of(
                r#"[{"hunks":[{"oldStart":1,"oldLines":1,"newStart":1,"newLines":1,"lines":["-x","+y"]}],"oldFileName":"a","oldHeader":"","newFileName":"b","newHeader":""}]"#
            )
        );
        assert_eq!(
            parsed_json("--- a\n+++ b\n@@ -1,3 +1,3 @@\n a\n\n-c\n+d\n"),
            json_of(
                r#"[{"hunks":[{"oldStart":1,"oldLines":3,"newStart":1,"newLines":3,"lines":[" a","","-c","+d"]}],"oldFileName":"a","oldHeader":"","newFileName":"b","newHeader":""}]"#
            )
        );
        assert_eq!(
            parsed_json("--- a\\\\b\t(old)\n+++ \"c\\td\"\t(new)\n@@ -1 +1 @@\n-x\n+y\n"),
            json_of(
                r#"[{"hunks":[{"oldStart":1,"oldLines":1,"newStart":1,"newLines":1,"lines":["-x","+y"]}],"oldFileName":"a\\b","oldHeader":"(old)","newFileName":"c\td","newHeader":"(new)"}]"#
            )
        );
        assert_eq!(parsed_json(""), json_of(r#"[{"hunks":[]}]"#));
    }

    #[test]
    fn parse_patch_reports_jsdiff_errors() {
        let message = |text: &str| parse_patch(text).err().map(|e| e.0).unwrap_or_default();
        assert_eq!(
            message("--- a\n@@ -1 +1 @@\n-x\n+y\n"),
            "Missing \"+++ ...\" file header for a"
        );
        assert_eq!(
            message("--- a\n+++ b\n@@ -1,3 +1,3 @@\n a\n-b\n+c\n"),
            "Hunk at line 3 contained invalid line "
        );
        assert_eq!(
            message("--- a\n+++ b\n@@ -1 +1 @@\n-x\n+y\n+z\n"),
            "Hunk at line 3 has more lines than expected (expected 1 old lines and 1 new lines)"
        );
        assert_eq!(
            message("--- a\n+++ b\n@@ -1,2 +1,2 @@\n a\n?b\n"),
            "Hunk at line 3 contained invalid line ?b"
        );
    }

    #[test]
    fn format_patch_quotes_names_and_writes_git_headers() {
        let quoted = Patch {
            old_file_name: Some("a b\t\"\u{e9}\"\\".into()),
            new_file_name: Some("plain".into()),
            old_header: Some("H".into()),
            ..Patch::default()
        };
        assert_eq!(
            format_patch(&quoted, &INCLUDE_HEADERS).as_deref(),
            Ok(
                "===================================================================\n--- \"a b\\t\\\"\\303\\251\\\"\\\\\"\tH\n+++ plain\n"
            )
        );
        let create = Patch {
            is_git: true,
            is_create: true,
            old_file_name: Some("/dev/null".into()),
            new_file_name: Some("b/new.txt".into()),
            hunks: vec![hunk(1, 0, 1, 1, &["+z"])],
            ..Patch::default()
        };
        assert_eq!(
            format_patch(&create, &INCLUDE_HEADERS).as_deref(),
            Ok(
                "diff --git a/new.txt b/new.txt\nnew file mode 100644\n--- /dev/null\n+++ b/new.txt\n@@ -0,0 +1,1 @@\n+z\n"
            )
        );
        let delete = Patch {
            is_git: true,
            is_delete: true,
            old_file_name: Some("a/old.txt".into()),
            new_file_name: Some("/dev/null".into()),
            old_mode: Some("100755".into()),
            ..Patch::default()
        };
        assert_eq!(
            format_patch(&delete, &INCLUDE_HEADERS).as_deref(),
            Ok("diff --git a/old.txt b/old.txt\ndeleted file mode 100755\n")
        );
        let copy = Patch {
            is_git: true,
            is_copy: true,
            old_file_name: Some("a/s.txt".into()),
            new_file_name: Some("b/t.txt".into()),
            ..Patch::default()
        };
        assert_eq!(
            format_patch(&copy, &INCLUDE_HEADERS).as_deref(),
            Ok("diff --git a/s.txt b/t.txt\ncopy from s.txt\ncopy to t.txt\n")
        );
        let unnamed = Patch {
            is_git: true,
            ..Patch::default()
        };
        assert_eq!(
            format_patch(&unnamed, &INCLUDE_HEADERS),
            Err(PatchError(
                "oldFileName must be specified for Git patches".into()
            ))
        );
        let pair = [
            Patch {
                old_file_name: Some("a".into()),
                new_file_name: Some("a".into()),
                ..Patch::default()
            },
            Patch {
                old_file_name: Some("b".into()),
                new_file_name: Some("b".into()),
                ..Patch::default()
            },
        ];
        assert!(format_patches(&pair, &OMIT_HEADERS).is_err());
    }

    #[test]
    fn rename_and_parse_round_trip_through_format() {
        let rename = "diff --git a/old name.txt b/new name.txt\nsimilarity index 90%\nrename from old name.txt\nrename to new name.txt\nindex 123..456 100644\n--- a/old name.txt\n+++ b/new name.txt\n@@ -1,2 +1,2 @@\n keep\n-old\n+new\n";
        let patches = parse_patch(rename).unwrap_or_default();
        assert_eq!(
            format_patches(&patches, &INCLUDE_HEADERS).as_deref(),
            Ok(
                "diff --git a/old name.txt b/new name.txt\nrename from old name.txt\nrename to new name.txt\n--- a/old name.txt\n+++ b/new name.txt\n@@ -1,2 +1,2 @@\n keep\n-old\n+new\n"
            )
        );
    }

    #[test]
    fn a_cancelled_diff_returns_none_and_a_large_one_is_fast() {
        let token = CancelToken::new();
        token.cancel(zc_rt::CancelReason::User);
        let opts = DiffOptions {
            cancel: Some(token),
            ..DiffOptions::default()
        };
        assert!(diff_lines_with("a\nb\n", "a\nc\n", &opts).is_none());
        let limited = DiffOptions {
            max_edit_length: Some(1),
            ..DiffOptions::default()
        };
        assert!(diff_lines_with("a\nb\nc\n", "x\ny\nz\n", &limited).is_none());
        let old: String = (0..20000).map(|i| format!("line {i}\n")).collect();
        let new: String = (0..20000)
            .map(|i| {
                if i % 997 == 0 {
                    format!("edit {i}\n")
                } else {
                    format!("line {i}\n")
                }
            })
            .collect();
        let started = std::time::Instant::now();
        let patch = structured_patch("f", "f", &old, &new, 3);
        assert_eq!(patch.hunks.len(), 21);
        assert!(started.elapsed() < std::time::Duration::from_secs(5));
    }
}
