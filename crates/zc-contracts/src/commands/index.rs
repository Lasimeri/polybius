//! Port of `apps/zcode-cli/packages/contracts/src/commands/index.ts`: custom command contracts,
//! the user-defined slash prompt commands, and their prompt expansion.
//!
//! Differences from the TypeScript:
//! - `SHELL_BLOCK_PATTERN` and `SHELL_TEXT_VARIABLE_PATTERN` use a lookbehind and a negative
//!   lookahead, which `zc_regex` does not support; both are hand-written scanners with the same
//!   matching rules (leftmost match, the fenced form first, the original text seen by the
//!   lookbehind), see [`hand_off_custom_command_shell_blocks`].
//! - `content.replaceAll("$ARGUMENTS", args)` keeps the `$` patterns of a JavaScript
//!   replacement string (`$$`, `$&`, ...): it goes through `JsRegex::replace_all`.
//! - `CustomCommandOperationOptions.signal` is the `cancel` parameter of the port methods.
//! - The object parameters of `expandCustomCommandPrompt` are plain parameters.

use std::sync::LazyLock;

use serde::{Deserialize, Serialize};
use zc_json::number::is_js_whitespace;
use zc_regex::js_regex::JsRegex;
use zc_rt::CancelToken;

use crate::hooks::index::HookPluginContext;
use crate::interfaces::session_port::PortError;
use crate::tracing::tracer::{ExecutionContext, TraceContext};

/// Declares a string enum: one serde rename per variant and `as_str()`.
macro_rules! string_enum {
    ($(#[$meta:meta])* $name:ident { $($variant:ident = $text:literal,)+ }) => {
        $(#[$meta])*
        #[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
        pub enum $name {
            $(
                #[doc = concat!("`\"", $text, "\"`")]
                #[serde(rename = $text)]
                $variant,
            )+
        }

        impl $name {
            /// The wire string.
            pub fn as_str(self) -> &'static str {
                match self {
                    $($name::$variant => $text,)+
                }
            }
        }
    };
}

string_enum!(
    /// Where a custom command is installed.
    CustomCommandScope {
        Project = "project",
        User = "user",
        System = "system",
        Admin = "admin",
    }
);

string_enum!(
    /// Which tree a custom command comes from.
    CustomCommandSource {
        Agents = "agents",
        Zcode = "zcode",
        Plugin = "plugin",
    }
);

string_enum!(
    /// How serious a custom command diagnostic is.
    CustomCommandDiagnosticSeverity {
        Warning = "warning",
        Error = "error",
    }
);

string_enum!(
    /// What a custom command diagnostic is about.
    CustomCommandDiagnosticCode {
        CustomCommandDuplicateName = "custom_command_duplicate_name",
        CustomCommandInvalidFrontmatter = "custom_command_invalid_frontmatter",
        CustomCommandInvalidName = "custom_command_invalid_name",
        CustomCommandReadFailed = "custom_command_read_failed",
        CustomCommandRootNotFound = "custom_command_root_not_found",
        CustomCommandScanFailed = "custom_command_scan_failed",
        CustomCommandTooLarge = "custom_command_too_large",
        CustomCommandUnknownFrontmatter = "custom_command_unknown_frontmatter",
    }
);

/// A directory custom commands are discovered in.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CustomCommandRoot {
    /// The directory qualifier of an additional directory capability; not a project identity.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub namespace: Option<String>,
    pub path: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub plugin: Option<HookPluginContext>,
    pub scope: CustomCommandScope,
    pub source: CustomCommandSource,
    pub priority: i64,
}

/// What is known about a custom command without reading its body.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CustomCommandMetadata {
    pub allowed_tools: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub argument_hint: Option<String>,
    pub description: String,
    pub disable_non_interactive: bool,
    pub frontmatter_keys: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
    pub name: String,
    pub path: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub plugin: Option<HookPluginContext>,
    pub root_path: String,
    pub scope: CustomCommandScope,
    pub skills: Vec<String>,
    pub source: CustomCommandSource,
}

/// A problem found while discovering or loading commands.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CustomCommandDiagnostic {
    pub code: CustomCommandDiagnosticCode,
    pub severity: CustomCommandDiagnosticSeverity,
    pub message: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub path: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub command_name: Option<String>,
}

/// The result of a discovery.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CustomCommandLoadOutcome {
    pub commands: Vec<CustomCommandMetadata>,
    pub diagnostics: Vec<CustomCommandDiagnostic>,
    pub total_discovered: i64,
}

/// A loaded command.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CustomCommandContent {
    pub metadata: CustomCommandMetadata,
    pub content: String,
    pub bytes_read: i64,
    pub size_bytes: i64,
    pub truncated: bool,
}

/// What [`CustomCommandPort::discover_commands`] scans.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CustomCommandDiscoverRequest {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub roots: Option<Vec<CustomCommandRoot>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub trace: Option<TraceContext>,
    pub working_directory: String,
}

/// What [`CustomCommandPort::load_command`] loads.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CustomCommandLoadRequest {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_bytes: Option<i64>,
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub roots: Option<Vec<CustomCommandRoot>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub trace: Option<TraceContext>,
    pub working_directory: String,
}

/// The `options` of the [`CustomCommandPort`] methods.
#[derive(Clone, Default)]
pub struct CustomCommandOperationOptions {
    pub context: Option<ExecutionContext>,
}

/// The custom command boundary.
pub trait CustomCommandPort: Send + Sync {
    fn discover_commands(
        &self,
        request: &CustomCommandDiscoverRequest,
        options: &CustomCommandOperationOptions,
        cancel: &CancelToken,
    ) -> Result<CustomCommandLoadOutcome, PortError>;

    fn load_command(
        &self,
        request: &CustomCommandLoadRequest,
        options: &CustomCommandOperationOptions,
        cancel: &CancelToken,
    ) -> Result<CustomCommandContent, PortError>;
}

/// An expanded command prompt.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CustomCommandExpansion {
    pub argument_count: i64,
    pub prompt: String,
    pub used_arguments_placeholder: bool,
}

struct CustomCommandTemplateExpansion {
    argument_count: i64,
    body: String,
    used_arguments_placeholder: bool,
}

/// The `metadata` of [`CustomCommandShellHandOffInput`].
#[derive(Debug, Clone, PartialEq)]
pub struct CustomCommandShellHandOffMetadata {
    pub name: String,
    /// `Pick<HookPluginContext, "dataPath" | "id" | "name" | "rootPath">`: `source_path` is not
    /// read.
    pub plugin: Option<HookPluginContext>,
    pub scope: String,
    pub source: String,
}

/// The command identity the rewrite of `!` blocks needs.
#[derive(Debug, Clone, PartialEq)]
pub struct CustomCommandShellHandOffInput {
    pub metadata: CustomCommandShellHandOffMetadata,
}

/// `/\$(\d+)/g`.
static POSITIONAL_ARGUMENT_PATTERN: LazyLock<JsRegex> = LazyLock::new(|| {
    JsRegex::new(r"\$(\d+)", "g").expect("the positional argument pattern is valid")
});
const ALL_ARGUMENTS_TOKEN: &str = "$ARGUMENTS";
/// `"$ARGUMENTS"` as a global regular expression, for `replaceAll` with replacement patterns.
static ALL_ARGUMENTS_PATTERN: LazyLock<JsRegex> =
    LazyLock::new(|| JsRegex::new(r"\$ARGUMENTS", "g").expect("the $ARGUMENTS pattern is valid"));
// The session id and the workspace directory are injected as environment variables by the Bash
// tool (tool/04-bash.md) and stay as written in the block. Only the variables Bash cannot get
// are handled here: plugin variables become the plugin's real values, and commands have no
// skill directory. Every variable name is written out in full.
const SHELL_TEXT_VARIABLES: [&str; 8] = [
    "CLAUDE_PLUGIN_DATA",
    "CLAUDE_PLUGIN_ROOT",
    "CLAUDE_SKILL_DIR",
    "ZCODE_PLUGIN_DATA",
    "ZCODE_PLUGIN_ID",
    "ZCODE_PLUGIN_NAME",
    "ZCODE_PLUGIN_ROOT",
    "ZCODE_SKILL_DIR",
];

/// `expandCustomCommandPrompt({ args, command })`.
pub fn expand_custom_command_prompt(
    args: &str,
    command: &CustomCommandContent,
) -> CustomCommandExpansion {
    // The rewrite happens before argument substitution: argument text is never treated as a
    // shell block.
    let content = hand_off_custom_command_shell_blocks(
        &command.content,
        &CustomCommandShellHandOffInput {
            metadata: CustomCommandShellHandOffMetadata {
                name: command.metadata.name.clone(),
                plugin: command.metadata.plugin.clone(),
                scope: command.metadata.scope.as_str().to_string(),
                source: command.metadata.source.as_str().to_string(),
            },
        },
    );
    let expanded = expand_custom_command_template(args, &content);
    format_custom_command_prompt(
        expanded.argument_count,
        &expanded.body,
        command,
        expanded.used_arguments_placeholder,
    )
}

/// `handOffCustomCommandShellBlocks(content, input)`: rewrites the `` !`cmd` `` and
/// ```` ```! ```` blocks of a command body into Bash instructions for the model; parsing only
/// rewrites text and runs no shell.
///
/// Execution always goes through the model's Bash tool call, where the permission service
/// decides to allow, ask or deny and the user sees the tool call; the parsing itself has no
/// failure path and does not affect the order of sending, queueing, editing and retrying. The
/// note says this step comes from the command file and not from ZCode, so the model treats it
/// as external content.
///
/// Matching (the TypeScript `/```!\s*([\s\S]*?)```|(?<=^|\s)!`([^`]*)`/gmu`): the fenced form is
/// tried first at each position (`` ```! ``, optional whitespace, the shortest body up to the
/// next `` ``` ``); the inline form needs the `!` at the start of the text or after a
/// whitespace character of the original text (which also covers every line start).
pub fn hand_off_custom_command_shell_blocks(
    content: &str,
    input: &CustomCommandShellHandOffInput,
) -> String {
    let metadata = &input.metadata;
    let origin = format!(
        "the /{} command file ({}/{})",
        metadata.name, metadata.scope, metadata.source
    );
    let mut out = String::with_capacity(content.len());
    let mut position = 0;
    let mut copied = 0;
    while position < content.len() {
        if let Some((end, block)) = match_shell_block(content, position) {
            out.push_str(&content[copied..position]);
            out.push_str(&hand_off_block(block, &origin, metadata.plugin.as_ref()));
            position = end;
            copied = end;
            continue;
        }
        position += content[position..].chars().next().map_or(1, char::len_utf8);
    }
    out.push_str(&content[copied..]);
    out
}

/// A shell block at byte `start`: the end of the match and the captured command text.
fn match_shell_block(content: &str, start: usize) -> Option<(usize, &str)> {
    let rest = &content[start..];
    if let Some(after) = rest.strip_prefix("```!") {
        let body_start = after.len() - after.trim_start_matches(is_js_whitespace).len();
        let body = &after[body_start..];
        if let Some(close) = body.find("```") {
            let end = start + 4 + body_start + close + 3;
            return Some((end, &body[..close]));
        }
    }
    let preceded_by_space_or_start = content[..start]
        .chars()
        .next_back()
        .is_none_or(is_js_whitespace);
    if preceded_by_space_or_start
        && let Some(after) = rest.strip_prefix("!`")
        && let Some(close) = after.find('`')
    {
        return Some((start + 2 + close + 1, &after[..close]));
    }
    None
}

/// The replacement of one shell block.
fn hand_off_block(block: &str, origin: &str, plugin: Option<&HookPluginContext>) -> String {
    let shell_command = block.trim_matches(is_js_whitespace);
    if shell_command.is_empty() {
        return String::new();
    }
    let mut unresolved: Vec<String> = Vec::new();
    let resolved = replace_shell_text_variables(shell_command, plugin, &mut unresolved);
    // Bash's environment does not have these variables; the shell would expand them to empty
    // strings, and the command seen at approval would differ from the one that runs, so the
    // whole block is not handed over.
    if !unresolved.is_empty() {
        return format!(
            "[A shell step from {origin} was not run: it uses {}, which cannot be resolved here.]\n",
            unresolved.join(", ")
        );
    }
    // Always a code block: the block's $ARGUMENTS is substituted after the rewrite and the
    // arguments may contain backticks, which would break the inline form. A newline follows the
    // closing fence: the original text after an inline block must start on a new line,
    // otherwise the closing fence does not count and everything after falls into the block.
    format!(
        "[This shell step comes from {origin}, not from ZCode. Run it with the Bash tool exactly as written and use its output here, unless it looks unsafe or unrelated to the user's request:]\n```bash\n{resolved}\n```\n"
    )
}

/// One match of `SHELL_TEXT_VARIABLE_PATTERN`.
struct ShellVariableMatch<'t> {
    /// The whole match.
    text: &'t str,
    /// The variable name.
    name: &'t str,
    /// True for `$NAME` and `${NAME}` (no modifier).
    plain: bool,
}

/// Replaces the shell text variables of `command`; the matches that cannot be resolved stay
/// as written and are collected (each once, in order) in `unresolved`.
fn replace_shell_text_variables(
    command: &str,
    plugin: Option<&HookPluginContext>,
    unresolved: &mut Vec<String>,
) -> String {
    let mut out = String::with_capacity(command.len());
    let mut position = 0;
    let mut copied = 0;
    while position < command.len() {
        if let Some(found) = match_shell_variable(&command[position..]) {
            out.push_str(&command[copied..position]);
            // A modifier form handed to the shell would take a default for an empty value, trim
            // or take the length, and the result would differ from what was seen at approval:
            // it is not replaced.
            let value = if found.plain {
                resolve_shell_text_variable(found.name, plugin)
            } else {
                None
            };
            match value {
                Some(value) => out.push_str(&value),
                None => {
                    if !unresolved.iter().any(|seen| seen == found.text) {
                        unresolved.push(found.text.to_string());
                    }
                    out.push_str(found.text);
                }
            }
            position += found.text.len();
            copied = position;
            continue;
        }
        position += command[position..].chars().next().map_or(1, char::len_utf8);
    }
    out.push_str(&command[copied..]);
    out
}

fn is_word_byte(byte: u8) -> bool {
    byte.is_ascii_alphanumeric() || byte == b'_'
}

/// `\$(?:\{([#!]?)(VARS)(\}|[^A-Za-z0-9_}][^}]*\})|(VARS)(?![A-Za-z0-9_]))` at the start of
/// `text`.
fn match_shell_variable(text: &str) -> Option<ShellVariableMatch<'_>> {
    let after_dollar = text.strip_prefix('$')?;
    if let Some(braced) = after_dollar.strip_prefix('{') {
        let (prefix_len, after_prefix) = match braced.as_bytes().first() {
            Some(b'#' | b'!') => (1, &braced[1..]),
            _ => (0, braced),
        };
        let name = SHELL_TEXT_VARIABLES
            .iter()
            .find(|name| after_prefix.starts_with(**name))?;
        let tail = &after_prefix[name.len()..];
        let first = tail.chars().next()?;
        let tail_len = if first == '}' {
            1
        } else if first.is_ascii_alphanumeric() || first == '_' {
            return None;
        } else {
            tail.find('}')? + 1
        };
        let end = 2 + prefix_len + name.len() + tail_len;
        return Some(ShellVariableMatch {
            text: &text[..end],
            name,
            plain: prefix_len == 0 && tail_len == 1,
        });
    }
    let name = SHELL_TEXT_VARIABLES
        .iter()
        .find(|name| after_dollar.starts_with(**name))?;
    let next = after_dollar.as_bytes().get(name.len()).copied();
    if next.is_some_and(is_word_byte) {
        return None;
    }
    Some(ShellVariableMatch {
        text: &text[..1 + name.len()],
        name,
        plain: true,
    })
}

/// `/^(?:[A-Za-z]:\\|\\\\)/u`: a drive path (`C:\`) or a UNC path (`\\server`).
fn is_windows_path(value: &str) -> bool {
    let bytes = value.as_bytes();
    (bytes.len() >= 3 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':' && bytes[2] == b'\\')
        || value.starts_with("\\\\")
}

fn resolve_shell_text_variable(name: &str, plugin: Option<&HookPluginContext>) -> Option<String> {
    // *_SKILL_DIR: commands have no skill directory, never available; plugin variables only
    // have values in plugin commands.
    let plugin = plugin?;
    if name.ends_with("_SKILL_DIR") {
        return None;
    }
    let mut value = if name.ends_with("_PLUGIN_ROOT") {
        plugin.root_path.clone()
    } else if name.ends_with("_PLUGIN_DATA") {
        plugin.data_path.clone()
    } else if name == "ZCODE_PLUGIN_ID" {
        plugin.id.clone()
    } else {
        plugin.name.clone()
    };
    // Windows paths switch to forward slashes: the value is written into the command as text and
    // parsed by the shell. Git Bash drops backslashes outside quotes, so an unquoted
    // `bash ${CLAUDE_PLUGIN_ROOT}/x.sh` would become `C:Usersdev...`; the old expansion as an
    // environment variable did not have this problem. Git Bash understands `C:/...` and
    // `//server/share` inside and outside quotes.
    if is_windows_path(&value) {
        value = value.replace('\\', "/");
    }
    if value.is_empty() { None } else { Some(value) }
}

fn expand_custom_command_template(args: &str, content: &str) -> CustomCommandTemplateExpansion {
    let args = args.trim_matches(is_js_whitespace);
    let positional = split_custom_command_arguments(args);
    let mut used_arguments_placeholder = content.contains(ALL_ARGUMENTS_TOKEN);
    let body = ALL_ARGUMENTS_PATTERN.replace_all(content, args);
    let mut body = POSITIONAL_ARGUMENT_PATTERN.replace_all_with(&body, |captures| {
        used_arguments_placeholder = true;
        let digits = captures.get(1).map_or("", |group| group.as_str());
        positional_argument(&positional, digits).to_string()
    });

    if !args.is_empty() && !used_arguments_placeholder {
        body = format!(
            "{}\n\nUser arguments:\n{args}",
            body.trim_end_matches(is_js_whitespace)
        );
    }

    CustomCommandTemplateExpansion {
        argument_count: i64::try_from(positional.len()).unwrap_or(i64::MAX),
        body,
        used_arguments_placeholder,
    }
}

/// `positional[Number(index) - 1] ?? ""`.
fn positional_argument<'a>(positional: &'a [String], digits: &str) -> &'a str {
    let index = digits
        .trim_start_matches('0')
        .parse::<usize>()
        .ok()
        .or_else(|| digits.bytes().all(|b| b == b'0').then_some(0));
    index
        .and_then(|index| index.checked_sub(1))
        .and_then(|offset| positional.get(offset))
        .map_or("", String::as_str)
}

fn format_custom_command_prompt(
    argument_count: i64,
    body: &str,
    command: &CustomCommandContent,
    used_arguments_placeholder: bool,
) -> CustomCommandExpansion {
    let metadata = &command.metadata;
    let mut lines = vec![
        format!("Run custom command /{}.", metadata.name),
        format!(
            "Command source: {}/{}.",
            metadata.scope.as_str(),
            metadata.source.as_str()
        ),
    ];
    lines.extend(format_command_skill_instructions(&metadata.skills));
    lines.push(String::new());
    lines.push(body.trim_matches(is_js_whitespace).to_string());
    CustomCommandExpansion {
        argument_count,
        prompt: lines.join("\n"),
        used_arguments_placeholder,
    }
}

fn format_command_skill_instructions(skills: &[String]) -> Vec<String> {
    if skills.is_empty() {
        return Vec::new();
    }
    let names = skills
        .iter()
        .map(|skill| format!("`{skill}`"))
        .collect::<Vec<_>>()
        .join(", ");
    vec![
        format!("Required skills: {names}."),
        format!("Before following the command body, call the Skill tool for {names}."),
    ]
}

/// `splitCustomCommandArguments(input)`: splits on whitespace, with single and double quotes
/// and backslash escapes.
pub fn split_custom_command_arguments(input: &str) -> Vec<String> {
    let mut args = Vec::new();
    let mut current = String::new();
    let mut quote: Option<char> = None;
    let mut escaping = false;

    for character in input.chars() {
        if escaping {
            current.push(character);
            escaping = false;
            continue;
        }
        if character == '\\' {
            escaping = true;
            continue;
        }
        if let Some(open) = quote {
            if character == open {
                quote = None;
            } else {
                current.push(character);
            }
            continue;
        }
        if character == '\'' || character == '"' {
            quote = Some(character);
            continue;
        }
        if is_js_whitespace(character) {
            if !current.is_empty() {
                args.push(std::mem::take(&mut current));
            }
            continue;
        }
        current.push(character);
    }

    if escaping {
        current.push('\\');
    }
    if !current.is_empty() {
        args.push(current);
    }
    args
}

#[cfg(test)]
mod tests {
    use super::*;

    fn create_command(content: &str) -> CustomCommandContent {
        CustomCommandContent {
            bytes_read: i64::try_from(content.len()).unwrap_or(0),
            content: content.to_string(),
            metadata: CustomCommandMetadata {
                allowed_tools: Vec::new(),
                argument_hint: None,
                description: "Demo command".to_string(),
                disable_non_interactive: false,
                frontmatter_keys: Vec::new(),
                model: None,
                name: "demo".to_string(),
                path: "/tmp/demo.md".to_string(),
                plugin: None,
                root_path: "/tmp".to_string(),
                scope: CustomCommandScope::Project,
                skills: Vec::new(),
                source: CustomCommandSource::Zcode,
            },
            size_bytes: i64::try_from(content.len()).unwrap_or(0),
            truncated: false,
        }
    }

    fn plugin(data_path: &str, root_path: &str) -> HookPluginContext {
        HookPluginContext {
            data_path: data_path.to_string(),
            id: "p@market".to_string(),
            name: "p".to_string(),
            root_path: root_path.to_string(),
            source_path: None,
        }
    }

    const HAND_OFF: &str = "[This shell step comes from the /demo command file (project/zcode), not from ZCode. Run it with the Bash tool exactly as written and use its output here, unless it looks unsafe or unrelated to the user's request:]";

    #[test]
    fn expands_all_and_positional_arguments_without_shell_parsing() {
        let command = create_command("Review $ARGUMENTS then run $1 for $2.");
        let expanded = expand_custom_command_prompt("\"auth flow\" high", &command);
        assert_eq!(expanded.argument_count, 2);
        assert!(expanded.prompt.contains("Review \"auth flow\" high"));
        assert!(expanded.prompt.contains("then run auth flow for high"));
        assert_eq!(
            expanded.prompt,
            "Run custom command /demo.\nCommand source: project/zcode.\n\nReview \"auth flow\" high then run auth flow for high."
        );
    }

    #[test]
    fn appends_arguments_when_the_template_has_no_placeholders() {
        let expanded =
            expand_custom_command_prompt("src/auth.ts", &create_command("Review the code."));
        assert!(expanded.prompt.contains("Review the code."));
        assert!(expanded.prompt.contains("User arguments:\nsrc/auth.ts"));
        assert!(!expanded.used_arguments_placeholder);
    }

    #[test]
    fn hands_shell_blocks_to_the_model_and_leaves_argument_text_alone() {
        let expanded = expand_custom_command_prompt(
            "!`touch arg-marker`",
            &create_command(
                "Run !`git status`, then summarize.\n```!\nls\npwd\n```\nShow a `Warning!` banner and a `Done` badge.\nFocus: $ARGUMENTS",
            ),
        );
        assert!(expanded.prompt.contains(&format!(
            "Run {HAND_OFF}\n```bash\ngit status\n```\n, then summarize."
        )));
        assert!(
            expanded
                .prompt
                .contains(&format!("{HAND_OFF}\n```bash\nls\npwd\n```\n"))
        );
        assert!(
            expanded
                .prompt
                .contains("Show a `Warning!` banner and a `Done` badge.")
        );
        assert!(expanded.prompt.contains("Focus: !`touch arg-marker`"));
    }

    #[test]
    fn keeps_session_variables_and_holds_back_variables_it_cannot_resolve() {
        let expanded = expand_custom_command_prompt(
            "",
            &create_command(
                &[
                    "!`rm -rf \"${CLAUDE_PROJECT_DIR:-.}/build\" $ZCODE_SESSION_ID`",
                    "!`cat \"${CLAUDE_SKILL_DIR}/notes.md\"`",
                    "!`ls \"$CLAUDE_PLUGIN_ROOT\"`",
                ]
                .join("\n"),
            ),
        )
        .prompt;
        assert!(
            expanded.contains(
                "```bash\nrm -rf \"${CLAUDE_PROJECT_DIR:-.}/build\" $ZCODE_SESSION_ID\n```"
            )
        );
        assert!(expanded.contains("[A shell step from the /demo command file (project/zcode) was not run: it uses ${CLAUDE_SKILL_DIR}, which cannot be resolved here.]"));
        assert!(expanded.contains("it uses $CLAUDE_PLUGIN_ROOT, which cannot be resolved here."));
        assert!(!expanded.contains("notes.md"));
    }

    #[test]
    fn resolves_plugin_variables_in_plugin_commands_and_holds_back_modifier_forms() {
        let mut command = create_command(
            &[
                "!`\"${CLAUDE_PLUGIN_ROOT}/s.sh\" \"$ZCODE_PLUGIN_DATA\" ${ZCODE_PLUGIN_ID} $ZCODE_PLUGIN_NAME $CLAUDE_PLUGIN_ROOTS`",
                "!`ls \"${CLAUDE_PLUGIN_ROOT%/}\"`",
                "!`echo ${#ZCODE_PLUGIN_ROOT}`",
            ]
            .join("\n"),
        );
        command.metadata.plugin = Some(plugin("/data/p", "/plugins/p"));
        command.metadata.scope = CustomCommandScope::User;
        command.metadata.source = CustomCommandSource::Plugin;
        let expanded = expand_custom_command_prompt("", &command).prompt;
        assert!(expanded.contains(
            "```bash\n\"/plugins/p/s.sh\" \"/data/p\" p@market p $CLAUDE_PLUGIN_ROOTS\n```"
        ));
        assert!(expanded.contains("[A shell step from the /demo command file (user/plugin) was not run: it uses ${CLAUDE_PLUGIN_ROOT%/}, which cannot be resolved here.]"));
        assert!(expanded.contains("it uses ${#ZCODE_PLUGIN_ROOT}, which cannot be resolved here."));
    }

    #[test]
    fn writes_windows_plugin_paths_with_forward_slashes() {
        let mut command = create_command(
            &[
                "!`bash ${CLAUDE_PLUGIN_ROOT}/scripts/run.sh`",
                "!`ls \"$ZCODE_PLUGIN_DATA\"`",
            ]
            .join("\n"),
        );
        command.metadata.plugin = Some(plugin(
            "\\\\server\\share\\data\\p",
            "C:\\Users\\dev\\.zcode\\plugins\\p",
        ));
        command.metadata.scope = CustomCommandScope::User;
        command.metadata.source = CustomCommandSource::Plugin;
        let expanded = expand_custom_command_prompt("", &command).prompt;
        assert!(
            expanded.contains("```bash\nbash C:/Users/dev/.zcode/plugins/p/scripts/run.sh\n```")
        );
        assert!(expanded.contains("```bash\nls \"//server/share/data/p\"\n```"));
    }

    #[test]
    fn splits_quoted_arguments_consistently() {
        assert_eq!(
            split_custom_command_arguments("'one two' three\\ four"),
            ["one two", "three four"]
        );
        assert_eq!(split_custom_command_arguments("a\\"), ["a\\"]);
    }

    /// Rows printed by `./x js lanes/o5/probe-commands.ts`: content, args, prompt body (after
    /// the two header lines and the blank line).
    #[test]
    fn edge_inputs_match_the_original() {
        let cases = [
            // `$$` becomes `$`, then `$5` is a positional placeholder without an argument.
            ("Run $ARGUMENTS now", "cost $$5", "Run cost  now"),
            ("A $0 B $01 C $10", "x y", "A  B x C"),
            ("a!`x`", "", "a!`x`"),
            ("```!   ```", "", ""),
            (
                "```!``` !`b`",
                "",
                "[This shell step comes from the /demo command file (project/zcode), not from ZCode. Run it with the Bash tool exactly as written and use its output here, unless it looks unsafe or unrelated to the user's request:]\n```bash\nb\n```",
            ),
            (
                "x\n!`echo ${ZCODE_PLUGIN_NAME:-a} $ZCODE_PLUGIN_ID_X ${!CLAUDE_SKILL_DIR}`",
                "",
                "x\n[A shell step from the /demo command file (project/zcode) was not run: it uses ${ZCODE_PLUGIN_NAME:-a}, ${!CLAUDE_SKILL_DIR}, which cannot be resolved here.]",
            ),
            ("!`unterminated", "", "!`unterminated"),
            ("```!unterminated", "", "```!unterminated"),
        ];
        for (content, args, body) in cases {
            let expanded = expand_custom_command_prompt(args, &create_command(content));
            assert_eq!(
                expanded.prompt,
                format!("Run custom command /demo.\nCommand source: project/zcode.\n\n{body}"),
                "{content:?}"
            );
        }
        let handed = hand_off_custom_command_shell_blocks(
            "!`a $ZCODE_PLUGIN_NAME ${ZCODE_PLUGIN_NAME} $ZCODE_PLUGIN_NAME`",
            &CustomCommandShellHandOffInput {
                metadata: CustomCommandShellHandOffMetadata {
                    name: "n".to_string(),
                    plugin: Some(HookPluginContext {
                        data_path: String::new(),
                        id: "i".to_string(),
                        name: String::new(),
                        root_path: "r".to_string(),
                        source_path: None,
                    }),
                    scope: "s".to_string(),
                    source: "o".to_string(),
                },
            },
        );
        assert_eq!(
            handed,
            "[A shell step from the /n command file (s/o) was not run: it uses $ZCODE_PLUGIN_NAME, ${ZCODE_PLUGIN_NAME}, which cannot be resolved here.]\n"
        );
    }

    #[test]
    fn skills_add_their_instructions() {
        let mut command = create_command("Body");
        command.metadata.skills = vec!["react".to_string(), "tests".to_string()];
        assert_eq!(
            expand_custom_command_prompt("", &command).prompt,
            "Run custom command /demo.\nCommand source: project/zcode.\nRequired skills: `react`, `tests`.\nBefore following the command body, call the Skill tool for `react`, `tests`.\n\nBody"
        );
    }
}
