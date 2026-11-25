//! Gitignore rule sets, a port of the `ignore` npm package (5.3.2) as `workspaceFileIgnore.ts`
//! uses it (`ignore().add(text).ignores(path)`).
//!
//! The package turns every pattern line into one regular expression with a fixed chain of
//! sixteen string replacements. This module ports that chain step by step (the replacement
//! functions below are numbered like the entries of the package's `REPLACERS` array), so quirks
//! of the package are quirks here too, and then matches paths with [`zc_regex::js_regex::JsRegex`]
//! (flag `i` by default, like the package). The `(?=$|\/$)` lookahead the package puts at the end
//! of a rule is written as a consuming `(?:$|\/$)`: it is always the last element, so a boolean
//! `test` cannot tell the difference.
//!
//! Besides the package behaviour ([`Ignore`]), [`IgnoreSet`] adds what the package leaves to its
//! caller: rule files in nested directories, deeper files overriding shallower ones, as git does.
//!
//! Deviations: `ignores` returns `false` for the paths the package rejects with an exception (use
//! [`Ignore::try_ignores`] for the exception as a [`IgnoreError`]); a pattern whose regular
//! expression cannot be built is an [`IgnoreError::Regex`] returned by `add`.

use std::collections::HashMap;
use std::fmt;
use std::sync::{Arc, Mutex};

use zc_regex::js_regex::{JsRegex, RegexError};

/// Options of [`Ignore::with_options`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct IgnoreOptions {
    /// Match case-insensitively (`ignorecase`, default true like the package).
    pub ignore_case: bool,
    /// Do not reject `./a`, `../a` and `/a` (`allowRelativePaths`, default false).
    pub allow_relative_paths: bool,
}

impl Default for IgnoreOptions {
    fn default() -> Self {
        IgnoreOptions {
            ignore_case: true,
            allow_relative_paths: false,
        }
    }
}

/// Why a rule could not be added or a path could not be tested.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum IgnoreError {
    /// The path is empty (the package throws a `TypeError`).
    EmptyPath,
    /// The path is not relative, like `/a`, `./a`, `../a` or `..` (the package throws a
    /// `RangeError`). Holds the path.
    NotRelative(String),
    /// The regular expression built for a pattern line is invalid or unsupported.
    Regex {
        /// The pattern line.
        pattern: String,
        /// The regex error.
        error: RegexError,
    },
}

impl fmt::Display for IgnoreError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            IgnoreError::EmptyPath => f.write_str("path must not be empty"),
            IgnoreError::NotRelative(path) => write!(
                f,
                "path should be a `path.relative()`d string, but got \"{path}\""
            ),
            IgnoreError::Regex { pattern, error } => {
                write!(f, "cannot compile the ignore pattern {pattern:?}: {error}")
            }
        }
    }
}

impl std::error::Error for IgnoreError {}

/// The two flags of a rule evaluation (`test()` of the package).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct TestResult {
    /// A rule ignores the path (and no later rule re-includes it).
    pub ignored: bool,
    /// A negated rule re-includes the path.
    pub unignored: bool,
}

/// What a rule looks like to a caller.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RuleInfo {
    /// The pattern line as given (including a leading `!`).
    pub origin: String,
    /// True for a rule starting with `!`.
    pub negative: bool,
    /// The JavaScript regular expression source built for the pattern.
    pub source: String,
}

#[derive(Debug)]
struct Rule {
    origin: String,
    negative: bool,
    source: String,
    regex: JsRegex,
}

/// A set of gitignore rules (`ignore()` of the package).
pub struct Ignore {
    rules: Vec<Arc<Rule>>,
    options: IgnoreOptions,
    ignore_cache: Mutex<HashMap<String, TestResult>>,
    test_cache: Mutex<HashMap<String, TestResult>>,
}

impl fmt::Debug for Ignore {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Ignore")
            .field("rules", &self.rules.len())
            .field("options", &self.options)
            .finish()
    }
}

impl Default for Ignore {
    fn default() -> Self {
        Ignore::new()
    }
}

// ---------------------------------------------------------------------------------------------
// The pattern to regular expression chain
// ---------------------------------------------------------------------------------------------

/// JavaScript's `\s`.
fn is_js_space(c: char) -> bool {
    matches!(
        c,
        '\t' | '\n' | '\u{b}' | '\u{c}' | '\r' | ' ' | '\u{a0}' | '\u{1680}' | '\u{2000}'
            ..='\u{200a}'
                | '\u{2028}'
                | '\u{2029}'
                | '\u{202f}'
                | '\u{205f}'
                | '\u{3000}'
                | '\u{feff}'
    )
}

/// Characters JavaScript's `.` does not match.
fn is_line_terminator(c: char) -> bool {
    matches!(c, '\n' | '\r' | '\u{2028}' | '\u{2029}')
}

/// Replacer 0: a leading byte order mark goes.
fn replacer_bom(text: &str) -> String {
    text.strip_prefix('\u{feff}').unwrap_or(text).to_string()
}

/// Replacer 1: trailing spaces are ignored unless quoted with a backslash. `a\ ` keeps one
/// space; `a\\ ` loses it.
fn replacer_trailing_spaces(text: &str) -> String {
    let chars: Vec<char> = text.chars().collect();
    let mut start = chars.len();
    while start > 0 && is_js_space(chars[start - 1]) {
        start -= 1;
    }
    if start == chars.len() {
        return text.to_string();
    }
    let mut backslashes = 0;
    while start - backslashes > 0 && chars[start - backslashes - 1] == '\\' {
        backslashes += 1;
    }
    let mut out: String = chars[..start - backslashes].iter().collect();
    out.push_str(&"\\".repeat(backslashes - backslashes % 2));
    if backslashes % 2 == 1 {
        out.push(' ');
    }
    out
}

/// Replacer 2: `\ ` (backslash, whitespace) becomes a plain space.
fn replacer_escaped_spaces(text: &str) -> String {
    let chars: Vec<char> = text.chars().collect();
    let mut out = String::with_capacity(text.len());
    let mut i = 0;
    while i < chars.len() {
        if chars[i] == '\\' {
            let mut end = i;
            while end < chars.len() && chars[end] == '\\' {
                end += 1;
            }
            if end < chars.len() && is_js_space(chars[end]) {
                let run = end - i;
                out.push_str(&"\\".repeat(run - run % 2));
                out.push(' ');
                i = end + 1;
                continue;
            }
            out.extend(&chars[i..end]);
            i = end;
            continue;
        }
        out.push(chars[i]);
        i += 1;
    }
    out
}

/// Replacer 3: characters that are special in a regular expression are escaped.
fn replacer_escape_metacharacters(text: &str) -> String {
    let mut out = String::with_capacity(text.len() * 2);
    for c in text.chars() {
        if matches!(
            c,
            '\\' | '$' | '.' | '|' | '*' | '+' | '(' | ')' | '{' | '^'
        ) {
            out.push('\\');
        }
        out.push(c);
    }
    out
}

/// Replacer 4: `?` matches one character that is not a slash.
fn replacer_question_mark(text: &str) -> String {
    text.replace('?', "[^/]")
}

/// Replacer 5: a leading slash anchors the pattern.
fn replacer_leading_slash(text: &str) -> String {
    match text.strip_prefix('/') {
        Some(rest) => format!("^{rest}"),
        None => text.to_string(),
    }
}

/// Replacer 6: every slash is escaped.
fn replacer_slash(text: &str) -> String {
    text.replace('/', "\\/")
}

/// Replacer 7: a leading `**/` matches in all directories.
fn replacer_leading_globstar(text: &str) -> String {
    let carets = text.chars().take_while(|&c| c == '^').count();
    let rest = &text[carets..];
    match rest.strip_prefix("\\*\\*\\/") {
        Some(tail) => format!("^(?:.*\\/)?{tail}"),
        None => text.to_string(),
    }
}

/// Replacer 8: unanchored patterns match at any depth; anchored ones at the start. `original` is
/// the pattern before replacement (the package binds `this` to it).
fn replacer_start(text: &str, original: &str) -> String {
    match text.chars().next() {
        Some('^') | None => text.to_string(),
        Some(_) => {
            let chars: Vec<char> = original.chars().collect();
            let has_inner_slash = chars
                .iter()
                .enumerate()
                .any(|(i, &c)| c == '/' && i + 1 < chars.len());
            let prefix = if has_inner_slash { "^" } else { "(?:^|\\/)" };
            format!("{prefix}{text}")
        }
    }
}

/// Replacer 9: `/**` followed by a slash or the end matches zero or more directories.
fn replacer_two_globstars(text: &str) -> String {
    const TOKEN: [char; 6] = ['\\', '/', '\\', '*', '\\', '*'];
    let chars: Vec<char> = text.chars().collect();
    let mut out = String::with_capacity(text.len());
    let mut i = 0;
    while i < chars.len() {
        let token_here = chars[i..].starts_with(&TOKEN);
        let rest = &chars[(i + 6).min(chars.len())..];
        if token_here && (rest.is_empty() || rest.starts_with(&['\\', '/'])) {
            out.push_str(if rest.is_empty() {
                "\\/.+"
            } else {
                "(?:\\/[^\\/]+)*"
            });
            i += 6;
        } else {
            out.push(chars[i]);
            i += 1;
        }
    }
    out
}

/// Replacer 10: `*` between other characters matches anything but a slash; consecutive stars
/// collapse into one.
fn replacer_intermediate_wildcards(text: &str) -> String {
    let chars: Vec<char> = text.chars().collect();
    let n = chars.len();
    let pairs_at = |from: usize| {
        let mut pairs = 0;
        while from + 2 * pairs + 1 < n
            && chars[from + 2 * pairs] == '\\'
            && chars[from + 2 * pairs + 1] == '*'
        {
            pairs += 1;
        }
        pairs
    };
    // The lookahead `(?=.+)` after the pairs; fewer pairs are tried when it fails.
    let usable_pairs = |from: usize, pairs: usize| {
        let after = from + 2 * pairs;
        if pairs >= 1 && after < n && !is_line_terminator(chars[after]) {
            pairs
        } else if pairs >= 2 {
            pairs - 1
        } else {
            0
        }
    };
    let mut out = String::with_capacity(text.len());
    let mut i = 0;
    while i < n {
        let mut matched = None;
        if i == 0 {
            let pairs = usable_pairs(0, pairs_at(0));
            if pairs > 0 {
                matched = Some((0, 2 * pairs));
            }
        }
        if matched.is_none() {
            let mut j = i;
            while j < n && chars[j] != '\\' {
                j += 1;
            }
            if j > i {
                let pairs = usable_pairs(j, pairs_at(j));
                if pairs > 0 {
                    matched = Some((j, j + 2 * pairs));
                }
            }
        }
        match matched {
            Some((prefix_end, end)) => {
                out.extend(&chars[i..prefix_end]);
                out.push_str("[^\\/]*");
                i = end;
            }
            None => {
                out.push(chars[i]);
                i += 1;
            }
        }
    }
    out
}

/// Replacer 11: three backslashes before a metacharacter are one escape.
fn replacer_unescape_metacharacters(text: &str) -> String {
    let chars: Vec<char> = text.chars().collect();
    let mut out = String::with_capacity(text.len());
    let mut i = 0;
    while i < chars.len() {
        if chars[i..].starts_with(&['\\', '\\', '\\'])
            && matches!(
                chars.get(i + 3),
                Some('$' | '.' | '|' | '*' | '+' | '(' | ')' | '{' | '^')
            )
        {
            out.push('\\');
            i += 3;
        } else {
            out.push(chars[i]);
            i += 1;
        }
    }
    out
}

/// Replacer 12: two backslashes are one.
fn replacer_double_backslash(text: &str) -> String {
    text.replace("\\\\", "\\")
}

/// Drops the odd backslash of a run.
fn clean_range_backslash(slashes: &str) -> &str {
    let len = slashes.len();
    &slashes[..len - len % 2]
}

/// Removes the ranges `x-y` with `x > y` (a JavaScript syntax error, fine for gitignore).
fn sanitize_range(range: &str) -> String {
    let chars: Vec<char> = range.chars().collect();
    let in_set = |c: char| ('\u{30}'..='\u{7a}').contains(&c);
    let mut out = String::with_capacity(range.len());
    let mut i = 0;
    while i < chars.len() {
        if i + 2 < chars.len() && in_set(chars[i]) && chars[i + 1] == '-' && in_set(chars[i + 2]) {
            if chars[i] <= chars[i + 2] {
                out.extend(&chars[i..i + 3]);
            }
            i += 3;
        } else {
            out.push(chars[i]);
            i += 1;
        }
    }
    out
}

/// Replacer 13: character classes. An escaped bracket stays literal, a well-formed `[...]` is a
/// class (with its ranges sanitised), anything else becomes the empty class `[]`.
fn replacer_ranges(text: &str) -> String {
    let chars: Vec<char> = text.chars().collect();
    let n = chars.len();
    let mut out = String::with_capacity(text.len());
    let mut i = 0;
    while i < n {
        let (lead_escape, bracket) = if chars[i] == '\\' && chars.get(i + 1) == Some(&'[') {
            (true, i + 1)
        } else if chars[i] == '[' {
            (false, i)
        } else {
            out.push(chars[i]);
            i += 1;
            continue;
        };
        // Lazily grow the range until backslashes followed by `]` or the end of the text.
        let mut k = bracket + 1;
        let found = loop {
            let mut after = k;
            while after < n && chars[after] == '\\' {
                after += 1;
            }
            if after == n || chars[after] == ']' {
                break Some((k, after));
            }
            if chars[k] == '/' || chars[k] == ']' {
                break None;
            }
            k += 1;
        };
        let Some((range_end, escape_end)) = found else {
            out.push(chars[i]);
            i += 1;
            continue;
        };
        let range: String = chars[bracket + 1..range_end].iter().collect();
        let end_escape: String = chars[range_end..escape_end].iter().collect();
        let close_is_bracket = escape_end < n;
        let close = if close_is_bracket { "]" } else { "" };
        if lead_escape {
            out.push_str(&format!(
                "\\[{range}{}{close}",
                clean_range_backslash(&end_escape)
            ));
        } else if close_is_bracket && end_escape.len().is_multiple_of(2) {
            out.push_str(&format!("[{}{end_escape}]", sanitize_range(&range)));
        } else {
            out.push_str("[]");
        }
        i = if close_is_bracket { escape_end + 1 } else { n };
    }
    out
}

/// Replacer 14: a pattern matches whole path segments; `foo/` only directories.
fn replacer_ending(text: &str) -> String {
    match text.chars().next_back() {
        Some('*') | None => text.to_string(),
        Some('/') => format!("{text}$"),
        Some(_) => format!("{text}(?=$|\\/$)"),
    }
}

/// Replacer 15: a trailing `*` matches the rest of a segment (and at least one character after a
/// slash).
fn replacer_trailing_wildcard(text: &str) -> String {
    let Some(head) = text.strip_suffix("\\*") else {
        return text.to_string();
    };
    let (keep, prefix) = if let Some(keep) = head.strip_suffix("\\/") {
        (keep, "\\/[^/]+")
    } else if let Some(keep) = head.strip_suffix('^') {
        (keep, "^[^/]+")
    } else {
        (head, "[^/]*")
    };
    format!("{keep}{prefix}(?=$|\\/$)")
}

/// The regular expression source of one pattern (without the leading `!`).
fn pattern_to_source(pattern: &str) -> String {
    let mut text = replacer_bom(pattern);
    text = replacer_trailing_spaces(&text);
    text = replacer_escaped_spaces(&text);
    text = replacer_escape_metacharacters(&text);
    text = replacer_question_mark(&text);
    text = replacer_leading_slash(&text);
    text = replacer_slash(&text);
    text = replacer_leading_globstar(&text);
    text = replacer_start(&text, pattern);
    text = replacer_two_globstars(&text);
    text = replacer_intermediate_wildcards(&text);
    text = replacer_unescape_metacharacters(&text);
    text = replacer_double_backslash(&text);
    text = replacer_ranges(&text);
    text = replacer_ending(&text);
    replacer_trailing_wildcard(&text)
}

/// `checkPattern`: blank lines, comments and a lone trailing backslash are not rules.
fn is_rule_line(pattern: &str) -> bool {
    if pattern.is_empty() || pattern.chars().all(is_js_space) || pattern.starts_with('#') {
        return false;
    }
    let trailing = pattern.chars().rev().take_while(|&c| c == '\\').count();
    trailing != 1
}

fn create_rule(pattern: &str, ignore_case: bool) -> Result<Rule, IgnoreError> {
    let (negative, body) = match pattern.strip_prefix('!') {
        Some(rest) => (true, rest),
        None => (false, pattern),
    };
    let body = match body.strip_prefix("\\!") {
        Some(rest) => format!("!{rest}"),
        None => body.to_string(),
    };
    let body = match body.strip_prefix("\\#") {
        Some(rest) => format!("#{rest}"),
        None => body,
    };
    let source = pattern_to_source(&body);
    // The lookahead is always the last element of a rule; a consuming group is equivalent for a
    // boolean test.
    let compiled = match source.strip_suffix("(?=$|\\/$)") {
        Some(head) => format!("{head}(?:$|\\/$)"),
        None => source.clone(),
    };
    let regex = JsRegex::new(&compiled, if ignore_case { "i" } else { "" }).map_err(|error| {
        IgnoreError::Regex {
            pattern: pattern.to_string(),
            error,
        }
    })?;
    Ok(Rule {
        origin: pattern.to_string(),
        negative,
        source,
        regex,
    })
}

/// Splits on `\r?\n` like the package.
fn split_lines(text: &str) -> impl Iterator<Item = &str> {
    text.split('\n')
        .map(|line| line.strip_suffix('\r').unwrap_or(line))
}

/// `checkPath`: errors for empty and non-relative paths.
fn check_path(path: &str) -> Result<(), IgnoreError> {
    if path.is_empty() {
        return Err(IgnoreError::EmptyPath);
    }
    let after_dots = path.trim_start_matches('.');
    if after_dots.starts_with('/') || after_dots.is_empty() {
        return Err(IgnoreError::NotRelative(path.to_string()));
    }
    Ok(())
}

/// `ignore.isPathValid`.
pub fn is_path_valid(path: &str) -> bool {
    check_path(path).is_ok()
}

impl Ignore {
    /// An empty rule set with the default options (case-insensitive).
    pub fn new() -> Ignore {
        Ignore::with_options(IgnoreOptions::default())
    }

    /// An empty rule set with explicit options.
    pub fn with_options(options: IgnoreOptions) -> Ignore {
        Ignore {
            rules: Vec::new(),
            options,
            ignore_cache: Mutex::new(HashMap::new()),
            test_cache: Mutex::new(HashMap::new()),
        }
    }

    fn reset_caches(&mut self) {
        self.ignore_cache
            .get_mut()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .clear();
        self.test_cache
            .get_mut()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .clear();
    }

    /// Adds the lines of a gitignore text (`add(string)`). Blank lines and comments are skipped.
    /// A line whose regular expression cannot be built stops the call with an error; the lines
    /// before it stay added.
    pub fn add(&mut self, text: &str) -> Result<&mut Ignore, IgnoreError> {
        let mut added = false;
        let mut failure = None;
        for line in split_lines(text) {
            if !is_rule_line(line) {
                continue;
            }
            match create_rule(line, self.options.ignore_case) {
                Ok(rule) => {
                    self.rules.push(Arc::new(rule));
                    added = true;
                }
                Err(err) => {
                    failure = Some(err);
                    break;
                }
            }
        }
        if added {
            self.reset_caches();
        }
        match failure {
            Some(err) => Err(err),
            None => Ok(self),
        }
    }

    /// Adds one pattern line as it is, without splitting it (`add([pattern])`).
    pub fn add_pattern(&mut self, pattern: &str) -> Result<&mut Ignore, IgnoreError> {
        if is_rule_line(pattern) {
            let rule = create_rule(pattern, self.options.ignore_case)?;
            self.rules.push(Arc::new(rule));
            self.reset_caches();
        }
        Ok(self)
    }

    /// Adds the rules of another set (`add(ignoreInstance)`).
    pub fn add_ignore(&mut self, other: &Ignore) -> &mut Ignore {
        if !other.rules.is_empty() {
            self.rules.extend(other.rules.iter().cloned());
            self.reset_caches();
        }
        self
    }

    /// The number of rules.
    pub fn rule_count(&self) -> usize {
        self.rules.len()
    }

    /// The rules with the regular expression source built for each.
    pub fn rules(&self) -> Vec<RuleInfo> {
        self.rules
            .iter()
            .map(|rule| RuleInfo {
                origin: rule.origin.clone(),
                negative: rule.negative,
                source: rule.source.clone(),
            })
            .collect()
    }

    /// `_testOne`: the rules against one path, without looking at parent directories.
    pub fn test_one(&self, path: &str, check_unignored: bool) -> TestResult {
        let (mut ignored, mut unignored) = (false, false);
        for rule in &self.rules {
            let negative = rule.negative;
            if (unignored == negative && ignored != unignored)
                || (negative && !ignored && !unignored && !check_unignored)
            {
                continue;
            }
            if rule.regex.is_match(path) {
                ignored = !negative;
                unignored = negative;
            }
        }
        TestResult { ignored, unignored }
    }

    fn cached(&self, check_unignored: bool) -> &Mutex<HashMap<String, TestResult>> {
        if check_unignored {
            &self.test_cache
        } else {
            &self.ignore_cache
        }
    }

    /// `_t`: a path is ignored when a parent directory is (git cannot re-include below an
    /// excluded directory). Directories are written with a trailing slash.
    fn test_with_parents(
        &self,
        path: &str,
        check_unignored: bool,
        slices: Option<Vec<&str>>,
    ) -> TestResult {
        let cache = self.cached(check_unignored);
        if let Some(hit) = cache
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .get(path)
        {
            return *hit;
        }
        let mut slices = slices.unwrap_or_else(|| path.split('/').collect());
        slices.pop();
        let result = if slices.is_empty() {
            self.test_one(path, check_unignored)
        } else {
            let parent_path = format!("{}/", slices.join("/"));
            let parent = self.test_with_parents(&parent_path, check_unignored, Some(slices));
            if parent.ignored {
                parent
            } else {
                self.test_one(path, check_unignored)
            }
        };
        cache
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .insert(path.to_string(), result);
        result
    }

    fn checked_path(&self, path: &str) -> Result<(), IgnoreError> {
        match check_path(path) {
            Err(_) if self.options.allow_relative_paths => Ok(()),
            other => other,
        }
    }

    /// `ignores(path)` with the exception of the package as an error. Directories must be
    /// passed with a trailing slash (`dir/`): rules ending in `/` only match those.
    pub fn try_ignores(&self, path: &str) -> Result<bool, IgnoreError> {
        self.checked_path(path)?;
        Ok(self.test_with_parents(path, false, None).ignored)
    }

    /// `ignores(path)`; a path the package rejects (empty, `/a`, `./a`, `../a`, `..`) is not
    /// ignored.
    pub fn ignores(&self, path: &str) -> bool {
        self.try_ignores(path).unwrap_or(false)
    }

    /// `test(path)` with the exception of the package as an error.
    pub fn try_test(&self, path: &str) -> Result<TestResult, IgnoreError> {
        self.checked_path(path)?;
        Ok(self.test_with_parents(path, true, None))
    }

    /// `test(path)`; a path the package rejects gives the default (nothing ignored).
    pub fn test(&self, path: &str) -> TestResult {
        self.try_test(path).unwrap_or_default()
    }

    /// `filter(paths)`: the paths that are not ignored, in order.
    pub fn filter<'a>(&self, paths: &[&'a str]) -> Vec<&'a str> {
        paths
            .iter()
            .copied()
            .filter(|path| !self.ignores(path))
            .collect()
    }
}

// ---------------------------------------------------------------------------------------------
// Nested rule files
// ---------------------------------------------------------------------------------------------

struct Level {
    /// The directory holding the rule file, relative to the root, no slashes at the ends; empty
    /// for the root.
    dir: String,
    rules: Ignore,
}

/// Rule files of several directories, evaluated like git does: patterns are relative to the
/// directory of their file, a deeper file overrides a shallower one, a path below an excluded
/// directory is excluded whatever the rules say.
#[derive(Default)]
pub struct IgnoreSet {
    levels: Vec<Level>,
}

impl IgnoreSet {
    /// An empty set.
    pub fn new() -> IgnoreSet {
        IgnoreSet::default()
    }

    /// Adds the text of the rule file that lives in `dir` (relative to the root with `/`
    /// separators; `""` is the root). Adding to a directory twice adds the rules.
    pub fn add_file(&mut self, dir: &str, content: &str) -> Result<(), IgnoreError> {
        fn depth(dir: &str) -> usize {
            if dir.is_empty() {
                0
            } else {
                dir.matches('/').count() + 1
            }
        }
        let dir = dir.trim_matches('/').to_string();
        if let Some(level) = self.levels.iter_mut().find(|level| level.dir == dir) {
            level.rules.add(content)?;
            return Ok(());
        }
        let mut rules = Ignore::new();
        rules.add(content)?;
        let at = self
            .levels
            .partition_point(|level| depth(&level.dir) <= depth(&dir));
        self.levels.insert(at, Level { dir, rules });
        Ok(())
    }

    /// The decision of the rule files for one path alone: deepest file first, the first file
    /// with an opinion wins.
    fn decide(&self, path: &str, is_dir: bool) -> bool {
        for level in self.levels.iter().rev() {
            let relative = if level.dir.is_empty() {
                path
            } else {
                match path
                    .strip_prefix(level.dir.as_str())
                    .and_then(|rest| rest.strip_prefix('/'))
                {
                    Some(rest) if !rest.is_empty() => rest,
                    _ => continue,
                }
            };
            let relative = if is_dir {
                format!("{relative}/")
            } else {
                relative.to_string()
            };
            let result = level.rules.test_one(&relative, true);
            if result.ignored {
                return true;
            }
            if result.unignored {
                return false;
            }
        }
        false
    }

    /// Whether `path` (relative to the root, `/` separators, no trailing slash) is ignored;
    /// `is_dir` says whether it is a directory.
    pub fn ignores(&self, path: &str, is_dir: bool) -> bool {
        let components: Vec<&str> = path.split('/').filter(|part| !part.is_empty()).collect();
        for count in 1..components.len() {
            if self.decide(&components[..count].join("/"), true) {
                return true;
            }
        }
        match components.len() {
            0 => false,
            _ => self.decide(&components.join("/"), is_dir),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const PATHS: [&str; 44] = [
        "a",
        "a/",
        "a/b",
        "a/b/",
        "a/b/c",
        "a/b/c.js",
        "b",
        "b/a",
        "foo",
        "foo/",
        "foo/bar",
        "x/foo",
        "x/foo/",
        "x/foo/bar",
        "node_modules/",
        "node_modules/pkg/index.js",
        "src/node_modules/",
        ".git/",
        ".git/config",
        "a.js",
        "dir/a.js",
        "abc.d/",
        "abc.d/x",
        "A",
        "FOO/",
        "*",
        "a*",
        "#x",
        "!x",
        "a b",
        "a ",
        "[a]",
        "a]",
        "ab",
        "abc",
        "a\\b",
        "\u{e9}",
        "z/y/x/w/v",
        "cmake-build-debug/",
        "x.egg-info/",
        "a/b/c/d",
        "a/c",
        "ab/c",
        "a/ab",
    ];

    // Every row was printed by lanes/f11/probe-ignore.mjs (`ignore` 5.3.2 under bun): the pattern,
    // the source of the regular expression the package builds ("-" when the line is no rule),
    // whether the rule is negative, and for each of PATHS whether `ignores(path)` is true.
    // The package prints the empty expression as "(?:)"; it is kept as "" here.
    #[rustfmt::skip]
    const VECTORS: &[(&str, &str, bool, &str)] = &[
        ("a", "(?:^|\\/)a(?=$|\\/$)", false, "11111101000000000000000100000000000000001101"),
        ("a/", "(?:^|\\/)a\\/$", false, "01111100000000000000000000000000000000001101"),
        ("/a", "^a(?=$|\\/$)", false, "11111100000000000000000100000000000000001101"),
        ("/a/", "^a\\/$", false, "01111100000000000000000000000000000000001101"),
        ("a/b", "^a\\/b(?=$|\\/$)", false, "00111100000000000000000000000000000000001000"),
        ("a/b/", "^a\\/b\\/$", false, "00011100000000000000000000000000000000001000"),
        ("/a/b", "^a\\/b(?=$|\\/$)", false, "00111100000000000000000000000000000000001000"),
        ("a/*", "^a\\/[^/]+(?=$|\\/$)", false, "00111100000000000000000000000000000000001101"),
        ("a/*/", "^a\\/[^\\/]*\\/$", false, "00011100000000000000000000000000000000001000"),
        ("a/**", "^a\\/.+(?=$|\\/$)", false, "00111100000000000000000000000000000000001101"),
        ("**/a", "^(?:.*\\/)?a(?=$|\\/$)", false, "11111101000000000000000100000000000000001101"),
        ("**/a/b", "^(?:.*\\/)?a\\/b(?=$|\\/$)", false, "00111100000000000000000000000000000000001000"),
        ("a/**/b", "^a(?:\\/[^\\/]+)*\\/b(?=$|\\/$)", false, "00111100000000000000000000000000000000001000"),
        ("a/**/**/b", "^a(?:\\/[^\\/]+)*(?:\\/[^\\/]+)*\\/b(?=$|\\/$)", false, "00111100000000000000000000000000000000001000"),
        ("**", "(?:^|\\/)[^\\/]*[^/]*(?=$|\\/$)", false, "11111111111111111111111111111111111111111111"),
        ("/**", "^[^\\/]*[^/]*(?=$|\\/$)", false, "11111111111111111111111111111111111111111111"),
        ("**/", "^(?:.*\\/)?(?=$|\\/$)", false, "01111101011111111110111010000000000001111111"),
        ("*", "(?:^|\\/)[^/]*(?=$|\\/$)", false, "11111111111111111111111111111111111111111111"),
        ("/*", "^[^/]+(?=$|\\/$)", false, "11111111111111111111111111111111111111111111"),
        ("*/", "(?:^|\\/)[^\\/]*\\/$", false, "01111101011111111110111010000000000001111111"),
        ("*.js", "(?:^|\\/)[^\\/]*\\.js(?=$|\\/$)", false, "00000100000000010001100000000000000000000000"),
        ("*.js/", "(?:^|\\/)[^\\/]*\\.js\\/$", false, "00000000000000000000000000000000000000000000"),
        ("a*", "(?:^|\\/)a[^/]*(?=$|\\/$)", false, "11111101000000000001111100100110111100001111"),
        ("*a", "(?:^|\\/)[^\\/]*a(?=$|\\/$)", false, "11111101000000000000000100000000000000001101"),
        ("a*b", "(?:^|\\/)a[^\\/]*b(?=$|\\/$)", false, "00000000000000000000000000000100010100000011"),
        ("a?", "(?:^|\\/)a[^\\/](?=$|\\/$)", false, "00000000000000000000000000100010110000000011"),
        ("?", "(?:^|\\/)[^\\/](?=$|\\/$)", false, "11111111000111000000001101000000000011001111"),
        ("??", "(?:^|\\/)[^\\/][^\\/](?=$|\\/$)", false, "00000000000000000000000000111010110000000011"),
        ("a/?", "^a\\/[^\\/](?=$|\\/$)", false, "00111100000000000000000000000000000000001100"),
        ("abc.*/", "(?:^|\\/)abc\\.[^\\/]*\\/$", false, "00000000000000000000011000000000000000000000"),
        ("abc.*", "(?:^|\\/)abc\\.[^/]*(?=$|\\/$)", false, "00000000000000000000011000000000000000000000"),
        ("foo/**", "^foo\\/.+(?=$|\\/$)", false, "00000000001000000000000000000000000000000000"),
        ("foo/**/", "^foo(?:\\/[^\\/]+)*\\/$", false, "00000000011000000000000010000000000000000000"),
        ("**/foo/bar", "^(?:.*\\/)?foo\\/bar(?=$|\\/$)", false, "00000000001001000000000000000000000000000000"),
        ("**/foo/**", "^(?:.*\\/)?foo\\/.+(?=$|\\/$)", false, "00000000001001000000000000000000000000000000"),
        ("!a", "(?:^|\\/)a(?=$|\\/$)", true, "00000000000000000000000000000000000000000000"),
        ("\\!a", "(?:^|\\/)!a(?=$|\\/$)", false, "00000000000000000000000000000000000000000000"),
        ("#a", "-", false, "00000000000000000000000000000000000000000000"),
        ("\\#a", "(?:^|\\/)#a(?=$|\\/$)", false, "00000000000000000000000000000000000000000000"),
        ("a\\ ", "(?:^|\\/)a (?=$|\\/$)", false, "00000000000000000000000000000010000000000000"),
        ("a  ", "(?:^|\\/)a(?=$|\\/$)", false, "11111101000000000000000100000000000000001101"),
        ("a \\ ", "(?:^|\\/)a  (?=$|\\/$)", false, "00000000000000000000000000000000000000000000"),
        ("a\\\\ ", "(?:^|\\/)a\\\\(?=$|\\/$)", false, "00000000000000000000000000000000000000000000"),
        ("\\", "-", false, "00000000000000000000000000000000000000000000"),
        ("a\\", "-", false, "00000000000000000000000000000000000000000000"),
        ("a\\\\", "(?:^|\\/)a\\\\(?=$|\\/$)", false, "00000000000000000000000000000000000000000000"),
        ("\\*", "(?:^|\\/)[^/]*(?=$|\\/$)", false, "11111111111111111111111111111111111111111111"),
        ("a\\*", "(?:^|\\/)a[^/]*(?=$|\\/$)", false, "11111101000000000001111100100110111100001111"),
        ("\\\\*", "(?:^|\\/)\\[^\\/]*(?=$|\\/$)", false, "00000000000000000000000000000000000000000000"),
        ("\\?", "(?:^|\\/)\\[^\\/](?=$|\\/$)", false, "00000000000000000000000000000000000000000000"),
        ("a\\?", "(?:^|\\/)a\\[^\\/](?=$|\\/$)", false, "00000000000000000000000000000000000000000000"),
        ("[a]", "(?:^|\\/)[a](?=$|\\/$)", false, "11111101000000000000000100000000000000001101"),
        ("[a-c]", "(?:^|\\/)[a-c](?=$|\\/$)", false, "11111111000000000000000100000000000000001111"),
        ("[c-a]", "(?:^|\\/)[](?=$|\\/$)", false, "00000000000000000000000000000000000000000000"),
        ("[!a]", "(?:^|\\/)[!a](?=$|\\/$)", false, "11111101000000000000000100000000000000001101"),
        ("[^a]", "(?:^|\\/)[\\^a](?=$|\\/$)", false, "11111101000000000000000100000000000000001101"),
        ("[]", "(?:^|\\/)[](?=$|\\/$)", false, "00000000000000000000000000000000000000000000"),
        ("[", "(?:^|\\/)[](?=$|\\/$)", false, "00000000000000000000000000000000000000000000"),
        ("\\[a]", "(?:^|\\/)\\[a](?=$|\\/$)", false, "00000000000000000000000000000001000000000000"),
        ("\\\\[a]", "(?:^|\\/)\\\\[a](?=$|\\/$)", false, "00000000000000000000000000000000000000000000"),
        ("a[", "(?:^|\\/)a[](?=$|\\/$)", false, "00000000000000000000000000000000000000000000"),
        ("[a", "(?:^|\\/)[](?=$|\\/$)", false, "00000000000000000000000000000000000000000000"),
        ("[a-]", "(?:^|\\/)[a-](?=$|\\/$)", false, "11111101000000000000000100000000000000001101"),
        ("[-a]", "(?:^|\\/)[-a](?=$|\\/$)", false, "11111101000000000000000100000000000000001101"),
        ("a[b", "(?:^|\\/)a[](?=$|\\/$)", false, "00000000000000000000000000000000000000000000"),
        ("a]", "(?:^|\\/)a](?=$|\\/$)", false, "00000000000000000000000000000000100000000000"),
        ("[a/b]", "^[a\\/b](?=$|\\/$)", false, "11111111000000000000000100000000000000001101"),
        ("[\\]", "(?:^|\\/)[](?=$|\\/$)", false, "00000000000000000000000000000000000000000000"),
        ("[a\\]", "(?:^|\\/)[](?=$|\\/$)", false, "00000000000000000000000000000000000000000000"),
        ("[a\\\\]", "(?:^|\\/)[a\\\\](?=$|\\/$)", false, "11111101000000000000000100000000000000001101"),
        (".git/", "(?:^|\\/)\\.git\\/$", false, "00000000000000000110000000000000000000000000"),
        ("node_modules/", "(?:^|\\/)node_modules\\/$", false, "00000000000000111000000000000000000000000000"),
        ("cmake-build-*/", "(?:^|\\/)cmake-build-[^\\/]*\\/$", false, "00000000000000000000000000000000000000100000"),
        ("bazel-*/", "(?:^|\\/)bazel-[^\\/]*\\/$", false, "00000000000000000000000000000000000000000000"),
        ("*.egg-info/", "(?:^|\\/)[^\\/]*\\.egg-info\\/$", false, "00000000000000000000000000000000000000010000"),
        ("cmakefiles/", "(?:^|\\/)cmakefiles\\/$", false, "00000000000000000000000000000000000000000000"),
        ("A", "(?:^|\\/)A(?=$|\\/$)", false, "11111101000000000000000100000000000000001101"),
        ("FOO/", "(?:^|\\/)FOO\\/$", false, "00000000011011000000000010000000000000000000"),
        ("foo", "(?:^|\\/)foo(?=$|\\/$)", false, "00000000111111000000000010000000000000000000"),
        ("FOO", "(?:^|\\/)FOO(?=$|\\/$)", false, "00000000111111000000000010000000000000000000"),
        ("\u{e9}", "(?:^|\\/)\u{e9}(?=$|\\/$)", false, "00000000000000000000000000000000000010000000"),
        ("*\u{e9}", "(?:^|\\/)[^\\/]*\u{e9}(?=$|\\/$)", false, "00000000000000000000000000000000000010000000"),
        ("a b", "(?:^|\\/)a b(?=$|\\/$)", false, "00000000000000000000000000000100000000000000"),
        ("a\\ b", "(?:^|\\/)a b(?=$|\\/$)", false, "00000000000000000000000000000100000000000000"),
        ("a/b/c", "^a\\/b\\/c(?=$|\\/$)", false, "00001000000000000000000000000000000000001000"),
        ("a/b/**", "^a\\/b\\/.+(?=$|\\/$)", false, "00001100000000000000000000000000000000001000"),
        ("a/**/c", "^a(?:\\/[^\\/]+)*\\/c(?=$|\\/$)", false, "00001000000000000000000000000000000000001100"),
        ("/a/**/d", "^a(?:\\/[^\\/]+)*\\/d(?=$|\\/$)", false, "00000000000000000000000000000000000000001000"),
        ("!", "", true, "00000000000000000000000000000000000000000000"),
        ("! ", "", true, "00000000000000000000000000000000000000000000"),
        ("  ", "-", false, "00000000000000000000000000000000000000000000"),
        ("", "-", false, "00000000000000000000000000000000000000000000"),
        ("\u{feff}a", "(?:^|\\/)a(?=$|\\/$)", false, "11111101000000000000000100000000000000001101"),
        ("a.js", "(?:^|\\/)a\\.js(?=$|\\/$)", false, "00000000000000000001100000000000000000000000"),
        ("*.JS", "(?:^|\\/)[^\\/]*\\.JS(?=$|\\/$)", false, "00000100000000010001100000000000000000000000"),
        ("a\\b", "(?:^|\\/)a\\b(?=$|\\/$)", false, "11111101000000000000000100000000000000001101"),
        ("\\a", "(?:^|\\/)\\a(?=$|\\/$)", false, "11111101000000000000000100000000000000001101"),
        ("\\d", "(?:^|\\/)\\d(?=$|\\/$)", false, "00000000000000000000000000000000000000000000"),
        ("\\x41", "(?:^|\\/)\\x41(?=$|\\/$)", false, "11111101000000000000000100000000000000001101"),
        ("\\n", "(?:^|\\/)\\n(?=$|\\/$)", false, "00000000000000000000000000000000000000000000"),
        ("(a)", "(?:^|\\/)\\(a\\)(?=$|\\/$)", false, "00000000000000000000000000000000000000000000"),
        ("a|b", "(?:^|\\/)a\\|b(?=$|\\/$)", false, "00000000000000000000000000000000000000000000"),
        ("a+b", "(?:^|\\/)a\\+b(?=$|\\/$)", false, "00000000000000000000000000000000000000000000"),
        ("a{b}", "(?:^|\\/)a\\{b}(?=$|\\/$)", false, "00000000000000000000000000000000000000000000"),
        ("a$", "(?:^|\\/)a\\$(?=$|\\/$)", false, "00000000000000000000000000000000000000000000"),
        ("^a", "(?:^|\\/)\\^a(?=$|\\/$)", false, "00000000000000000000000000000000000000000000"),
        ("a.b", "(?:^|\\/)a\\.b(?=$|\\/$)", false, "00000000000000000000000000000000000000000000"),
        ("a..", "(?:^|\\/)a\\.\\.(?=$|\\/$)", false, "00000000000000000000000000000000000000000000"),
        ("*/*", "^[^\\/]*\\/[^/]+(?=$|\\/$)", false, "00111101001111011010101000000000000001001111"),
        ("*/**", "^[^\\/]*\\/.+(?=$|\\/$)", false, "00111101001111011010101000000000000001001111"),
        ("**/**", "^(?:.*\\/)?[^\\/]*[^/]*(?=$|\\/$)", false, "11111111111111111111111111111111111111111111"),
        ("a/./b", "^a\\/\\.\\/b(?=$|\\/$)", false, "00000000000000000000000000000000000000000000"),
        ("a//b", "^a\\/\\/b(?=$|\\/$)", false, "00000000000000000000000000000000000000000000"),
        ("/", "^(?=$|\\/$)", false, "00000000000000000000000000000000000000000000"),
        ("//", "^\\/$", false, "00000000000000000000000000000000000000000000"),
        ("\\/a", "^\\\\\\/a(?=$|\\/$)", false, "00000000000000000000000000000000000000000000"),
        ("a\\/", "(?:^|\\/)a\\\\\\/$", false, "00000000000000000000000000000000000000000000"),
        ("*\\*", "(?:^|\\/)[^\\/]*[^/]*(?=$|\\/$)", false, "11111111111111111111111111111111111111111111"),
        ("\\**", "(?:^|\\/)\\*[^/]*(?=$|\\/$)", false, "00000000000000000000000001000000000000000000"),
        ("***", "(?:^|\\/)[^\\/]*[^/]*(?=$|\\/$)", false, "11111111111111111111111111111111111111111111"),
        ("a***b", "(?:^|\\/)a[^\\/]*b(?=$|\\/$)", false, "00000000000000000000000000000100010100000011"),
        ("a*/b", "^a[^\\/]*\\/b(?=$|\\/$)", false, "00111100000000000000000000000000000000001000"),
        ("a**b", "(?:^|\\/)a[^\\/]*b(?=$|\\/$)", false, "00000000000000000000000000000100010100000011"),
        ("a/**b", "^a\\/[^\\/]*b(?=$|\\/$)", false, "00111100000000000000000000000000000000001001"),
        ("**a/b", "^[^\\/]*a\\/b(?=$|\\/$)", false, "00111100000000000000000000000000000000001000"),
        ("**/*.js", "^(?:.*\\/)?[^\\/]*\\.js(?=$|\\/$)", false, "00000100000000010001100000000000000000000000"),
        ("**/a/**/b/**", "^(?:.*\\/)?a(?:\\/[^\\/]+)*\\/b\\/.+(?=$|\\/$)", false, "00001100000000000000000000000000000000001000"),
        ("*.[ch]", "(?:^|\\/)[^\\/]*\\.[ch](?=$|\\/$)", false, "00000000000000000000000000000000000000000000"),
        ("[a-z]*", "(?:^|\\/)[a-z][^/]*(?=$|\\/$)", false, "11111111111111111011111110100110111101111111"),
        ("*[0-9]", "(?:^|\\/)[^\\/]*[0-9](?=$|\\/$)", false, "00000000000000000000000000000000000000000000"),
        ("\\[", "(?:^|\\/)\\[(?=$|\\/$)", false, "00000000000000000000000000000000000000000000"),
        ("\\]", "(?:^|\\/)\\](?=$|\\/$)", false, "00000000000000000000000000000000000000000000"),
    ];

    /// What `RegExp.prototype.source` shows for a pattern text: every `/` outside a character
    /// class and not already escaped is written `\/`.
    fn js_source(text: &str) -> String {
        let mut out = String::new();
        let mut in_class = false;
        let mut chars = text.chars();
        while let Some(c) = chars.next() {
            match c {
                '\\' => {
                    out.push(c);
                    out.extend(chars.next());
                }
                '[' => {
                    in_class = true;
                    out.push(c);
                }
                ']' => {
                    in_class = false;
                    out.push(c);
                }
                '/' if !in_class => out.push_str("\\/"),
                other => out.push(other),
            }
        }
        out
    }

    #[test]
    fn every_pattern_builds_the_regular_expression_of_the_package_and_matches_the_same_paths() {
        let mut failures = Vec::new();
        for &(pattern, source, negative, bits) in VECTORS {
            let mut ignore = Ignore::new();
            if let Err(err) = ignore.add(pattern) {
                failures.push(format!("{pattern:?}: add failed: {err}"));
                continue;
            }
            let rules = ignore.rules();
            if source == "-" {
                if !rules.is_empty() {
                    failures.push(format!("{pattern:?}: should not be a rule"));
                }
                continue;
            }
            let [rule] = rules.as_slice() else {
                failures.push(format!(
                    "{pattern:?}: expected one rule, got {}",
                    rules.len()
                ));
                continue;
            };
            if js_source(&rule.source) != source || rule.negative != negative {
                failures.push(format!(
                    "{pattern:?}: source {:?} (negative {}) instead of {source:?} ({negative})",
                    rule.source, rule.negative
                ));
            }
            let got: String = PATHS
                .iter()
                .map(|path| if ignore.ignores(path) { '1' } else { '0' })
                .collect();
            if got != bits {
                let diff: Vec<String> = PATHS
                    .iter()
                    .zip(got.chars().zip(bits.chars()))
                    .filter(|(_, (a, b))| a != b)
                    .map(|(path, (a, b))| format!("{path:?} got {a} want {b}"))
                    .collect();
                failures.push(format!("{pattern:?}: {}", diff.join(", ")));
            }
        }
        assert!(
            failures.is_empty(),
            "{} failures:\n{}",
            failures.len(),
            failures.join("\n")
        );
    }

    // Printed by `probe-ignore.mjs multi`: for each path three digits, `ignores`, `test().ignored`
    // and `test().unignored`.
    #[rustfmt::skip]
    const SCENARIOS: &[(&str, &[&str], &str)] = &[
        ("node_modules/\n!node_modules/keep.js", &["node_modules/", "node_modules/keep.js", "node_modules/x/y"], "110 110 110"),
        ("*.log\n!important.log\nbuild/", &["a.log", "important.log", "dir/important.log", "build/", "build/x.log", "src/build/"], "110 001 001 110 110 110"),
        ("/build\n!/build/keep\nbuild/keep/x", &["build", "build/", "build/keep", "build/keep/x", "src/build"], "110 110 110 110 000"),
        ("a/**\n!a/b", &["a", "a/", "a/b", "a/c", "a/b/c"], "000 000 001 110 110"),
        ("*\n!*/\n!*.rs", &["a.txt", "a.rs", "src/", "src/a.rs", "src/a.txt", "src/deep/x.rs"], "110 001 001 001 110 001"),
        ("*\n!/src\n!/src/**", &["src", "src/", "src/a.rs", "other", "other/x"], "001 001 001 110 110"),
        ("# comment\n\n  \n\\#hash\n\\!bang\n!neg\ntrail   \nesc\\ ", &["#hash", "!bang", "neg", "trail", "trail ", "esc ", "esc"], "110 110 001 110 000 110 000"),
        ("dir/\r\nfile.txt\r\n", &["dir/", "dir/x", "file.txt", "d/file.txt", "dir"], "110 110 110 110 000"),
        ("Foo\nBAR/", &["foo", "FOO", "foo/", "bar/", "Bar/x"], "110 110 110 110 110"),
        ("/*\n!/foo\n/foo/*\n!/foo/bar", &["a", "foo", "foo/", "foo/x", "foo/bar", "foo/bar/baz"], "110 001 001 110 001 000"),
    ];

    #[test]
    fn rule_sets_with_negation_comments_escapes_and_crlf_behave_like_the_package() {
        for &(text, paths, expected) in SCENARIOS {
            let mut ignore = Ignore::new();
            ignore.add(text).expect("rules");
            let got: Vec<String> = paths
                .iter()
                .map(|path| {
                    let result = ignore.test(path);
                    format!(
                        "{}{}{}",
                        u8::from(ignore.ignores(path)),
                        u8::from(result.ignored),
                        u8::from(result.unignored)
                    )
                })
                .collect();
            assert_eq!(got.join(" "), expected, "rules {text:?}");
        }
    }

    #[test]
    fn options_filter_and_adding_rules_after_queries() {
        let mut sensitive = Ignore::with_options(IgnoreOptions {
            ignore_case: false,
            ..IgnoreOptions::default()
        });
        sensitive.add("Foo\nbar/").expect("rules");
        let got: Vec<bool> = ["Foo", "foo", "bar/", "BAR/"]
            .iter()
            .map(|path| sensitive.ignores(path))
            .collect();
        // Printed by probe-ignore.mjs: true false true false.
        assert_eq!(got, [true, false, true, false]);
        let mut ignore = Ignore::new();
        ignore.add("*.js\n!keep.js").expect("rules");
        assert_eq!(
            ignore.filter(&["a.js", "keep.js", "b.txt", "d/c.js"]),
            ["keep.js", "b.txt"]
        );
        // The caches are reset when a rule is added.
        assert!(!ignore.ignores("b.txt"));
        ignore.add("*.txt").expect("more rules");
        assert!(ignore.ignores("b.txt"));
        let mut other = Ignore::new();
        other.add("zzz").expect("rules");
        ignore.add_ignore(&other);
        assert!(ignore.ignores("zzz") && ignore.rule_count() == 4);
        ignore.add_pattern("a\nb").expect("single pattern");
        assert!(!ignore.ignores("a"), "add_pattern does not split lines");
    }

    #[test]
    fn invalid_paths_are_errors_or_not_ignored() {
        let mut ignore = Ignore::new();
        ignore.add("x").expect("rule");
        // Messages printed by probe-ignore.mjs errors.
        assert_eq!(
            ignore.try_ignores("").unwrap_err().to_string(),
            "path must not be empty"
        );
        for bad in ["/a", "./a", "../a", ".", "..", "...", ".../a"] {
            let err = ignore.try_ignores(bad).unwrap_err();
            assert_eq!(
                err.to_string(),
                format!("path should be a `path.relative()`d string, but got \"{bad}\"")
            );
            assert!(!ignore.ignores(bad));
        }
        for fine in ["a/../b", "a/./b", "\\a", "a\\b", " "] {
            assert_eq!(ignore.try_ignores(fine), Ok(false), "{fine:?}");
        }
        assert_eq!(ignore.try_ignores("C:/x"), Ok(true));
        let valid: Vec<bool> = ["", "a", "/a", "./a", "..", "a/b"]
            .into_iter()
            .map(is_path_valid)
            .collect();
        assert_eq!(valid, [false, true, false, false, false, true]);
        let relaxed = IgnoreOptions {
            allow_relative_paths: true,
            ..IgnoreOptions::default()
        };
        let mut lenient = Ignore::with_options(relaxed);
        lenient.add("a").expect("rule");
        let got: Vec<bool> = ["../a", "/a", "./a", "a"]
            .iter()
            .map(|p| lenient.ignores(p))
            .collect();
        assert_eq!(got, [true, true, true, true]);
    }

    #[test]
    fn lines_that_are_no_rules_and_text_normalisation() {
        let mut ignore = Ignore::new();
        ignore.add("\r\n  \n#c\n\\\n").expect("rules");
        assert_eq!(ignore.rule_count(), 0);
        ignore.add("a\r\nb\r\n").expect("rules");
        assert_eq!(ignore.rule_count(), 2);
        // The sources use the same spelling as the package: a and b are plain segments.
        let sources: Vec<String> = ignore.rules().into_iter().map(|r| r.source).collect();
        assert_eq!(sources, ["(?:^|\\/)a(?=$|\\/$)", "(?:^|\\/)b(?=$|\\/$)"]);
    }

    #[test]
    fn nested_rule_files_override_like_git() {
        let mut set = IgnoreSet::new();
        set.add_file("", "*.log\nbuild/\n/top-only\n")
            .expect("root");
        set.add_file("sub", "!keep.log\n/local\n").expect("sub");
        set.add_file("build", "!x\n").expect("build");
        set.add_file("sub/deep", "*.tmp\n!/a.log\n").expect("deep");
        let check = |path: &str, is_dir: bool| set.ignores(path, is_dir);
        assert!(check("a.log", false));
        assert!(check("sub/a.log", false));
        assert!(!check("sub/keep.log", false), "a deeper negation wins");
        assert!(
            check("sub/local", false),
            "anchored to the directory of its file"
        );
        assert!(!check("local", false));
        assert!(!check("other/sub/local", false));
        assert!(check("top-only", false));
        assert!(!check("sub/top-only", false));
        assert!(check("build", true));
        assert!(
            check("build/x", false),
            "nothing below an excluded directory is re-included"
        );
        assert!(check("src/build", true));
        assert!(check("sub/deep/z.tmp", false));
        assert!(
            !check("sub/z.tmp", false),
            "the deep file does not apply above its directory"
        );
        assert!(
            !check("sub/deep/a.log", false),
            "the deepest rule file speaks first"
        );
        assert!(check("sub/deep/b.log", false));
        assert!(!check("", false) && !check("readme.md", false));
        assert!(!check("build", false), "build/ only matches directories");
    }

    #[test]
    fn a_pattern_that_cannot_be_compiled_is_an_error() {
        // The package would throw a SyntaxError too; here zc-regex reports it.
        let mut ignore = Ignore::new();
        let outcome = ignore.add("ok\n\\c");
        match outcome {
            Ok(_) => assert_eq!(ignore.rule_count(), 2),
            Err(IgnoreError::Regex { pattern, .. }) => {
                assert_eq!(pattern, "\\c");
                assert_eq!(ignore.rule_count(), 1, "the lines before the bad one stay");
            }
            Err(other) => panic!("unexpected error: {other}"),
        }
    }
}
