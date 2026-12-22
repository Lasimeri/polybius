//! Port of `apps/zcode-cli/packages/cli/src/command-center-custom.ts` (105 lines): the custom
//! commands as the command center sees them.
//!
//! The dependencies are the two functions the original's `CommandCenterCustomCommandDeps`
//! carries; a load error is its message, matched against `/not found/i` as in the original.

use serde::{Deserialize, Serialize};
use serde_json::Value;
use zc_contracts::hooks::HookPluginContext;
use zc_tui::types::TuiSlashCommandSuggestion;

use crate::custom_command_expand::expand_cli_custom_command_prompt;

/// `CommandCenterCustomCommandListOutcome`.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CommandCenterCustomCommandListOutcome {
    /// `commands`.
    pub commands: Vec<CommandCenterCustomCommand>,
    /// `diagnostics`.
    pub diagnostics: Vec<Value>,
    /// `totalDiscovered`.
    pub total_discovered: i64,
}

/// `CommandCenterCustomCommand`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CommandCenterCustomCommand {
    /// `allowedTools`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub allowed_tools: Option<Vec<String>>,
    /// `argumentHint`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub argument_hint: Option<String>,
    /// `description`.
    pub description: String,
    /// `disableNonInteractive`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub disable_non_interactive: Option<bool>,
    /// `frontmatterKeys`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub frontmatter_keys: Option<Vec<String>>,
    /// `model`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
    /// `name`.
    pub name: String,
    /// `path`.
    pub path: String,
    /// `plugin`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub plugin: Option<HookPluginContext>,
    /// `rootPath`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub root_path: Option<String>,
    /// `scope`.
    pub scope: String,
    /// `skills`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub skills: Option<Vec<String>>,
    /// `source`.
    pub source: String,
}

/// `CommandCenterCustomCommandContent`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CommandCenterCustomCommandContent {
    /// `bytesRead`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bytes_read: Option<i64>,
    /// `content`.
    pub content: String,
    /// `metadata`.
    pub metadata: CommandCenterCustomCommand,
    /// `sizeBytes`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub size_bytes: Option<i64>,
    /// `truncated`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub truncated: Option<bool>,
}

/// `listCustomCommands`.
pub type ListCustomCommands<'a> =
    &'a dyn Fn() -> Result<CommandCenterCustomCommandListOutcome, String>;
/// `loadCustomCommand`.
pub type LoadCustomCommand<'a> =
    &'a dyn Fn(&str) -> Result<CommandCenterCustomCommandContent, String>;

fn usage(command: &CommandCenterCustomCommand) -> String {
    match command.argument_hint.as_deref() {
        Some(hint) if !hint.is_empty() => format!("/{} {hint}", command.name),
        _ => format!("/{}", command.name),
    }
}

/// `listCustomCommandSuggestions(customCommands)`.
pub fn list_custom_command_suggestions(
    custom_commands: Option<&CommandCenterCustomCommandListOutcome>,
) -> Vec<TuiSlashCommandSuggestion> {
    custom_commands
        .map_or(&[][..], |outcome| outcome.commands.as_slice())
        .iter()
        .map(|command| TuiSlashCommandSuggestion {
            aliases: None,
            name: command.name.clone(),
            summary: format!(
                "{} ({}/{})",
                command.description, command.scope, command.source
            ),
            usage: usage(command),
        })
        .collect()
}

/// `findCustomCommandHelpEntry(name, customCommands)`.
pub fn find_custom_command_help_entry<'a>(
    name: &str,
    custom_commands: Option<&'a CommandCenterCustomCommandListOutcome>,
) -> Option<&'a CommandCenterCustomCommand> {
    custom_commands?
        .commands
        .iter()
        .find(|command| command.name == name)
}

/// `formatCustomCommandHelpEntry(command)`.
pub fn format_custom_command_help_entry(command: &CommandCenterCustomCommand) -> String {
    [
        usage(command),
        command.description.clone(),
        format!("Source: {}/{}", command.scope, command.source),
        format!("Path: {}", command.path),
    ]
    .join("\n")
}

/// `formatAvailableCommandNames(builtInCommands, customCommands)`.
pub fn format_available_command_names(
    built_in_commands: &[String],
    custom_commands: Option<&CommandCenterCustomCommandListOutcome>,
) -> String {
    let mut names = built_in_commands.to_vec();
    if let Some(outcome) = custom_commands {
        names.extend(
            outcome
                .commands
                .iter()
                .map(|command| format!("/{}", command.name)),
        );
    }
    names.join(", ")
}

/// `customCommandNotFoundPattern.test(message)` (`/not found/i`).
pub fn is_custom_command_not_found(message: &str) -> bool {
    message.to_lowercase().contains("not found")
}

/// `buildCustomCommandPrompt(name, args, deps)`: `None` when there is no such command.
pub fn build_custom_command_prompt(
    name: &str,
    args: &str,
    load_custom_command: Option<LoadCustomCommand<'_>>,
) -> Result<Option<String>, String> {
    let Some(load) = load_custom_command else {
        return Ok(None);
    };
    match load(name) {
        Ok(command) => Ok(Some(
            expand_cli_custom_command_prompt(args, &command).prompt,
        )),
        Err(message) if is_custom_command_not_found(&message) => Ok(None),
        Err(message) => Err(message),
    }
}

/// `listCustomCommandsForHelp(deps)`: a failed listing counts as none.
pub fn list_custom_commands_for_help(
    list_custom_commands: Option<ListCustomCommands<'_>>,
) -> Option<CommandCenterCustomCommandListOutcome> {
    list_custom_commands?().ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_missing_command_is_not_an_error() {
        let missing = |_: &str| Err("Custom command Not Found: x".to_string());
        let broken = |_: &str| Err("permission denied".to_string());
        assert_eq!(build_custom_command_prompt("x", "", None), Ok(None));
        assert_eq!(
            build_custom_command_prompt("x", "", Some(&missing)),
            Ok(None)
        );
        assert_eq!(
            build_custom_command_prompt("x", "", Some(&broken)),
            Err("permission denied".to_string())
        );
    }
}
