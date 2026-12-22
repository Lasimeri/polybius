//! Port of `apps/zcode-cli/packages/cli/src/custom-command-expand.ts` (105 lines): the prompt
//! text of a custom command on the CLI's own path.
//!
//! The same rule as the app's path: a `!` shell block is rewritten into a Bash instruction for
//! the model, never run and never an error, and it is rewritten before the arguments go in, so
//! argument text is never taken for a shell block.

use std::sync::LazyLock;

use zc_contracts::commands::index::{
    CustomCommandShellHandOffInput, CustomCommandShellHandOffMetadata,
    hand_off_custom_command_shell_blocks,
};
use zc_json::number::is_js_whitespace;
use zc_regex::JsRegex;

use crate::command_center_custom::CommandCenterCustomCommandContent;

/// `CliCustomCommandExpansion`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CliCustomCommandExpansion {
    /// `argumentCount`.
    pub argument_count: usize,
    /// `prompt`.
    pub prompt: String,
    /// `usedArgumentsPlaceholder`.
    pub used_arguments_placeholder: bool,
}

const ALL_ARGUMENTS_TOKEN: &str = "$ARGUMENTS";
/// `replaceAll(token, args)` reads `$&` and `$$` in `args`, so it goes through the pattern form.
static ALL_ARGUMENTS_PATTERN: LazyLock<JsRegex> =
    LazyLock::new(|| JsRegex::new(r"\$ARGUMENTS", "g").expect("a valid pattern"));
static POSITIONAL_ARGUMENT_PATTERN: LazyLock<JsRegex> =
    LazyLock::new(|| JsRegex::new(r"\$(\d+)", "g").expect("a valid pattern"));

/// `expandCliCustomCommandPrompt({ args, command })`.
pub fn expand_cli_custom_command_prompt(
    args: &str,
    command: &CommandCenterCustomCommandContent,
) -> CliCustomCommandExpansion {
    let metadata = &command.metadata;
    let content = hand_off_custom_command_shell_blocks(
        &command.content,
        &CustomCommandShellHandOffInput {
            metadata: CustomCommandShellHandOffMetadata {
                name: metadata.name.clone(),
                plugin: metadata.plugin.clone(),
                scope: metadata.scope.clone(),
                source: metadata.source.clone(),
            },
        },
    );
    let args = args.trim_matches(is_js_whitespace);
    let positional = split_cli_custom_command_arguments(args);
    let mut used_arguments_placeholder = content.contains(ALL_ARGUMENTS_TOKEN);
    let body = ALL_ARGUMENTS_PATTERN.replace_all(&content, args);
    let mut body = POSITIONAL_ARGUMENT_PATTERN.replace_all_with(&body, |captures| {
        used_arguments_placeholder = true;
        captures
            .get(1)
            .and_then(|digits| digits.as_str().parse::<usize>().ok())
            .and_then(|index| index.checked_sub(1))
            .and_then(|index| positional.get(index).cloned())
            .unwrap_or_default()
    });
    if !args.is_empty() && !used_arguments_placeholder {
        body = format!(
            "{}\n\nUser arguments:\n{args}",
            body.trim_end_matches(is_js_whitespace)
        );
    }
    let mut lines = vec![
        format!("Run custom command /{}.", metadata.name),
        format!("Command source: {}/{}.", metadata.scope, metadata.source),
    ];
    lines.extend(format_command_skill_instructions(
        metadata.skills.as_deref().unwrap_or_default(),
    ));
    lines.push(String::new());
    lines.push(body.trim_matches(is_js_whitespace).to_string());
    CliCustomCommandExpansion {
        argument_count: positional.len(),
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

fn split_cli_custom_command_arguments(input: &str) -> Vec<String> {
    let mut args = Vec::new();
    let mut current = String::new();
    let mut escaping = false;
    let mut quote: Option<char> = None;
    for ch in input.chars() {
        if escaping {
            current.push(ch);
            escaping = false;
        } else if ch == '\\' {
            escaping = true;
        } else if let Some(open) = quote {
            if ch == open {
                quote = None;
            } else {
                current.push(ch);
            }
        } else if ch == '\'' || ch == '"' {
            quote = Some(ch);
        } else if is_js_whitespace(ch) {
            if !current.is_empty() {
                args.push(std::mem::take(&mut current));
            }
        } else {
            current.push(ch);
        }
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
    use serde_json::{Value, json};

    use super::*;

    /// Every `expand` row of lanes/t23/leaves_probe.out.
    #[test]
    fn commands_expand_as_recorded() {
        let mut rows = 0;
        for line in include_str!("../../../lanes/t23/leaves_probe.out").lines() {
            let row: Value = serde_json::from_str(line).expect("a recorded row");
            if row[0] != "expand" {
                continue;
            }
            rows += 1;
            let mut command = row[1][1].clone();
            // The type requires the two fields the expansion does not read.
            command["metadata"]["description"] = json!("");
            command["metadata"]["path"] = json!("");
            let command: CommandCenterCustomCommandContent =
                serde_json::from_value(command).expect("a command");
            let expansion =
                expand_cli_custom_command_prompt(row[1][0].as_str().expect("args"), &command);
            assert_eq!(
                json!({
                    "argumentCount": expansion.argument_count,
                    "prompt": expansion.prompt,
                    "usedArgumentsPlaceholder": expansion.used_arguments_placeholder,
                }),
                row[2],
                "row {line}"
            );
        }
        assert_eq!(rows, 9);
    }
}
