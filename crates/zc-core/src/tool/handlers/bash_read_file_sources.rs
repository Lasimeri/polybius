//! Port of `apps/zcode-cli/packages/core/src/tool/handlers/bash-read-file-sources.ts` (275
//! lines): which files a read-only Bash command printed, so the read-file state can be
//! back-filled as if the model had used Read. Only plain `cat`, `head`, `tail`, `sed -n Np` /
//! `sed -n N,Mp` and (alone) `grep` of one concrete path count; anything with a pipe or a
//! redirect, anything not permission-safe, and any unknown flag answers no source.
//!
//! Differences: line numbers are `i64` (the original's `Number(...)` of a digit string; a digit
//! string beyond `i64` saturates where JavaScript would go on in floating point). Every pattern
//! of the original is a `zc_regex` expression.

use std::sync::OnceLock;

use zc_regex::JsRegex;

use crate::tool::handlers::bash_command_parser::{
    BashCommandInvocation, analyze_bash_command, is_bash_command_permission_safe,
};

const DEFAULT_HEAD_LINES: i64 = 10;
const DEFAULT_TAIL_LINES: i64 = 10;

const GREP_ALLOWED_LONG_FLAGS: [&str; 12] = [
    "--line-number",
    "--ignore-case",
    "--word-regexp",
    "--line-regexp",
    "--extended-regexp",
    "--fixed-strings",
    "--basic-regexp",
    "--perl-regexp",
    "--with-filename",
    "--no-filename",
    "--color=never",
    "--color=auto",
];

fn regex(slot: &'static OnceLock<JsRegex>, pattern: &str) -> &'static JsRegex {
    slot.get_or_init(|| JsRegex::new(pattern, "").expect("the pattern is a valid expression"))
}

fn sed_range_print_re() -> &'static JsRegex {
    static SLOT: OnceLock<JsRegex> = OnceLock::new();
    regex(&SLOT, r"^(\d+),(\d+)p$")
}

fn sed_single_print_re() -> &'static JsRegex {
    static SLOT: OnceLock<JsRegex> = OnceLock::new();
    regex(&SLOT, r"^(\d+)p$")
}

fn simple_ignored_command_re() -> &'static JsRegex {
    static SLOT: OnceLock<JsRegex> = OnceLock::new();
    regex(&SLOT, r"^\s*(echo|printf|true|:)\b")
}

fn grep_short_flags_re() -> &'static JsRegex {
    static SLOT: OnceLock<JsRegex> = OnceLock::new();
    regex(&SLOT, r"^-[niwxEFGPHh]+$")
}

fn grep_context_short_re() -> &'static JsRegex {
    static SLOT: OnceLock<JsRegex> = OnceLock::new();
    regex(&SLOT, r"^-[ABC]\d+$")
}

fn grep_context_long_re() -> &'static JsRegex {
    static SLOT: OnceLock<JsRegex> = OnceLock::new();
    regex(&SLOT, r"^--(?:after-context|before-context|context)=\d+$")
}

fn pipe_or_redirect_re() -> &'static JsRegex {
    static SLOT: OnceLock<JsRegex> = OnceLock::new();
    regex(&SLOT, r"[|<>]")
}

fn head_n_count_re() -> &'static JsRegex {
    static SLOT: OnceLock<JsRegex> = OnceLock::new();
    regex(&SLOT, r"^-n\d+$")
}

fn dash_count_re() -> &'static JsRegex {
    static SLOT: OnceLock<JsRegex> = OnceLock::new();
    regex(&SLOT, r"^-\d+$")
}

fn glob_chars_re() -> &'static JsRegex {
    static SLOT: OnceLock<JsRegex> = OnceLock::new();
    regex(&SLOT, r"[*?[{]")
}

fn digits_re() -> &'static JsRegex {
    static SLOT: OnceLock<JsRegex> = OnceLock::new();
    regex(&SLOT, r"^\d+$")
}

/// `Number(digits)` of a digit string.
fn number(digits: &str) -> i64 {
    digits.parse().unwrap_or(i64::MAX)
}

/// `BashReadFileSource`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct BashReadFileSource {
    pub file_path: String,
    pub start_line: Option<i64>,
    pub end_line: Option<i64>,
    pub tail_lines: Option<i64>,
    pub requires_exit_zero: Option<bool>,
}

/// `SelectedReadContent`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SelectedReadContent {
    pub content: String,
    pub offset: Option<i64>,
    pub limit: Option<i64>,
}

/// `collectBashReadFileSources(command)`.
pub fn collect_bash_read_file_sources(command: &str) -> Vec<BashReadFileSource> {
    if pipe_or_redirect_re().is_match(command) {
        return Vec::new();
    }
    let analysis = analyze_bash_command(command);
    if !is_bash_command_permission_safe(&analysis) || analysis.has_redirects {
        return Vec::new();
    }
    if analysis.commands.is_empty() {
        return Vec::new();
    }

    let single = analysis.commands.len() == 1;
    let mut sources = Vec::new();
    for command_part in &analysis.commands {
        let source = parse_sed_print_source(command_part)
            .or_else(|| parse_cat_source(command_part))
            .or_else(|| parse_head_source(command_part))
            .or_else(|| parse_tail_source(command_part))
            .or_else(|| {
                if single {
                    parse_grep_source(command_part)
                } else {
                    None
                }
            });
        if let Some(source) = source {
            sources.push(source);
            continue;
        }
        if !single && simple_ignored_command_re().is_match(&command_part.command_text) {
            continue;
        }
        return Vec::new();
    }
    sources
}

/// `selectReadContent(content, source)`.
pub fn select_read_content(
    content: &str,
    source: &BashReadFileSource,
) -> Option<SelectedReadContent> {
    if let Some(tail_lines) = source.tail_lines {
        let mut lines: Vec<&str> = content.split('\n').collect();
        if lines.last() == Some(&"") {
            lines.pop();
        }
        if lines.is_empty() {
            return None;
        }
        let count = lines.len() as i64;
        let limit = tail_lines.min(count);
        let offset = count - limit + 1;
        return Some(SelectedReadContent {
            content: lines[(offset - 1) as usize..].join("\n"),
            offset: Some(offset),
            limit: Some(limit),
        });
    }

    let Some(start_line) = source.start_line else {
        return Some(SelectedReadContent {
            content: content.to_string(),
            offset: None,
            limit: None,
        });
    };

    let lines: Vec<&str> = content.split('\n').collect();
    let start = start_line.max(1);
    let end = start.max(source.end_line.unwrap_or(start));
    let count = lines.len() as i64;
    if start > count {
        return None;
    }
    let to = end.min(count);
    Some(SelectedReadContent {
        content: lines[(start - 1) as usize..to as usize].join("\n"),
        offset: Some(start),
        limit: Some(end - start + 1),
    })
}

/// `parseCatSource(commandPart)`.
fn parse_cat_source(command_part: &BashCommandInvocation) -> Option<BashReadFileSource> {
    let argv = &command_part.argv;
    if argv.first().map(String::as_str) != Some("cat") {
        return None;
    }
    let mut file_path: Option<&str> = None;
    for arg in &argv[1..] {
        if arg.starts_with('-') {
            if arg != "-n" && arg != "--number" {
                return None;
            }
            continue;
        }
        if file_path.is_some() {
            return None;
        }
        file_path = Some(arg);
    }
    let file_path = concrete_file_path(file_path)?;
    Some(BashReadFileSource {
        file_path: file_path.to_string(),
        ..Default::default()
    })
}

/// `parseHeadSource(commandPart)`.
fn parse_head_source(command_part: &BashCommandInvocation) -> Option<BashReadFileSource> {
    let (count, file_path) = parse_head_tail_count(&command_part.argv, DEFAULT_HEAD_LINES)?;
    if command_part.argv.first().map(String::as_str) != Some("head") {
        return None;
    }
    Some(BashReadFileSource {
        file_path,
        start_line: Some(1),
        end_line: Some(count),
        ..Default::default()
    })
}

/// `parseTailSource(commandPart)`.
fn parse_tail_source(command_part: &BashCommandInvocation) -> Option<BashReadFileSource> {
    let (count, file_path) = parse_head_tail_count(&command_part.argv, DEFAULT_TAIL_LINES)?;
    if command_part.argv.first().map(String::as_str) != Some("tail") {
        return None;
    }
    Some(BashReadFileSource {
        file_path,
        tail_lines: Some(count),
        ..Default::default()
    })
}

/// `parseHeadTailCount(argv, defaultCount)`: `(count, filePath)`.
fn parse_head_tail_count(argv: &[String], default_count: i64) -> Option<(i64, String)> {
    let mut count: Option<i64> = None;
    let mut file_path: Option<&str> = None;
    let mut index = 1;
    while index < argv.len() {
        let arg = argv[index].as_str();
        if arg == "-n" || arg == "--lines" {
            index += 1;
            let value = argv.get(index).map(String::as_str);
            count = Some(number(positive_integer_string(value)?));
            index += 1;
            continue;
        }
        if let Some(value) = arg.strip_prefix("--lines=") {
            count = Some(number(positive_integer_string(Some(value))?));
            index += 1;
            continue;
        }
        if head_n_count_re().is_match(arg) {
            count = Some(number(&arg[2..]));
            index += 1;
            continue;
        }
        if dash_count_re().is_match(arg) {
            count = Some(number(&arg[1..]));
            index += 1;
            continue;
        }
        if arg.starts_with('-') {
            return None;
        }
        if file_path.is_some() {
            return None;
        }
        file_path = Some(arg);
        index += 1;
    }
    let file_path = concrete_file_path(file_path)?;
    Some((count.unwrap_or(default_count), file_path.to_string()))
}

/// `parseSedPrintSource(commandPart)`.
fn parse_sed_print_source(command_part: &BashCommandInvocation) -> Option<BashReadFileSource> {
    let argv = &command_part.argv;
    if argv.first().map(String::as_str) != Some("sed") {
        return None;
    }
    let mut quiet = false;
    let mut expression: Option<&str> = None;
    let mut file_path: Option<&str> = None;

    for arg in &argv[1..] {
        if arg.starts_with('-') {
            if arg.starts_with("--") {
                if arg == "--in-place" || arg.starts_with("--in-place=") {
                    return None;
                }
                if arg == "--expression" {
                    return None;
                }
                if arg == "--quiet" || arg == "--silent" {
                    quiet = true;
                }
            } else {
                if arg.contains('i') {
                    return None;
                }
                if arg == "-e" {
                    return None;
                }
                if arg.contains('n') {
                    quiet = true;
                }
            }
            continue;
        }
        if expression.is_none() {
            expression = Some(arg);
        } else if file_path.is_none() {
            file_path = Some(arg);
        } else {
            return None;
        }
    }

    let expression = expression?;
    if !quiet {
        return None;
    }
    let file_path = concrete_file_path(file_path)?.to_string();
    if let Some(captures) = sed_range_print_re().captures(expression) {
        return Some(BashReadFileSource {
            file_path,
            start_line: Some(number(captures.get(1)?.as_str())),
            end_line: Some(number(captures.get(2)?.as_str())),
            ..Default::default()
        });
    }
    let captures = sed_single_print_re().captures(expression)?;
    let line = number(captures.get(1)?.as_str());
    Some(BashReadFileSource {
        file_path,
        start_line: Some(line),
        end_line: Some(line),
        ..Default::default()
    })
}

/// `parseGrepSource(commandPart)`.
fn parse_grep_source(command_part: &BashCommandInvocation) -> Option<BashReadFileSource> {
    let argv = &command_part.argv;
    if !matches!(
        argv.first().map(String::as_str),
        Some("grep" | "egrep" | "fgrep")
    ) {
        return None;
    }
    let mut pattern: Option<&str> = None;
    let mut file_path: Option<&str> = None;

    let mut index = 1;
    while index < argv.len() {
        let arg = argv[index].as_str();
        if arg.starts_with('-') && arg != "-" {
            if arg == "-A" || arg == "-B" || arg == "-C" {
                index += 1;
                non_negative_integer_string(argv.get(index).map(String::as_str))?;
                index += 1;
                continue;
            }
            if grep_context_short_re().is_match(arg)
                || grep_context_long_re().is_match(arg)
                || grep_short_flags_re().is_match(arg)
                || GREP_ALLOWED_LONG_FLAGS.contains(&arg)
            {
                index += 1;
                continue;
            }
            return None;
        }
        if pattern.is_none() {
            pattern = Some(arg);
        } else if file_path.is_none() {
            file_path = Some(arg);
        } else {
            return None;
        }
        index += 1;
    }

    pattern?;
    let file_path = concrete_file_path(file_path)?;
    if glob_chars_re().is_match(file_path) {
        return None;
    }
    Some(BashReadFileSource {
        file_path: file_path.to_string(),
        requires_exit_zero: Some(true),
        ..Default::default()
    })
}

/// `isConcreteFilePath(value)`.
fn concrete_file_path(value: Option<&str>) -> Option<&str> {
    value.filter(|value| !value.is_empty() && *value != "-")
}

/// `isPositiveIntegerString(value)`.
fn positive_integer_string(value: Option<&str>) -> Option<&str> {
    value.filter(|value| digits_re().is_match(value) && number(value) > 0)
}

/// `isNonNegativeIntegerString(value)`.
fn non_negative_integer_string(value: Option<&str>) -> Option<&str> {
    value.filter(|value| digits_re().is_match(value))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn describe(command: &str) -> String {
        collect_bash_read_file_sources(command)
            .iter()
            .map(|source| {
                format!(
                    "{}|{:?}|{:?}|{:?}|{:?}",
                    source.file_path,
                    source.start_line,
                    source.end_line,
                    source.tail_lines,
                    source.requires_exit_zero
                )
            })
            .collect::<Vec<_>>()
            .join(";")
    }

    /// lanes/t7/bash_read_probe.ts, lines `src*`.
    #[test]
    fn the_sources_answer_as_the_original() {
        assert_eq!(describe("cat a.txt"), "a.txt|None|None|None|None");
        assert_eq!(
            describe("head -n 5 a.txt"),
            "a.txt|Some(1)|Some(5)|None|None"
        );
        assert_eq!(describe("tail -20 a.txt"), "a.txt|None|None|Some(20)|None");
        assert_eq!(
            describe("sed -n 3,7p a.txt"),
            "a.txt|Some(3)|Some(7)|None|None"
        );
        assert_eq!(
            describe("sed -n 4p a.txt"),
            "a.txt|Some(4)|Some(4)|None|None"
        );
        assert_eq!(
            describe("grep -n foo a.txt"),
            "a.txt|None|None|None|Some(true)"
        );
        assert_eq!(describe("cat a.txt | head"), "");
        assert_eq!(describe("sed -i 3p a.txt"), "");
        assert_eq!(
            describe("echo hi && cat a.txt"),
            "a.txt|None|None|None|None"
        );
        assert_eq!(describe("grep foo a.txt && cat b.txt"), "");
        assert_eq!(describe("grep foo *.txt"), "");
    }

    #[test]
    fn the_selection_answers_as_the_original() {
        let tail = BashReadFileSource {
            file_path: "f".to_string(),
            tail_lines: Some(2),
            ..Default::default()
        };
        assert_eq!(
            select_read_content("a\nb\nc\n", &tail),
            Some(SelectedReadContent {
                content: "b\nc".to_string(),
                offset: Some(2),
                limit: Some(2)
            })
        );
        let range = BashReadFileSource {
            file_path: "f".to_string(),
            start_line: Some(2),
            end_line: Some(9),
            ..Default::default()
        };
        assert_eq!(
            select_read_content("a\nb\nc", &range),
            Some(SelectedReadContent {
                content: "b\nc".to_string(),
                offset: Some(2),
                limit: Some(8)
            })
        );
        let past = BashReadFileSource {
            file_path: "f".to_string(),
            start_line: Some(5),
            ..Default::default()
        };
        assert_eq!(select_read_content("a", &past), None);
    }
}
