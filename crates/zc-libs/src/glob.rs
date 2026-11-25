//! Glob patterns and a cancellable directory walker.
//!
//! There is no npm package behind this module: ZCodium matches globs with a small matcher of its
//! own (`createGlobMatcher` in `apps/zcode-cli/packages/adapters/src/fs/index.ts`) and hands
//! gitignore-style patterns to ripgrep. [`Glob::zcode`] is an exact port of that matcher (its
//! results are pinned against the TypeScript in the tests); [`Glob::new`] is a fuller glob with
//! character classes, nested braces, escapes and `!` negation. [`walk_files`] and
//! [`search_files`] port `walkFiles` and `searchFiles` of the same file, with a cancel token and
//! limits.
//!
//! Syntax of [`Glob::new`]: `*` any run of characters but `/`; `?` one such character; `**` as a
//! whole path segment any number of segments (`a/**/b` matches `a/b`, `a/x/b`; a trailing `/**`
//! everything below); `[abc]`, `[a-z]`, `[!abc]` or `[^abc]` classes; `{a,b}` alternatives, which
//! nest and may contain globs (a brace group without a comma is literal); `\x` takes `x`
//! literally; a leading `!` negates the whole pattern. Wildcards also match names that start with
//! a dot. Numeric ranges (`{1..3}`) and POSIX classes (`[[:alpha:]]`) are not supported (they are
//! matched literally).
//!
//! Deviations from the TypeScript walker: directories that cannot be read are skipped and
//! counted instead of failing the whole search, and entries are visited in name order. Its
//! `localeCompare` tie-break between equal modification times is approximated by comparing
//! lower-cased paths, then the paths themselves.

use std::fmt;
use std::fs;
use std::io;
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use zc_regex::js_regex::JsRegex;
use zc_rt::{CancelReason, CancelToken, RtError};

use crate::ignore::Ignore;

/// What can go wrong with a glob.
#[derive(Debug)]
pub enum GlobError {
    /// The pattern is empty (`Glob pattern must not be empty`).
    Empty,
    /// The pattern cannot be compiled (`Invalid glob pattern: ...`).
    Invalid {
        /// The pattern.
        pattern: String,
        /// Why.
        reason: String,
    },
    /// The search root is not a directory.
    NotADirectory(PathBuf),
    /// An operating-system error.
    Io(io::Error),
    /// The cancel token fired.
    Cancelled(CancelReason),
}

impl GlobError {
    /// True for `Cancelled`.
    pub fn is_cancelled(&self) -> bool {
        matches!(self, GlobError::Cancelled(_))
    }
}

impl fmt::Display for GlobError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            GlobError::Empty => f.write_str("Glob pattern must not be empty"),
            GlobError::Invalid { pattern, reason } => {
                write!(f, "Invalid glob pattern: {pattern} ({reason})")
            }
            GlobError::NotADirectory(path) => {
                write!(
                    f,
                    "Glob search path must be a directory: {}",
                    path.display()
                )
            }
            GlobError::Io(err) => write!(f, "{err}"),
            GlobError::Cancelled(reason) => write!(f, "cancelled: {reason}"),
        }
    }
}

impl std::error::Error for GlobError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            GlobError::Io(err) => Some(err),
            _ => None,
        }
    }
}

impl From<io::Error> for GlobError {
    fn from(err: io::Error) -> Self {
        GlobError::Io(err)
    }
}

impl From<RtError> for GlobError {
    fn from(err: RtError) -> Self {
        match err {
            RtError::Cancelled(reason) => GlobError::Cancelled(reason),
            RtError::Io(err) => GlobError::Io(err),
            RtError::Closed => GlobError::Io(io::Error::from(io::ErrorKind::BrokenPipe)),
            RtError::Other(text) => GlobError::Io(io::Error::other(text)),
        }
    }
}

/// Options of [`Glob::with_options`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct GlobOptions {
    /// Compare case-insensitively.
    pub case_insensitive: bool,
    /// A pattern without a `/` also matches the last path segment (like `matchBase`).
    pub match_base: bool,
}

/// A compiled glob.
#[derive(Debug, Clone)]
pub struct Glob {
    pattern: String,
    negated: bool,
    regex: JsRegex,
    match_base: bool,
}

#[derive(Debug)]
enum Node {
    Lit(char),
    Star,
    Question,
    Slash,
    GlobStar,
    Class(String),
    Brace(Vec<Vec<Node>>),
}

struct Parser {
    chars: Vec<char>,
    pos: usize,
    depth: usize,
    /// Brace groups tried so far; a failed attempt is parsed again as plain characters, so the
    /// count is capped to keep hostile patterns (`{{{{{...`) from taking exponential time.
    brace_attempts: usize,
}

const MAX_BRACE_ATTEMPTS: usize = 2048;

const MAX_BRACE_DEPTH: usize = 24;

impl Parser {
    fn parse_sequence(&mut self, in_brace: bool) -> Result<Vec<Node>, String> {
        let mut nodes = Vec::new();
        while self.pos < self.chars.len() {
            let c = self.chars[self.pos];
            if in_brace && (c == ',' || c == '}') {
                break;
            }
            match c {
                '\\' => {
                    self.pos += 1;
                    match self.chars.get(self.pos) {
                        Some(&escaped) => {
                            nodes.push(Node::Lit(escaped));
                            self.pos += 1;
                        }
                        None => nodes.push(Node::Lit('\\')),
                    }
                }
                '/' => {
                    nodes.push(Node::Slash);
                    self.pos += 1;
                }
                '?' => {
                    nodes.push(Node::Question);
                    self.pos += 1;
                }
                '*' => {
                    let start = self.pos;
                    let mut end = start;
                    while self.chars.get(end) == Some(&'*') {
                        end += 1;
                    }
                    let before_ok = start == 0
                        || self.chars[start - 1] == '/'
                        || (in_brace && matches!(self.chars[start - 1], '{' | ','));
                    let after_ok = match self.chars.get(end) {
                        None | Some('/') => true,
                        Some(',' | '}') => in_brace,
                        Some(_) => false,
                    };
                    let globstar = end - start >= 2 && before_ok && after_ok;
                    nodes.push(if globstar { Node::GlobStar } else { Node::Star });
                    self.pos = end;
                }
                '[' => match self.parse_class()? {
                    Some(class) => nodes.push(Node::Class(class)),
                    None => {
                        nodes.push(Node::Lit('['));
                        self.pos += 1;
                    }
                },
                '{' => match self.parse_brace()? {
                    Some(alternatives) => nodes.push(Node::Brace(alternatives)),
                    None => {
                        nodes.push(Node::Lit('{'));
                        self.pos += 1;
                    }
                },
                other => {
                    nodes.push(Node::Lit(other));
                    self.pos += 1;
                }
            }
        }
        Ok(nodes)
    }

    /// A character class at `self.pos`; `Ok(None)` when there is no closing bracket (the `[` is
    /// then a plain character). Leaves `pos` after the `]` on success.
    fn parse_class(&mut self) -> Result<Option<String>, String> {
        let mut i = self.pos + 1;
        let negated = matches!(self.chars.get(i), Some('!' | '^'));
        if negated {
            i += 1;
        }
        let mut members: Vec<char> = Vec::new();
        let mut first = true;
        loop {
            let Some(&c) = self.chars.get(i) else {
                return Ok(None);
            };
            if c == ']' && !first {
                i += 1;
                break;
            }
            first = false;
            if c == '\\' {
                match self.chars.get(i + 1) {
                    Some(&escaped) => {
                        members.push(escaped);
                        i += 2;
                    }
                    None => return Ok(None),
                }
                continue;
            }
            members.push(c);
            i += 1;
        }
        let mut out = String::from(if negated { "[^/" } else { "[" });
        let mut index = 0;
        while index < members.len() {
            let c = members[index];
            if index + 2 < members.len() && members[index + 1] == '-' {
                let end = members[index + 2];
                if c > end {
                    return Err(format!("range out of order in character class: {c}-{end}"));
                }
                push_class_char(&mut out, c);
                out.push('-');
                push_class_char(&mut out, end);
                index += 3;
            } else {
                push_class_char(&mut out, c);
                index += 1;
            }
        }
        out.push(']');
        self.pos = i;
        Ok(Some(out))
    }

    /// A brace group at `self.pos`; `Ok(None)` when it is not one (no closing brace, or no
    /// comma). Leaves `pos` after the `}` on success.
    fn parse_brace(&mut self) -> Result<Option<Vec<Vec<Node>>>, String> {
        self.brace_attempts += 1;
        if self.depth >= MAX_BRACE_DEPTH || self.brace_attempts > MAX_BRACE_ATTEMPTS {
            return Ok(None);
        }
        let saved = self.pos;
        self.pos += 1;
        self.depth += 1;
        let mut alternatives = Vec::new();
        let outcome = loop {
            let nodes = self.parse_sequence(true);
            let nodes = match nodes {
                Ok(nodes) => nodes,
                Err(err) => {
                    self.depth -= 1;
                    return Err(err);
                }
            };
            alternatives.push(nodes);
            match self.chars.get(self.pos) {
                Some(',') => self.pos += 1,
                Some('}') => {
                    self.pos += 1;
                    break true;
                }
                _ => break false,
            }
        };
        self.depth -= 1;
        if outcome && alternatives.len() > 1 {
            Ok(Some(alternatives))
        } else {
            self.pos = saved;
            Ok(None)
        }
    }
}

fn push_class_char(out: &mut String, c: char) {
    if matches!(c, '\\' | ']' | '[' | '^' | '-') {
        out.push('\\');
    }
    out.push(c);
}

fn push_literal(out: &mut String, c: char) {
    if c.is_ascii_punctuation() && c != '/' {
        out.push('\\');
    }
    out.push(c);
}

fn emit(nodes: &[Node], out: &mut String) {
    let mut index = 0;
    while index < nodes.len() {
        match &nodes[index] {
            Node::Lit(c) => push_literal(out, *c),
            Node::Star => out.push_str("[^/]*"),
            Node::Question => out.push_str("[^/]"),
            Node::Slash => out.push('/'),
            Node::GlobStar => {
                if matches!(nodes.get(index + 1), Some(Node::Slash)) {
                    out.push_str("(?:.*/)?");
                    index += 1;
                } else {
                    out.push_str(".*");
                }
            }
            Node::Class(class) => out.push_str(class),
            Node::Brace(alternatives) => {
                out.push_str("(?:");
                for (position, alternative) in alternatives.iter().enumerate() {
                    if position > 0 {
                        out.push('|');
                    }
                    emit(alternative, out);
                }
                out.push(')');
            }
        }
        index += 1;
    }
}

/// `escapeRegExp` of the TypeScript matcher.
fn compat_escape(text: &str) -> String {
    let mut out = String::with_capacity(text.len() + 4);
    for c in text.chars() {
        if matches!(
            c,
            '\\' | '^' | '$' | '.' | '*' | '+' | '?' | '(' | ')' | '[' | ']' | '{' | '}' | '|'
        ) {
            out.push('\\');
        }
        out.push(c);
    }
    out
}

/// `normalizeGlobPattern` and `globPatternToRegExp` of the TypeScript matcher.
fn compat_source(pattern: &str) -> (String, bool) {
    let normalized = pattern.replace('\\', "/");
    let normalized = normalized
        .strip_prefix("./")
        .unwrap_or(&normalized)
        .to_string();
    let chars: Vec<char> = normalized.chars().collect();
    let mut regex = String::from("^");
    let mut index = 0;
    while index < chars.len() {
        let c = chars[index];
        match c {
            '*' => {
                if chars.get(index + 1) == Some(&'*') {
                    if chars.get(index + 2) == Some(&'/') {
                        regex.push_str("(?:.*/)?");
                        index += 2;
                    } else {
                        regex.push_str(".*");
                        index += 1;
                    }
                } else {
                    regex.push_str("[^/]*");
                }
            }
            '?' => regex.push_str("[^/]"),
            '{' => {
                let close = chars[index + 1..].iter().position(|&ch| ch == '}');
                if let Some(offset) = close {
                    let end = index + 1 + offset;
                    let inner: String = chars[index + 1..end].iter().collect();
                    let alternatives: Vec<String> = inner.split(',').map(compat_escape).collect();
                    regex.push_str(&format!("(?:{})", alternatives.join("|")));
                    index = end;
                } else {
                    regex.push_str(&compat_escape("{"));
                }
            }
            other => regex.push_str(&compat_escape(&other.to_string())),
        }
        index += 1;
    }
    regex.push('$');
    let has_slash = normalized.contains('/');
    (regex, has_slash)
}

/// Node's `path.basename` for `/` separated paths: trailing slashes do not count.
fn node_basename(path: &str) -> &str {
    let trimmed = path.trim_end_matches('/');
    trimmed.rsplit('/').next().unwrap_or(trimmed)
}

impl Glob {
    /// Compiles `pattern` with the syntax described in the module documentation.
    pub fn new(pattern: &str) -> Result<Glob, GlobError> {
        Glob::with_options(pattern, &GlobOptions::default())
    }

    /// Compiles `pattern` with explicit options.
    pub fn with_options(pattern: &str, options: &GlobOptions) -> Result<Glob, GlobError> {
        let invalid = |reason: String| GlobError::Invalid {
            pattern: pattern.to_string(),
            reason,
        };
        let bangs = pattern.chars().take_while(|&c| c == '!').count();
        let body = &pattern[bangs..];
        let mut parser = Parser {
            chars: body.chars().collect(),
            pos: 0,
            depth: 0,
            brace_attempts: 0,
        };
        let nodes = parser.parse_sequence(false).map_err(invalid)?;
        let mut source = String::from("^");
        emit(&nodes, &mut source);
        source.push('$');
        let flags = if options.case_insensitive { "si" } else { "s" };
        let regex = JsRegex::new(&source, flags).map_err(|err| invalid(err.to_string()))?;
        Ok(Glob {
            pattern: pattern.to_string(),
            negated: bangs % 2 == 1,
            regex,
            match_base: options.match_base && !body.contains('/'),
        })
    }

    /// The matcher of ZCodium's file system adapter (`createGlobMatcher`): backslashes become
    /// slashes, a leading `./` goes, `*` `**` `?` and `{a,b}` (no nesting, no wildcards inside)
    /// are special and everything else is literal. A pattern without a slash also matches the
    /// file name.
    pub fn zcode(pattern: &str) -> Result<Glob, GlobError> {
        let (source, has_slash) = compat_source(pattern);
        let regex = JsRegex::new(&source, "").map_err(|err| GlobError::Invalid {
            pattern: pattern.to_string(),
            reason: err.to_string(),
        })?;
        Ok(Glob {
            pattern: pattern.to_string(),
            negated: false,
            regex,
            match_base: !has_slash,
        })
    }

    /// The pattern as given.
    pub fn pattern(&self) -> &str {
        &self.pattern
    }

    /// True when the pattern starts with an odd number of `!`.
    pub fn is_negated(&self) -> bool {
        self.negated
    }

    /// The regular expression source the pattern was compiled to.
    pub fn regex_source(&self) -> &str {
        self.regex.source()
    }

    /// Whether `path` (relative, `/` separated) matches. Patterns without a slash also try the
    /// last segment when the glob was made with `match_base` or by [`Glob::zcode`].
    pub fn matches(&self, path: &str) -> bool {
        self.matches_with_name(path, node_basename(path))
    }

    /// Like [`Glob::matches`] with the file name given by the caller (the two arguments of the
    /// TypeScript matcher).
    pub fn matches_with_name(&self, path: &str, file_name: &str) -> bool {
        let hit = self.regex.is_match(path) || (self.match_base && self.regex.is_match(file_name));
        hit != self.negated
    }
}

// ---------------------------------------------------------------------------------------------
// Walking
// ---------------------------------------------------------------------------------------------

/// Version control directories the TypeScript walker never enters.
pub const VCS_DIRECTORIES_TO_EXCLUDE: [&str; 6] = [".git", ".svn", ".hg", ".bzr", ".jj", ".sl"];

/// Options of [`walk_files`].
#[derive(Debug, Clone)]
pub struct WalkOptions {
    /// Directory names that are not entered.
    pub skip_dir_names: Vec<String>,
    /// Deepest directory level to enter (the root is level 0); `None` is unlimited.
    pub max_depth: Option<usize>,
    /// Stop after this many files have been reported; `None` is unlimited.
    pub max_files: Option<usize>,
    /// Rules that hide files and directories (directories are tested with a trailing slash).
    pub ignore: Option<Arc<Ignore>>,
}

impl Default for WalkOptions {
    fn default() -> Self {
        WalkOptions {
            skip_dir_names: VCS_DIRECTORIES_TO_EXCLUDE
                .iter()
                .map(|name| name.to_string())
                .collect(),
            max_depth: None,
            max_files: None,
            ignore: None,
        }
    }
}

/// A file reported by [`walk_files`].
#[derive(Debug)]
pub struct WalkEntry {
    /// The path (the root joined with [`WalkEntry::relative`]).
    pub path: PathBuf,
    /// The path below the root with `/` separators.
    pub relative: String,
    /// The file's metadata (`stat`).
    pub metadata: fs::Metadata,
}

/// What the visitor of [`walk_files`] wants next.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WalkControl {
    /// Go on.
    Continue,
    /// End the walk now.
    Stop,
}

/// What a walk did.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct WalkSummary {
    /// Files reported to the visitor.
    pub files: usize,
    /// Directories entered, the root included.
    pub directories: usize,
    /// Directories that could not be read and were skipped.
    pub unreadable: usize,
    /// True when the visitor asked to stop or `max_files` was reached.
    pub stopped: bool,
}

struct WalkState<'a, F> {
    options: &'a WalkOptions,
    cancel: &'a CancelToken,
    visitor: F,
    summary: WalkSummary,
}

impl<F: FnMut(&WalkEntry) -> WalkControl> WalkState<'_, F> {
    /// Returns false when the walk must end.
    fn visit_dir(&mut self, dir: &Path, relative: &str, depth: usize) -> Result<bool, GlobError> {
        self.cancel.check()?;
        let mut names: Vec<(String, fs::FileType)> = match fs::read_dir(dir) {
            Ok(entries) => {
                let mut names = Vec::new();
                for entry in entries {
                    let entry = entry?;
                    if let Ok(file_type) = entry.file_type() {
                        names.push((entry.file_name().to_string_lossy().into_owned(), file_type));
                    }
                }
                names
            }
            Err(err) if depth > 0 && err.kind() == io::ErrorKind::PermissionDenied => {
                self.summary.unreadable += 1;
                return Ok(true);
            }
            Err(err) => return Err(err.into()),
        };
        self.summary.directories += 1;
        names.sort_by(|a, b| a.0.cmp(&b.0));
        for (name, file_type) in names {
            self.cancel.check()?;
            let child_relative = if relative.is_empty() {
                name.clone()
            } else {
                format!("{relative}/{name}")
            };
            if file_type.is_dir() {
                if self.options.skip_dir_names.contains(&name) {
                    continue;
                }
                if self.options.max_depth.is_some_and(|max| depth + 1 > max) {
                    continue;
                }
                if let Some(ignore) = &self.options.ignore
                    && ignore.ignores(&format!("{child_relative}/"))
                {
                    continue;
                }
                if !self.visit_dir(&dir.join(&name), &child_relative, depth + 1)? {
                    return Ok(false);
                }
                continue;
            }
            if !file_type.is_file() {
                continue;
            }
            if let Some(ignore) = &self.options.ignore
                && ignore.ignores(&child_relative)
            {
                continue;
            }
            let path = dir.join(&name);
            let metadata = fs::metadata(&path)?;
            let entry = WalkEntry {
                path,
                relative: child_relative,
                metadata,
            };
            self.summary.files += 1;
            let control = (self.visitor)(&entry);
            let limit_reached = self
                .options
                .max_files
                .is_some_and(|max| self.summary.files >= max);
            if control == WalkControl::Stop || limit_reached {
                self.summary.stopped = true;
                return Ok(false);
            }
        }
        Ok(true)
    }
}

/// Walks the regular files below `root` (`walkFiles`): version control directories are skipped,
/// symbolic links are neither followed nor reported, and `cancel` is checked at every entry.
/// The visitor sees each file once and may stop the walk.
pub fn walk_files(
    root: &Path,
    options: &WalkOptions,
    cancel: &CancelToken,
    visitor: impl FnMut(&WalkEntry) -> WalkControl,
) -> Result<WalkSummary, GlobError> {
    let mut state = WalkState {
        options,
        cancel,
        visitor,
        summary: WalkSummary::default(),
    };
    state.visit_dir(root, "", 0)?;
    Ok(state.summary)
}

/// Options of [`search_files`].
#[derive(Debug, Clone)]
pub struct SearchOptions {
    /// Matches to skip (`offset`, default 0).
    pub offset: usize,
    /// Matches to return (`maxResults`, default 100).
    pub max_results: usize,
    /// How to walk.
    pub walk: WalkOptions,
}

impl Default for SearchOptions {
    fn default() -> Self {
        SearchOptions {
            offset: 0,
            max_results: 100,
            walk: WalkOptions::default(),
        }
    }
}

/// The result of [`search_files`] (`FileSystemSearchFilesResult`).
#[derive(Debug, Clone, PartialEq)]
pub struct SearchResult {
    /// The pattern, trimmed.
    pub pattern: String,
    /// The matching files of the requested page: newest first.
    pub files: Vec<PathBuf>,
    /// Matches over all pages.
    pub total_matches: usize,
    /// True when more matches follow this page.
    pub truncated: bool,
    /// Files looked at.
    pub files_visited: usize,
}

/// `searchFiles` of the file system adapter: the files below `root` whose path relative to the
/// root matches `pattern` ([`Glob::zcode`]), newest modification time first, paths in
/// (approximate) locale order among equals, then the page `offset .. offset + max_results`.
pub fn search_files(
    root: &Path,
    pattern: &str,
    options: &SearchOptions,
    cancel: &CancelToken,
) -> Result<SearchResult, GlobError> {
    let pattern = pattern.trim();
    if pattern.is_empty() {
        return Err(GlobError::Empty);
    }
    if !fs::metadata(root)?.is_dir() {
        return Err(GlobError::NotADirectory(root.to_path_buf()));
    }
    let glob = Glob::zcode(pattern)?;
    let mut matches: Vec<(PathBuf, f64)> = Vec::new();
    let summary = walk_files(root, &options.walk, cancel, |entry| {
        if glob.matches_with_name(&entry.relative, node_basename(&entry.relative)) {
            let mtime = entry.metadata.mtime() as f64 * 1000.0
                + entry.metadata.mtime_nsec() as f64 / 1_000_000.0;
            matches.push((entry.path.clone(), mtime));
        }
        WalkControl::Continue
    })?;
    matches.sort_by(|a, b| {
        b.1.partial_cmp(&a.1)
            .unwrap_or(std::cmp::Ordering::Equal)
            .then_with(|| {
                let (left, right) = (a.0.to_string_lossy(), b.0.to_string_lossy());
                left.to_lowercase()
                    .cmp(&right.to_lowercase())
                    .then_with(|| left.cmp(&right))
            })
    });
    let total = matches.len();
    let files: Vec<PathBuf> = matches
        .into_iter()
        .skip(options.offset)
        .take(options.max_results)
        .map(|(path, _)| path)
        .collect();
    Ok(SearchResult {
        pattern: pattern.to_string(),
        truncated: total > options.offset + options.max_results,
        total_matches: total,
        files,
        files_visited: summary.files,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fsx::scratch::Scratch;
    use std::time::{Duration, SystemTime};

    const PATHS: [&str; 37] = [
        "a.ts",
        "src/a.ts",
        "src/b/c.ts",
        "src/b/c.tsx",
        "a.tsx",
        ".hidden",
        ".github/w.yml",
        "src/.x.ts",
        "README.md",
        "a",
        "abc",
        "a/b",
        "a/b/c",
        "a/x/b",
        "a/x/y/b",
        "ab",
        "a.b",
        "a+b",
        "(x)",
        "^a$",
        "x/q/y",
        "x/y",
        "dir/a/js/f.js",
        "dir/b/f.js",
        "a{b}c",
        "a{b",
        "{}",
        "foo/bar/baz.ts",
        "bar/baz.ts",
        "bar",
        "src\\a.ts",
        "a.TS",
        "a/",
        "src/",
        "[ab]",
        "a?c",
        "axc",
    ];

    // Printed by lanes/f11/probe-glob.mjs: a verbatim copy of createGlobMatcher run over PATHS
    // (called with the path and its Node basename).
    #[rustfmt::skip]
    const COMPAT: &[(&str, &str)] = &[
        ("*.ts", "1110000100000000000000000001101000000"),
        ("**/*.ts", "1110000100000000000000000001101000000"),
        ("src/**/*.ts", "0110000100000000000000000000000000000"),
        ("src/*", "0100000100000000000000000000000001000"),
        ("*.{ts,tsx}", "1111100100000000000000000001101000000"),
        ("**/{a,b}/*.js", "0000000000000000000000010000000000000"),
        ("a?c", "0000000000100000000000000000000000011"),
        ("[ab]", "0000000000000000000000000000000000100"),
        ("a.b", "0000000000000000100000000000000000000"),
        ("**", "1111111111111111111111111111111111111"),
        ("*", "1111111111111111111111111111111111111"),
        ("a/**", "0000000000011110000000000000000010000"),
        ("a/**/b", "0000000000010110000000000000000000000"),
        ("./src/*.ts", "0100000100000000000000000000000000000"),
        ("src\\*.ts", "0100000100000000000000000000000000000"),
        ("{a,b", "0000000000000000000000000000000000000"),
        ("{}", "0000000000000000000000000000000000000"),
        ("{,a}", "0000000001000000000000000000000010000"),
        ("a{b}c", "0000000000100000000000000000000000000"),
        ("**/", "0000000000000000000000000000000011000"),
        ("**.ts", "1110000100000000000000000001101000000"),
        ("a**b", "0000000000010111110000000100000000000"),
        ("(x)", "0000000000000000001000000000000000000"),
        ("a+b", "0000000000000000010000000000000000000"),
        ("^a$", "0000000000000000000100000000000000000"),
        ("*/x", "0000000000000000000000000000000000000"),
        ("x/*/y", "0000000000000000000010000000000000000"),
        ("**/bar", "0000000000000000000000000000010000000"),
        ("bar", "0000000000000000000000000000010000000"),
        ("a/b", "0000000000010000000000000000000000000"),
        ("src/**", "0111000100000000000000000000000001000"),
        ("**/c.ts", "0010000000000000000000000000000000000"),
        ("{a,ab}", "0000000001000001000000000000000010000"),
        ("a/**/**/b", "0000000000010110000000000000000000000"),
        ("*.*", "1111111110000000100000110001101100000"),
        ("?", "0000000001011110000011000000000010000"),
        ("??", "0000000000000001000000000010000000000"),
        ("x/**/y", "0000000000000000000011000000000000000"),
        ("**/*", "1111111111111111111111111111111111111"),
        (".*", "0000010100000000000000000000000000000"),
        ("*.t?", "1110000100000000000000000001101000000"),
        ("{*.ts,README.md}", "0000000010000000000000000000000000000"),
        ("a/*/b", "0000000000000100000000000000000000000"),
    ];

    #[test]
    fn the_compat_matcher_agrees_with_the_typescript_on_the_whole_corpus() {
        let mut failures = Vec::new();
        for &(pattern, bits) in COMPAT {
            let glob = Glob::zcode(pattern).expect("compiles");
            let got: String = PATHS
                .iter()
                .map(|path| if glob.matches(path) { '1' } else { '0' })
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
        assert!(failures.is_empty(), "{}", failures.join("\n"));
    }

    #[test]
    fn node_basename_ignores_trailing_slashes() {
        assert_eq!(node_basename("a/b/c.ts"), "c.ts");
        assert_eq!(node_basename("a/"), "a");
        assert_eq!(node_basename("src//"), "src");
        assert_eq!(node_basename("plain"), "plain");
        assert_eq!(node_basename(""), "");
    }

    fn all(pattern: &str, matching: &[&str], not_matching: &[&str]) {
        let glob = Glob::new(pattern).unwrap_or_else(|err| panic!("{pattern}: {err}"));
        for path in matching {
            assert!(
                glob.matches(path),
                "{pattern:?} should match {path:?} ({})",
                glob.regex_source()
            );
        }
        for path in not_matching {
            assert!(
                !glob.matches(path),
                "{pattern:?} should not match {path:?} ({})",
                glob.regex_source()
            );
        }
    }

    #[test]
    fn stars_question_marks_and_globstars() {
        all(
            "*.rs",
            &["a.rs", ".rs", "x.y.rs"],
            &["src/a.rs", "a.rsx", "a.r"],
        );
        all(
            "**/*.rs",
            &["a.rs", "src/a.rs", "src/b/c.rs"],
            &["a.rsx", "src/a.txt"],
        );
        all(
            "src/**",
            &["src/a", "src/a/b", "src/"],
            &["src", "srcs/a", "x/src/a"],
        );
        all(
            "a/**/b",
            &["a/b", "a/x/b", "a/x/y/b"],
            &["ab", "a/b/c", "b"],
        );
        all("**/b", &["b", "a/b", "a/x/b"], &["ab", "b/c"]);
        all("**", &["", "a", "a/b/c"], &[]);
        all("a**b", &["ab", "a-b", "axxb"], &["a/b", "a/x/b"]);
        all("a?c", &["abc", "a.c"], &["ac", "a/c", "abbc"]);
        all("*", &["a", ".hidden", ""], &["a/b"]);
        all("x/*/y", &["x/q/y"], &["x/y", "x/q/r/y"]);
        all(
            "**/node_modules/**",
            &["node_modules/a", "p/node_modules/a/b"],
            &["node_modules", "p/node_module/a"],
        );
    }

    #[test]
    fn braces_nest_and_may_hold_wildcards() {
        all("{a,b}.txt", &["a.txt", "b.txt"], &["c.txt", "ab.txt"]);
        all("{a,{b,c}}x", &["ax", "bx", "cx"], &["dx", "x"]);
        all(
            "*.{ts,tsx}",
            &["a.ts", "a.tsx", "dir.ts"],
            &["a.js", "a.tsxx"],
        );
        all("a/{b,c/d}/e", &["a/b/e", "a/c/d/e"], &["a/c/e", "a/d/e"]);
        all("{*.ts,README.md}", &["a.ts", "README.md"], &["a.js"]);
        all("{,x}a", &["a", "xa"], &["ya"]);
        all("{a,**/b}", &["a", "b", "x/b", "x/y/b"], &["x/a"]);
        all("{a}", &["{a}"], &["a"]);
        all("{}", &["{}"], &[""]);
        all("{a,b", &["{a,b"], &["a", "b"]);
        all("a,b", &["a,b"], &["a", "b"]);
        all("{1..3}", &["{1..3}"], &["1", "2"]);
    }

    #[test]
    fn classes_escapes_and_negation() {
        all("[abc].rs", &["a.rs", "c.rs"], &["d.rs", "ab.rs", "/.rs"]);
        all("[a-c]x", &["ax", "bx", "cx"], &["dx", "-x"]);
        all("[!abc].rs", &["d.rs", "z.rs"], &["a.rs", "c.rs", "/.rs"]);
        all("[^abc].rs", &["d.rs"], &["b.rs"]);
        all("[]]x", &["]x"], &["x", "ax"]);
        all("[a-]x", &["ax", "-x"], &["bx"]);
        all("[\\]]x", &["]x"], &["ax"]);
        all("[", &["["], &["a"]);
        all("a[b", &["a[b"], &["ab"]);
        all("\\*.txt", &["*.txt"], &["a.txt"]);
        all("a\\?b", &["a?b"], &["axb"]);
        all("\\[a]", &["[a]"], &["a"]);
        all("a.b(c)+d", &["a.b(c)+d"], &["aXb(c)+d", "a.bc+d"]);
        all("!*.rs", &["a.txt", "src/a.rs"], &["a.rs"]);
        all("!!*.rs", &["a.rs"], &["a.txt"]);
        assert!(Glob::new("!*.rs").expect("compiles").is_negated());
        assert!(!Glob::new("!!*.rs").expect("compiles").is_negated());
    }

    #[test]
    fn case_and_base_name_options() {
        let insensitive = Glob::with_options(
            "*.RS",
            &GlobOptions {
                case_insensitive: true,
                ..GlobOptions::default()
            },
        )
        .expect("compiles");
        assert!(insensitive.matches("a.rs") && insensitive.matches("A.Rs"));
        assert!(!Glob::new("*.RS").expect("compiles").matches("a.rs"));
        let base = Glob::with_options(
            "*.rs",
            &GlobOptions {
                match_base: true,
                ..GlobOptions::default()
            },
        )
        .expect("compiles");
        assert!(base.matches("src/deep/a.rs") && !base.matches("src/deep/a.txt"));
        let with_slash = Glob::with_options(
            "src/*.rs",
            &GlobOptions {
                match_base: true,
                ..GlobOptions::default()
            },
        )
        .expect("compiles");
        assert!(
            !with_slash.matches("x/src/a.rs"),
            "a pattern with a slash is not matched on the base"
        );
    }

    #[test]
    fn bad_patterns_are_errors() {
        let err = Glob::new("[z-a]").expect_err("range out of order");
        assert!(
            err.to_string().starts_with("Invalid glob pattern: [z-a]"),
            "{err}"
        );
        assert!(matches!(
            search_files(
                Path::new("."),
                "  ",
                &SearchOptions::default(),
                &CancelToken::new()
            ),
            Err(GlobError::Empty)
        ));
        // A deeply nested brace cannot blow the stack; it degrades to literals.
        let nested = format!("{}a,b{}", "{".repeat(200), "}".repeat(200));
        assert!(Glob::new(&nested).is_ok());
    }

    fn touch(path: &Path, contents: &str, seconds_ago: u64) {
        fs::create_dir_all(path.parent().expect("parent")).expect("mkdir");
        fs::write(path, contents).expect("write");
        let file = fs::OpenOptions::new().write(true).open(path).expect("open");
        file.set_modified(SystemTime::now() - Duration::from_secs(seconds_ago))
            .expect("mtime");
    }

    fn tree(scratch: &Scratch) -> PathBuf {
        let root = scratch.path().join("proj");
        touch(&root.join("src/a.rs"), "a", 300);
        touch(&root.join("src/b.rs"), "b", 100);
        touch(&root.join("src/deep/c.rs"), "c", 200);
        touch(&root.join("README.md"), "r", 50);
        touch(&root.join(".git/config"), "g", 10);
        touch(&root.join("node_modules/pkg/index.js"), "n", 20);
        std::os::unix::fs::symlink(root.join("src/a.rs"), root.join("link.rs")).expect("symlink");
        std::os::unix::fs::symlink(root.join("src"), root.join("linkdir")).expect("symlink dir");
        root
    }

    fn relative_names(result: &SearchResult, root: &Path) -> Vec<String> {
        result
            .files
            .iter()
            .map(|path| {
                path.strip_prefix(root)
                    .expect("below root")
                    .to_string_lossy()
                    .into_owned()
            })
            .collect()
    }

    #[test]
    fn search_files_returns_newest_first_skips_vcs_and_symlinks_and_pages() {
        let scratch = Scratch::new("glob-search");
        let root = tree(&scratch);
        let cancel = CancelToken::new();
        let result =
            search_files(&root, "*.rs", &SearchOptions::default(), &cancel).expect("search");
        assert_eq!(
            relative_names(&result, &root),
            ["src/b.rs", "src/deep/c.rs", "src/a.rs"]
        );
        assert_eq!((result.total_matches, result.truncated), (3, false));
        let everything =
            search_files(&root, "**/*", &SearchOptions::default(), &cancel).expect("search");
        let names = relative_names(&everything, &root);
        assert_eq!(names.len(), 5, "{names:?}");
        assert!(
            names
                .iter()
                .all(|name| !name.starts_with(".git") && !name.starts_with("link"))
        );
        let page = SearchOptions {
            offset: 1,
            max_results: 1,
            ..SearchOptions::default()
        };
        let second = search_files(&root, "*.rs", &page, &cancel).expect("page");
        assert_eq!(relative_names(&second, &root), ["src/deep/c.rs"]);
        assert!(second.truncated);
        let last = SearchOptions {
            offset: 2,
            max_results: 5,
            ..SearchOptions::default()
        };
        assert!(
            !search_files(&root, "*.rs", &last, &cancel)
                .expect("page")
                .truncated
        );
        let scoped =
            search_files(&root, "src/*.rs", &SearchOptions::default(), &cancel).expect("search");
        assert_eq!(relative_names(&scoped, &root), ["src/b.rs", "src/a.rs"]);
        let not_dir = search_files(
            &root.join("README.md"),
            "*",
            &SearchOptions::default(),
            &cancel,
        );
        assert!(matches!(not_dir, Err(GlobError::NotADirectory(_))));
        assert!(
            search_files(
                &root.join("missing"),
                "*",
                &SearchOptions::default(),
                &cancel
            )
            .is_err()
        );
    }

    #[test]
    fn the_walker_honours_limits_ignore_rules_and_cancellation() {
        let scratch = Scratch::new("glob-walk");
        let root = tree(&scratch);
        let cancel = CancelToken::new();
        let mut seen = Vec::new();
        let summary = walk_files(&root, &WalkOptions::default(), &cancel, |entry| {
            seen.push(entry.relative.clone());
            WalkControl::Continue
        })
        .expect("walk");
        // Name order, the .git directory and both symbolic links left out.
        assert_eq!(
            seen,
            [
                "README.md",
                "node_modules/pkg/index.js",
                "src/a.rs",
                "src/b.rs",
                "src/deep/c.rs"
            ]
        );
        assert_eq!(
            (summary.files, summary.directories, summary.stopped),
            (5, 5, false)
        );
        let capped = WalkOptions {
            max_files: Some(2),
            ..WalkOptions::default()
        };
        let summary = walk_files(&root, &capped, &cancel, |_| WalkControl::Continue).expect("walk");
        assert_eq!((summary.files, summary.stopped), (2, true));
        let shallow = WalkOptions {
            max_depth: Some(1),
            ..WalkOptions::default()
        };
        let mut names = Vec::new();
        walk_files(&root, &shallow, &cancel, |entry| {
            names.push(entry.relative.clone());
            WalkControl::Continue
        })
        .expect("walk");
        assert!(
            names.contains(&"src/a.rs".to_string())
                && !names.contains(&"src/deep/c.rs".to_string())
        );
        let mut ignore = Ignore::new();
        ignore.add("node_modules/\n*.md\n").expect("rules");
        let hidden = WalkOptions {
            ignore: Some(Arc::new(ignore)),
            ..WalkOptions::default()
        };
        let mut names = Vec::new();
        walk_files(&root, &hidden, &cancel, |entry| {
            names.push(entry.relative.clone());
            WalkControl::Continue
        })
        .expect("walk");
        assert_eq!(names, ["src/a.rs", "src/b.rs", "src/deep/c.rs"]);
        let mut count = 0;
        let stopped = walk_files(&root, &WalkOptions::default(), &cancel, |_| {
            count += 1;
            WalkControl::Stop
        })
        .expect("walk");
        assert_eq!((count, stopped.stopped), (1, true));
        let token = CancelToken::new();
        token.cancel(CancelReason::User);
        let err = walk_files(&root, &WalkOptions::default(), &token, |_| {
            WalkControl::Continue
        })
        .expect_err("cancelled");
        assert!(err.is_cancelled());
    }
}
