//! Port of `apps/zcode-cli/packages/core/src/tool/handlers/bash-semantics.ts`: what a Bash
//! command means for the result path (how its exit status reads, whether it is expected to be
//! silent, whether it edits files with `sed -i`), the provider-visible clean-up of its output
//! and the permission-pattern matcher.
//!
//! The whole file is ported. `interpretBashReturnCode` takes a `Pick<ExecutionResult, ...>`;
//! here that is [`BashReturnCodeFacts`]. `isBashProviderErrorStatus` reads an untyped record,
//! here a JSON value.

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
use super::bash_git_runtime_safety::{
    BashReadonlyRuntimeContext, analysis_contains_git_and_directory_change,
    analysis_contains_git_command, is_git_runtime_context_unsafe,
};
use super::bash_readonly_policy::{
    evaluate_bash_readonly_policy, has_known_bash_write_option, is_sed_in_place_option,
};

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

const BASH_SEARCH_COMMANDS: [&str; 9] = [
    "ag", "ack", "egrep", "fgrep", "grep", "locate", "rg", "which", "whereis",
];
const BASH_READ_COMMANDS: [&str; 17] = [
    "awk", "cat", "cut", "file", "head", "jq", "less", "more", "sed", "sort", "stat", "strings",
    "tail", "tr", "uniq", "wc", "yq",
];
const BASH_LIST_COMMANDS: [&str; 4] = ["du", "find", "ls", "tree"];
const BASH_SEMANTIC_NEUTRAL_COMMANDS: [&str; 6] = ["", ":", "echo", "false", "printf", "true"];

/// Whether the command only searches, reads or lists (for the collapsed tool row).
pub fn is_search_or_read_bash_command(command: &str) -> BashCommandClassification {
    let empty = BashCommandClassification::default();
    let analysis = analyze_bash_command(command);
    if analysis.has_parse_errors || analysis.has_unsupported_syntax || analysis.has_dynamic_words {
        return empty;
    }
    if analysis.commands.is_empty() {
        return empty;
    }
    let mut result = BashCommandClassification::default();
    let mut has_non_neutral_command = false;
    for command_part in &analysis.commands {
        if command_part.has_assignment_prefix || has_known_bash_write_option(command_part) {
            return empty;
        }
        let name = command_part.name.as_str();
        if BASH_SEMANTIC_NEUTRAL_COMMANDS.contains(&name) {
            continue;
        }
        has_non_neutral_command = true;
        let is_search = BASH_SEARCH_COMMANDS.contains(&name);
        let is_read = BASH_READ_COMMANDS.contains(&name);
        let is_list = BASH_LIST_COMMANDS.contains(&name);
        if !is_search && !is_read && !is_list {
            return empty;
        }
        result.is_search |= is_search;
        result.is_read |= is_read;
        result.is_list |= is_list;
    }
    if !has_non_neutral_command {
        return empty;
    }
    result
}

/// `isBashReadOnlyCommand`: the runtime check without a context.
pub fn is_bash_read_only_command(command: &str) -> bool {
    is_runtime_read_only_bash_command(command, None)
}

/// One plain simple command that the read-only policy allows.
pub fn is_simple_read_only_bash_command(command: &str) -> bool {
    let analysis = analyze_bash_command(command);
    if !is_bash_command_permission_safe(&analysis) || analysis.commands.len() != 1 {
        return false;
    }
    let command_part = &analysis.commands[0];
    !command_part.argv.is_empty() && evaluate_bash_readonly_policy(command_part) == Some(true)
}

/// Every command of the line is read-only by the policy (and git does not run in an untrusted
/// repository or after a directory change): such a command needs no approval.
pub fn is_runtime_read_only_bash_command(
    command: &str,
    context: Option<&BashReadonlyRuntimeContext>,
) -> bool {
    let analysis = analyze_bash_command(command);
    if !is_bash_command_permission_safe(&analysis) || analysis.commands.is_empty() {
        return false;
    }
    if analysis_contains_git_and_directory_change(&analysis.commands) {
        return false;
    }
    if analysis_contains_git_command(&analysis.commands) && is_git_runtime_context_unsafe(context) {
        return false;
    }
    let mut has_read_only_command = false;
    for command_part in &analysis.commands {
        if has_known_bash_write_option(command_part) {
            return false;
        }
        match evaluate_bash_readonly_policy(command_part) {
            Some(true) => has_read_only_command = true,
            Some(false) | None => return false,
        }
    }
    has_read_only_command
}

/// A command of the line has a known writing option (`sed -i`, `find -delete`, ...).
pub fn has_best_effort_write_pattern(command: &str) -> bool {
    let analysis = analyze_bash_command(command);
    if analysis.has_parse_errors {
        return false;
    }
    analysis.commands.iter().any(has_known_bash_write_option)
}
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
        // Exit status 1 of the probe's rows (lanes/coord/bash_core_probe.ts), as the original
        // reads it.
        let exit_one = [
            ("grep x f", "No matches found"),
            ("rg x", "No matches found"),
            ("find / -name x", "Some directories were inaccessible"),
            ("diff a b", "Files differ"),
            ("test -f x", "Condition is false"),
            ("git diff --quiet", "Files differ"),
            ("git -C /r grep x", "No matches found"),
            ("rg x; exit 1", "Command exited with code 1"),
            ("[ -f x ]", "Condition is false"),
            ("cat f | grep x", "No matches found"),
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
    fn silent_commands_and_sed_edits_equal_the_original() {
        // Original (lanes/coord/bash_core_probe.ts): these four are silent.
        for command in ["mkdir a", "cd /", "mkdir a && cd a", "mkdir a || true"] {
            assert!(is_silent_bash_command(command), "{command}");
        }
        for command in ["ls", "cp a b; echo done", "", "rm -rf $X", "touch a | cat"] {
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

#[cfg(test)]
mod readonly_table_tests {
    use super::super::bash_readonly_policy_commands::{
        READONLY_ALLOW_ANY_ARG_COMMANDS, READONLY_COMMAND_POLICIES,
        git_readonly_subcommand_policies, readonly_multiword_command_policies,
    };
    use super::*;

    /// Suffixes crossed with every command prefix of the policy tables (after the empty
    /// suffix); lanes/t2/readonly_probe.ts reads this block. Escapes: `\\` one backslash, `\n`
    /// line feed, `\t` tab, `\s` space; any other backslash stays.
    const READONLY_SUFFIXES: &str = r##"
\s-x
\s--help
\s--version
\s-n\s5
\s-n5
\s-5
\s-la
\s-la\s/some/dir
\sa\sb
\s--\s-x
\s>\sf
\s>>\sf
\s2>/dev/null
\s2>&1
\s<\sf
\s|\swc\s-l
\s&&\spwd
\s;\srm\s-f\sx
\s$HOME
\s"$x"
\s$(pwd)
\s'a\sb'
\s*.rs
\s-e\sx
\s-f\sx
\s-i
\s-o\sout
\s--format=%G
\s-c\sx
\s-C\s/x
\s--output=f
\s-delete
\s-exec\scat\s{}\s\;
\s+%s
\s0101
\s--watch
\s-w
\saux
\s-e
\s-v
\s-k\sfoo
\s/some/file
\s-I\s{}\secho
\secho
\srm
\s-d\s,
\s--sort=-committerdate
\s--sort\s-committerdate
\s-l
\snew-name
\s--list
\sshow
\sexpire
\s-n\sorigin
\sorigin
\s--json\sx
\s--repo\sa/b/c
\shttps://example.invalid/x
\s-H\sx
\sx@y
\s.name
\s$ENV
\s--indent\s2
\s1w\sout
\s1,5p
\s-s\s1
\sstate\slistening
\sdst\sexample.com
\s-t\s1
\s1\s-eq\s2
\sa\s-eq\sb
\s[
\s{a,b}
\s--color=always
\s-abc
\s-n=5
"##;

    /// Whole command lines of the table (after the crossed rows).
    const READONLY_CASES: &str = r##"
ls -la | head -n 3
cat f | grep x | sort | uniq -c
git status && git diff --stat
git log --oneline -5
git -C /x status
git --no-pager log
git -c x=y log
git --paginate status
git -cfoo log
cd /x && git status
cd /x && grep -r foo .
cd a b
command ls
command -p ls
command -- ls
command -x ls
builtin cd /x
noglob ls *
LANG=C ls
FOO=bar ls
TZ=UTC date
echo $(cat f)
ls > /dev/null 2>&1
ls >& 2
cat < /dev/tcp/host/80
cat //host/share
ls \\\\host\\share
docker ps
docker ps -H x
docker ps -aH
docker images
docker inspect x
docker logs -f x
ip addr
node -v
python3 --version
history
history 10
history -c
arch
arch -h
ifconfig eth0
ifconfig 1
printf '%s\n' a
printf '%d\n' 5
printf '%d\n' x
printf -v x y
printf -- '%s' a
printf '%b' '\x41'
find . -name x -delete
find . -type f -exec cat {} \;
find . -newermt 2020 -name x
tree -o out
tree -Co out
sed -i s/a/b/ f
sed -n 1,5p f
sed -e 1w f
xargs -n 1 echo
xargs rm
xargs -- echo
head -5 f
tail -n +5 f
wc -l
pwd
pwd -P
true
alias
gh pr list
gh pr list --repo a/b
gh pr list --repo a/b/c
gh api /x
gh search code foo
hostname
hostname -f
hostname newname
[ -f x ]
[[ -f x ]]
test -n x
test -v x
uniq
sort -o out f
grep -rn foo src
grep -e -x foo
rg -n foo
rg --pre cat foo
fd -x rm
jq -r .x f
jq -n env
awk '{print}' f
less f
yq .x f
ls; pwd
ls & pwd
(ls)
{ ls; }
x=1
:
echo hi
echo hi > f
ps aux
ps -ef
date +%s
date 0101
man ls
man ./x.1
man -k foo/bar
lsof -i @example.com
lsof -i@10.0.0.1
lsof +m
tput clear
tput cols
tput -S
ss state listening
ss dst example.com
git branch
git branch new
git branch --list x
git tag v1
git tag -l v1
git tag --merged main
git reflog
git reflog expire
git remote
git remote -v
git remote add x y
git remote show -n origin
git remote show origin
git ls-remote
git ls-remote origin
git log --format=%G?
git show --pretty=format:%GS
git config --get user.name
git stash list
git stash show -p
git worktree list
git blame -L 1,5 f
git diff HEAD~1 -- src
git log -n 5 --author=x
git log -5
git grep -n foo
"##;

    fn decode_line(line: &str) -> String {
        let chars: Vec<char> = line.chars().collect();
        let mut out = String::new();
        let mut i = 0;
        while i < chars.len() {
            if chars[i] == '\\' && i + 1 < chars.len() {
                let replacement = match chars[i + 1] {
                    '\\' => Some('\\'),
                    'n' => Some('\n'),
                    't' => Some('\t'),
                    's' => Some(' '),
                    _ => None,
                };
                if let Some(c) = replacement {
                    out.push(c);
                    i += 2;
                    continue;
                }
            }
            out.push(chars[i]);
            i += 1;
        }
        out
    }

    fn block(text: &str) -> Vec<String> {
        text.split('\n')
            .filter(|line| !line.is_empty())
            .map(decode_line)
            .collect()
    }

    /// The rows of lanes/t2/readonly_probe.ts, in its order.
    fn inputs() -> Vec<String> {
        let mut prefixes: Vec<&str> = READONLY_COMMAND_POLICIES
            .iter()
            .map(|(name, _)| *name)
            .collect();
        prefixes.extend(git_readonly_subcommand_policies().map(|(name, _)| *name));
        prefixes.extend(readonly_multiword_command_policies().map(|(name, _)| *name));
        prefixes.extend(READONLY_ALLOW_ANY_ARG_COMMANDS);
        let mut suffixes = vec![String::new()];
        suffixes.extend(block(READONLY_SUFFIXES));
        let mut rows = Vec::new();
        for prefix in &prefixes {
            for suffix in &suffixes {
                rows.push(format!("{prefix}{suffix}"));
            }
        }
        rows.extend(block(READONLY_CASES));
        rows
    }

    fn fnv(text: &str) -> String {
        let mut hash: u32 = 0x811c_9dc5;
        for unit in text.encode_utf16() {
            hash ^= unit as u32;
            hash = hash.wrapping_mul(0x0100_0193);
        }
        format!("{hash:08x}")
    }

    /// `./x js lanes/t2/readonly_probe.ts`: row count and FNV-1a 32 over the row codes joined
    /// by `|` (a code: runtime read-only, simple read-only, search, read, list, write option).
    #[test]
    fn the_read_only_verdicts_equal_the_original_for_every_row() {
        let rows = inputs();
        let bit = |value: bool| if value { '1' } else { '0' };
        let mut codes = Vec::new();
        let mut lines = String::new();
        for (index, row) in rows.iter().enumerate() {
            let class = is_search_or_read_bash_command(row);
            let code: String = [
                bit(is_runtime_read_only_bash_command(row, None)),
                bit(is_simple_read_only_bash_command(row)),
                bit(class.is_search),
                bit(class.is_read),
                bit(class.is_list),
                bit(has_best_effort_write_pattern(row)),
            ]
            .iter()
            .collect();
            lines.push_str(&format!("{index}\t{code}\t{row:?}\n"));
            codes.push(code);
        }
        let combined = fnv(&codes.join("|"));
        let original = (11998, "a47951e0");
        if (rows.len(), combined.as_str()) != original {
            let mut path = std::env::current_exe().expect("the test executable");
            path.set_file_name(format!("readonly-rows-{}.txt", std::process::id()));
            std::fs::write(&path, &lines).expect("the row file is written");
            panic!(
                "rows {} combined {combined}, original {original:?}; rows in {}",
                rows.len(),
                path.display()
            );
        }
    }
}
