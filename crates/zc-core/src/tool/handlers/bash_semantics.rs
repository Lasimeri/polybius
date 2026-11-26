//! Port of `apps/zcode-cli/packages/core/src/tool/handlers/bash-semantics.ts`: what a Bash
//! command means for the result path (how its exit status reads, whether it is expected to be
//! silent, whether it edits files with `sed -i`), the provider-visible clean-up of its output
//! and the permission-pattern matcher.
//!
//! Ported: `BashCommandClassification`, `BashPermissionMatcher`,
//! `prepareBashPermissionMatcherForCommand`, `isSedInPlaceBashCommand`, `isSilentBashCommand`,
//! `extractBashSearchText`, `isBashResultTruncated`, `stripClaudeCodeHintLines`,
//! `interpretBashReturnCode`, `isSemanticNonErrorInterpretation`, `isBashProviderErrorStatus`
//! and the private helpers they use.
//!
//! NOT YET PORTED (lane t2, stage 3, they need the read-only policy and the git runtime safety
//! files, which come with the shell parser): `isSearchOrReadBashCommand`,
//! `isBashReadOnlyCommand`, `isSimpleReadOnlyBashCommand`, `isRuntimeReadOnlyBashCommand`,
//! `hasBestEffortWritePattern`.
//!
//! Until the full shell parser lands, `bash_command_parser` reads the simple commands (one
//! command of literal words) exactly as the original does and reports every other command as
//! unparseable; the functions here give the original's answers for both: for a simple command
//! the same reading, for an unparseable one no semantic reading of exit status 1, not silent,
//! no `sed -i`, and a permission matcher that matches every pattern.
//!
//! `interpretBashReturnCode` takes a `Pick<ExecutionResult, ...>`; here that is
//! [`BashReturnCodeFacts`]. `isBashProviderErrorStatus` reads an untyped record, here a JSON
//! value.

use std::sync::OnceLock;

use serde_json::Value;
use zc_contracts::interfaces::execution_port::{
    ExecutionFailure, ExecutionFailureType, ExecutionResult, ExecutionStatus,
};
use zc_json::number::is_js_whitespace;
use zc_regex::JsRegex;

use super::bash_command_parser::{
    BashCommandOperator, analyze_bash_command, is_bash_command_permission_safe,
};
use super::bash_readonly_policy_callbacks::is_sed_in_place_option;

/// What kind of inspection a command performs.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct BashCommandClassification {
    /// It searches.
    pub is_search: bool,
    /// It reads.
    pub is_read: bool,
    /// It lists.
    pub is_list: bool,
}

/// Matches a permission pattern against the command it was prepared for.
pub type BashPermissionMatcher = Box<dyn Fn(&str) -> bool + Send + Sync>;

const BASH_SEMANTIC_NEUTRAL_COMMANDS: [&str; 6] = ["", ":", "echo", "false", "printf", "true"];
const BASH_SILENT_COMMANDS: [&str; 14] = [
    "cd", "chgrp", "chmod", "chown", "cp", "export", "ln", "mkdir", "mv", "rm", "rmdir", "touch",
    "unset", "wait",
];
const SEMANTIC_NON_ERROR_MESSAGES: [&str; 4] = [
    "Condition is false",
    "Files differ",
    "No matches found",
    "Some directories were inaccessible",
];
const SEMANTIC_NO_MATCH_COMMANDS: [&str; 4] = ["egrep", "fgrep", "grep", "rg"];

fn claude_code_hint_line_re() -> &'static JsRegex {
    static RE: OnceLock<JsRegex> = OnceLock::new();
    RE.get_or_init(|| {
        JsRegex::new(r"^[ \t]*<claude-code-hint\s+([^>]*?)\s*\/>[ \t]*$", "gm")
            .expect("the hint-line regex is valid")
    })
}

fn three_or_more_newlines_re() -> &'static JsRegex {
    static RE: OnceLock<JsRegex> = OnceLock::new();
    RE.get_or_init(|| JsRegex::new(r"\n{3,}", "g").expect("the newline regex is valid"))
}

/// The matcher a permission rule of the form `prefix:*` or a `*` wildcard is tested with. A
/// blank command matches nothing; a command that cannot be reduced to one plain simple command
/// (unparseable, several commands, assignments in front, redirections) matches every pattern,
/// so that a rule never lets it through by a partial match.
pub fn prepare_bash_permission_matcher_for_command(command: &str) -> BashPermissionMatcher {
    let trimmed = command.trim_matches(is_js_whitespace);
    if trimmed.is_empty() {
        return Box::new(|_| false);
    }

    let analysis = analyze_bash_command(command);
    if !is_bash_command_permission_safe(&analysis) || analysis.commands.len() != 1 {
        return Box::new(|_| true);
    }

    let command_part = &analysis.commands[0];
    if command_part.has_assignment_prefix || command_part.has_redirects {
        return Box::new(|_| true);
    }

    let normalized_command = command_part.argv.join(" ");
    if normalized_command.is_empty() {
        return Box::new(|_| false);
    }
    Box::new(move |pattern| matches_bash_permission_pattern(pattern, &normalized_command))
}

/// The command edits a file in place with `sed`.
pub fn is_sed_in_place_bash_command(command: &str) -> bool {
    let analysis = analyze_bash_command(command);
    if analysis.has_parse_errors {
        return false;
    }
    analysis.commands.iter().any(|command_part| {
        command_part.name == "sed"
            && command_part
                .argv
                .iter()
                .any(|word| is_sed_in_place_option(word))
    })
}

/// The command is expected to print nothing on success (`mkdir`, `cd`, `cp`, ...), allowing a
/// neutral fallback after `||`.
pub fn is_silent_bash_command(command: &str) -> bool {
    let analysis = analyze_bash_command(command);
    if analysis.has_parse_errors || analysis.has_unsupported_syntax || analysis.has_dynamic_words {
        return false;
    }
    if analysis.commands.is_empty() {
        return false;
    }

    let mut has_non_fallback_command = false;

    for command_part in &analysis.commands {
        let command_name = command_part.name.as_str();
        if command_name.is_empty() {
            continue;
        }
        if command_part.operator_before == Some(BashCommandOperator::Or)
            && BASH_SEMANTIC_NEUTRAL_COMMANDS.contains(&command_name)
        {
            continue;
        }

        has_non_fallback_command = true;
        if !BASH_SILENT_COMMANDS.contains(&command_name) {
            return false;
        }
    }

    has_non_fallback_command
}

/// The text a search over a Bash result looks at: stdout, then stderr on its own line.
pub fn extract_bash_search_text(stdout: Option<&str>, stderr: Option<&str>) -> String {
    let stdout = stdout.unwrap_or("");
    let stderr = stderr.unwrap_or("");
    if stderr.is_empty() {
        stdout.to_string()
    } else {
        format!("{stdout}\n{stderr}")
    }
}

/// The result has more than four lines on either stream.
pub fn is_bash_result_truncated(stdout: Option<&str>, stderr: Option<&str>) -> bool {
    line_count(stdout.unwrap_or("")) > 4 || line_count(stderr.unwrap_or("")) > 4
}

/// Removes the internal `<claude-code-hint ... />` lines from stdout (they must not reach the
/// provider) and folds the blank runs they leave to one empty line.
pub fn strip_claude_code_hint_lines(stdout: &str) -> String {
    if !stdout.contains("<claude-code-hint") {
        return stdout.to_string();
    }
    let stripped = claude_code_hint_line_re().replace(stdout, "");
    three_or_more_newlines_re().replace(&stripped, "\n\n")
}

/// The parts of an execution result that decide how its exit status reads.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct BashReturnCodeFacts<'a> {
    /// The structured failure.
    pub error: Option<&'a ExecutionFailure>,
    /// The exit code.
    pub exit_code: Option<i64>,
    /// The terminating signal.
    pub signal: Option<&'a str>,
    /// The status.
    pub status: ExecutionStatus,
}

impl<'a> From<&'a ExecutionResult> for BashReturnCodeFacts<'a> {
    fn from(result: &'a ExecutionResult) -> Self {
        BashReturnCodeFacts {
            error: result.error.as_ref(),
            exit_code: result.exit_code,
            signal: result.signal.as_deref(),
            status: result.status,
        }
    }
}

/// How the end of a command reads, or `None` for a plain success.
pub fn interpret_bash_return_code(
    command: &str,
    result: BashReturnCodeFacts<'_>,
) -> Option<String> {
    if result.error.map(|error| error.type_) == Some(ExecutionFailureType::OutputLimit) {
        return Some("Command stopped because output exceeded the configured limit".to_string());
    }
    match result.status {
        ExecutionStatus::TimedOut => return Some("Command timed out".to_string()),
        ExecutionStatus::Cancelled => return Some("Command was cancelled".to_string()),
        ExecutionStatus::SpawnError => return Some("Command failed to start".to_string()),
        ExecutionStatus::Completed | ExecutionStatus::Failed => {}
    }
    if let Some(exit_code) = result.exit_code.filter(|code| *code != 0) {
        let semantic = semantic_non_error_exit(command, exit_code);
        return Some(
            semantic
                .map(str::to_string)
                .unwrap_or_else(|| format!("Command exited with code {exit_code}")),
        );
    }
    result
        .signal
        .filter(|signal| !signal.is_empty())
        .map(|signal| format!("Command exited due to signal {signal}"))
}

/// The reading says the non-zero status is a normal answer (no match, files differ, ...).
pub fn is_semantic_non_error_interpretation(message: Option<&str>) -> bool {
    message.is_some_and(|message| SEMANTIC_NON_ERROR_MESSAGES.contains(&message))
}

/// A Bash output whose failure the provider must see as an error: status `failed`, a numeric
/// non-zero exit code, and no semantic non-error reading. `output` is any record (the original
/// reads untyped fields).
pub fn is_bash_provider_error_status(output: &Value) -> bool {
    if output.get("status").and_then(Value::as_str) != Some("failed") {
        return false;
    }
    match output.get("exitCode").and_then(Value::as_f64) {
        Some(code) if code != 0.0 => {}
        _ => return false,
    }
    !is_semantic_non_error_interpretation(
        output
            .get("returnCodeInterpretation")
            .and_then(Value::as_str),
    )
}

fn semantic_non_error_exit(command: &str, exit_code: i64) -> Option<&'static str> {
    if exit_code != 1 {
        return None;
    }
    let command_name = status_command_name_for_exit_one(command)?;
    semantic_exit_one_interpretation(&command_name)
}

fn status_command_name_for_exit_one(command: &str) -> Option<String> {
    let analysis = analyze_bash_command(command);
    if analysis.has_parse_errors || analysis.has_unsupported_syntax {
        return None;
    }
    let status_command = analysis.commands.last()?;

    // An earlier rg or grep on the line must not turn the 1 of a later test or exit into "No
    // matches found".
    if status_command.name == "git" {
        match git_semantic_subcommand_name(&status_command.argv) {
            Some("grep") => return Some("grep".to_string()),
            Some("diff") => return Some("diff".to_string()),
            _ => {}
        }
    }
    Some(status_command.name.clone())
}

fn semantic_exit_one_interpretation(command_name: &str) -> Option<&'static str> {
    if SEMANTIC_NO_MATCH_COMMANDS.contains(&command_name) {
        return Some("No matches found");
    }
    match command_name {
        "find" => Some("Some directories were inaccessible"),
        "diff" => Some("Files differ"),
        "test" | "[" => Some("Condition is false"),
        _ => None,
    }
}

fn git_semantic_subcommand_name(argv: &[String]) -> Option<&str> {
    let mut index = 1;
    while index < argv.len() {
        let arg = argv[index].as_str();
        if arg.starts_with('-') {
            if arg == "-C" || arg == "-c" {
                index += 1;
            }
            index += 1;
            continue;
        }
        return Some(arg);
    }
    None
}

fn matches_bash_permission_pattern(pattern: &str, command: &str) -> bool {
    if let Some(prefix) = permission_pattern_prefix(pattern) {
        return command == prefix || command.starts_with(&format!("{prefix} "));
    }
    wildcard_to_reg_exp(pattern).is_match(command)
}

fn permission_pattern_prefix(pattern: &str) -> Option<&str> {
    pattern.strip_suffix(":*")
}

fn wildcard_to_reg_exp(pattern: &str) -> JsRegex {
    let mut escaped = String::with_capacity(pattern.len() * 2);
    for character in pattern.chars() {
        match character {
            '.' | '+' | '?' | '^' | '$' | '{' | '}' | '(' | ')' | '|' | '[' | ']' | '\\' => {
                escaped.push('\\');
                escaped.push(character);
            }
            '*' => escaped.push_str(".*"),
            _ => escaped.push(character),
        }
    }
    JsRegex::new(&format!("^{escaped}$"), "").expect("an escaped wildcard is a valid regex")
}

fn line_count(value: &str) -> usize {
    if value.is_empty() {
        return 0;
    }
    value.split('\n').count()
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    // Expected values printed by the original: ./x js lanes/coord/bash_core_probe.ts. Rows whose
    // answer depends on the shell parser (silent commands, semantic exit 1) hold from stage 3 on
    // and are pinned here as the unparseable-command answers the interim parser gives.

    fn facts(
        status: ExecutionStatus,
        exit_code: Option<i64>,
        signal: Option<&'static str>,
        error: Option<&'static ExecutionFailure>,
    ) -> BashReturnCodeFacts<'static> {
        BashReturnCodeFacts {
            error,
            exit_code,
            signal,
            status,
        }
    }

    #[test]
    fn return_codes_read_as_the_original_reads_them() {
        static OUTPUT_LIMIT: OnceLock<ExecutionFailure> = OnceLock::new();
        let output_limit = OUTPUT_LIMIT.get_or_init(|| ExecutionFailure {
            type_: ExecutionFailureType::OutputLimit,
            message: "x".to_string(),
            cause: None,
        });
        let cases = [
            (
                "ls",
                facts(ExecutionStatus::Completed, Some(0), None, None),
                None,
            ),
            (
                "false",
                facts(ExecutionStatus::Failed, Some(1), None, None),
                Some("Command exited with code 1"),
            ),
            (
                "make",
                facts(ExecutionStatus::Failed, Some(2), None, None),
                Some("Command exited with code 2"),
            ),
            (
                "sleep 9",
                facts(ExecutionStatus::TimedOut, None, None, None),
                Some("Command timed out"),
            ),
            (
                "sleep 9",
                facts(ExecutionStatus::Cancelled, None, None, None),
                Some("Command was cancelled"),
            ),
            (
                "nope",
                facts(ExecutionStatus::SpawnError, None, None, None),
                Some("Command failed to start"),
            ),
            (
                "yes",
                facts(ExecutionStatus::Failed, Some(1), None, Some(output_limit)),
                Some("Command stopped because output exceeded the configured limit"),
            ),
            (
                "kill -9 $$",
                facts(ExecutionStatus::Failed, None, Some("SIGKILL"), None),
                Some("Command exited due to signal SIGKILL"),
            ),
            (
                "grep x f",
                facts(ExecutionStatus::Failed, Some(2), None, None),
                Some("Command exited with code 2"),
            ),
            (
                "rg x; exit 1",
                facts(ExecutionStatus::Failed, Some(1), None, None),
                Some("Command exited with code 1"),
            ),
        ];
        for (command, facts, expected) in cases {
            assert_eq!(
                interpret_bash_return_code(command, facts).as_deref(),
                expected,
                "{command}"
            );
        }
        // Exit status 1 of the probe's rows, read by the simple-command analysis exactly as
        // the original reads it. `[ -f x ]` and `cat f | grep x` are beyond that subset until
        // the full parser (stage 3): there they read "Condition is false" and "No matches
        // found", here a plain exit code.
        let exit_one = [
            ("grep x f", "No matches found"),
            ("rg x", "No matches found"),
            ("find / -name x", "Some directories were inaccessible"),
            ("diff a b", "Files differ"),
            ("test -f x", "Condition is false"),
            ("git diff --quiet", "Files differ"),
            ("git -C /r grep x", "No matches found"),
            ("rg x; exit 1", "Command exited with code 1"),
            ("[ -f x ]", "Command exited with code 1"),
            ("cat f | grep x", "Command exited with code 1"),
        ];
        for (command, expected) in exit_one {
            assert_eq!(
                interpret_bash_return_code(
                    command,
                    facts(ExecutionStatus::Failed, Some(1), None, None)
                )
                .as_deref(),
                Some(expected),
                "{command}"
            );
        }
        assert_eq!(
            semantic_exit_one_interpretation("rg"),
            Some("No matches found")
        );
        assert_eq!(
            semantic_exit_one_interpretation("["),
            Some("Condition is false")
        );
        assert_eq!(
            semantic_exit_one_interpretation("find"),
            Some("Some directories were inaccessible")
        );
        let argv = |words: &[&str]| words.iter().map(|w| w.to_string()).collect::<Vec<_>>();
        assert_eq!(
            git_semantic_subcommand_name(&argv(&["git", "-C", "/r", "grep", "x"])),
            Some("grep")
        );
        assert_eq!(
            git_semantic_subcommand_name(&argv(&["git", "--no-pager", "diff"])),
            Some("diff")
        );
        assert_eq!(git_semantic_subcommand_name(&argv(&["git", "-c"])), None);
    }

    #[test]
    fn provider_error_status_equals_the_original() {
        let cases = [
            (json!({ "status": "failed", "exitCode": 2 }), true),
            (json!({ "status": "failed", "exitCode": 0 }), false),
            (json!({ "status": "failed" }), false),
            (json!({ "status": "completed", "exitCode": 2 }), false),
            (
                json!({ "status": "failed", "exitCode": 1, "returnCodeInterpretation": "No matches found" }),
                false,
            ),
            (
                json!({ "status": "failed", "exitCode": 1, "returnCodeInterpretation": "Command exited with code 1" }),
                true,
            ),
            (
                json!({ "status": "failed", "exitCode": 1, "returnCodeInterpretation": "Files differ" }),
                false,
            ),
            (json!({ "status": "failed", "exitCode": "1" }), false),
            (json!({ "status": "timed_out", "exitCode": 1 }), false),
        ];
        for (output, expected) in cases {
            assert_eq!(is_bash_provider_error_status(&output), expected, "{output}");
        }
    }

    #[test]
    fn hint_lines_are_stripped_as_the_original_strips_them() {
        let cases = [
            ("plain\n", "plain\n"),
            ("a\n<claude-code-hint v=\"1\" />\nb\n", "a\n\nb\n"),
            (
                "a\n\n  <claude-code-hint type=\"x\" value=\"y\"/>  \n\n\nb",
                "a\n\nb",
            ),
            ("<claude-code-hint x />", ""),
            ("<claude-code-hint/>\nkeep", "<claude-code-hint/>\nkeep"),
            (
                "a <claude-code-hint x /> b\n",
                "a <claude-code-hint x /> b\n",
            ),
            (
                "a\n\n\n\nb with <claude-code-hint",
                "a\n\nb with <claude-code-hint",
            ),
            (
                "x\n\t<claude-code-hint  k=1   />\t\ny\n\n\n\nz",
                "x\n\ny\n\nz",
            ),
        ];
        for (input, expected) in cases {
            assert_eq!(strip_claude_code_hint_lines(input), expected, "{input:?}");
        }
    }

    #[test]
    fn silent_commands_and_sed_edits_equal_the_original_in_the_simple_subset() {
        // Original: mkdir a, `mkdir a && cd a` and `mkdir a || true` are silent; the two lists
        // are beyond the simple subset here (stage 3) and read as not silent.
        assert!(is_silent_bash_command("mkdir a"));
        assert!(is_silent_bash_command("cd /"));
        for command in [
            "mkdir a && cd a",
            "mkdir a || true",
            "ls",
            "cp a b; echo done",
            "",
            "rm -rf $X",
            "touch a | cat",
        ] {
            assert!(!is_silent_bash_command(command), "{command}");
        }
        assert!(is_sed_in_place_bash_command("sed -i s/a/b/ f"));
        assert!(is_sed_in_place_bash_command("sed --in-place=.bak s/a/b/ f"));
        assert!(!is_sed_in_place_bash_command("sed s/a/b/ f"));
        assert!(is_semantic_non_error_interpretation(Some("Files differ")));
        assert!(!is_semantic_non_error_interpretation(None));
    }

    #[test]
    fn the_permission_matcher_and_its_patterns() {
        assert!(!prepare_bash_permission_matcher_for_command("   ")("ls:*"));
        assert!(prepare_bash_permission_matcher_for_command("ls | wc")(
            "anything"
        ));
        let simple = prepare_bash_permission_matcher_for_command("git log --oneline");
        assert!(simple("git log:*") && simple("git *") && !simple("git status:*"));
        assert!(matches_bash_permission_pattern(
            "git log:*",
            "git log --oneline"
        ));
        assert!(matches_bash_permission_pattern("git log:*", "git log"));
        assert!(!matches_bash_permission_pattern("git log:*", "git logx"));
        assert!(matches_bash_permission_pattern(
            "npm run *",
            "npm run build"
        ));
        assert!(!matches_bash_permission_pattern("a.c", "abc"));
        assert!(matches_bash_permission_pattern("(x)|[y]", "(x)|[y]"));
    }

    #[test]
    fn search_text_and_truncation() {
        assert_eq!(extract_bash_search_text(Some("o"), Some("")), "o");
        assert_eq!(extract_bash_search_text(None, Some("e")), "\ne");
        assert!(is_bash_result_truncated(Some("1\n2\n3\n4\n5"), None));
        assert!(!is_bash_result_truncated(Some("1\n2\n3\n4"), Some("")));
    }
}
