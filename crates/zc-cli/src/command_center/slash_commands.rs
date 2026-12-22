//! Port of `apps/zcode-cli/packages/cli/src/command-center/slash-commands.ts` (357 lines):
//! parsing a slash command, the `/help` texts and the suggestions.

use zc_json::number::is_js_whitespace;
use zc_shared::dynamic_workflow_feature::DynamicWorkflowMode;
use zc_tui::types::TuiSlashCommandSuggestion;

use super::slash_command_help::{SLASH_COMMAND_HELP_ENTRIES, SlashCommandHelpEntry};
use super::slash_command_types::{KnownSlashCommand, SlashCommand};
use super::utils::split_args;
use crate::command_center_custom::{
    CommandCenterCustomCommandListOutcome, find_custom_command_help_entry,
    format_available_command_names, format_custom_command_help_entry,
    list_custom_command_suggestions,
};
use crate::workflow_mode::is_workflow_mode_enabled;

const WORKFLOW_COMMAND_NAME: &str = "workflow";

/// `SlashCommandSurfaceOptions`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct SlashCommandSurfaceOptions {
    /// `workflowMode`: absent sets no gate (tests, embedders); the CLI entry always gives the
    /// resolved `--workflow-mode`.
    pub workflow_mode: Option<DynamicWorkflowMode>,
}

/// The entries the command surface shows (suggestions, `/help`, the unknown command notice):
/// without `/workflow` when workflows are disabled, as the built-in resolver does not expand it
/// then.
fn visible_help_entries(
    options: SlashCommandSurfaceOptions,
) -> impl Iterator<Item = &'static SlashCommandHelpEntry> {
    let workflow = is_workflow_mode_enabled(options.workflow_mode);
    SLASH_COMMAND_HELP_ENTRIES
        .iter()
        .filter(move |entry| workflow || entry.name != WORKFLOW_COMMAND_NAME)
}

/// `listAvailableCommandNames(options)`.
pub fn list_available_command_names(options: SlashCommandSurfaceOptions) -> Vec<String> {
    visible_help_entries(options)
        .map(|entry| format!("/{}", entry.name))
        .collect()
}

const SKILL_COMMAND_USAGE: &str = "Usage: /skill [<skill-name> [task]]";

/// The text before and after the first white space character.
fn split_at_whitespace(text: &str) -> (&str, Option<&str>) {
    match text.char_indices().find(|(_, ch)| is_js_whitespace(*ch)) {
        Some((at, ch)) => (&text[..at], Some(&text[at + ch.len_utf8()..])),
        None => (text, None),
    }
}

/// `parseSlashCommand(input)`: `None` when the input does not start with `/`.
pub fn parse_slash_command(input: &str) -> Option<SlashCommand> {
    if !input.starts_with('/') {
        return None;
    }
    let (command, rest) = split_at_whitespace(input.trim_matches(is_js_whitespace));
    let raw_name = command[1..].to_lowercase();
    let args = rest
        .unwrap_or_default()
        .trim_matches(is_js_whitespace)
        .to_string();
    let name = match raw_name.as_str() {
        "compact" => Some(KnownSlashCommand::Compact),
        "expert" => Some(KnownSlashCommand::Expert),
        "effort" | "variant" => Some(KnownSlashCommand::Effort),
        "dwf" => Some(KnownSlashCommand::Dwf),
        "fork" => Some(KnownSlashCommand::Fork),
        "help" => Some(KnownSlashCommand::Help),
        "init" => Some(KnownSlashCommand::Init),
        // `/workflow` is a built-in prompt command like `/init`: only the name is recognized
        // here, builtin_prompt_command.rs writes the text.
        "workflow" => Some(KnownSlashCommand::Workflow),
        "login" => Some(KnownSlashCommand::Login),
        "logout" => Some(KnownSlashCommand::Logout),
        "locale" | "language" => Some(KnownSlashCommand::Locale),
        "resume" | "continue" => Some(KnownSlashCommand::Resume),
        "new" | "clear" => Some(KnownSlashCommand::New),
        "rewind" => Some(KnownSlashCommand::Rewind),
        "mode" => Some(KnownSlashCommand::Mode),
        "mcp" => Some(KnownSlashCommand::Mcp),
        "plugins" | "plugin" => Some(KnownSlashCommand::Plugins),
        "model" => Some(KnownSlashCommand::Model),
        "goal" | "target" => Some(KnownSlashCommand::Goal),
        "skill" => {
            let (skill_name, task) = split_at_whitespace(&args);
            Some(KnownSlashCommand::Skill {
                skill_name: skill_name.to_string(),
                task: task
                    .unwrap_or_default()
                    .trim_matches(is_js_whitespace)
                    .to_string(),
            })
        }
        _ => None,
    };
    Some(SlashCommand {
        args,
        name,
        raw_name,
    })
}

/// `buildManualSkillPrompt(skillName, task)`.
pub fn build_manual_skill_prompt(skill_name: &str, task: &str) -> String {
    let task = task.trim_matches(is_js_whitespace);
    let task_block = if task.is_empty() {
        "No additional user request was provided. Load the skill and respond according to its instructions.".to_string()
    } else {
        format!("User request:\n{task}")
    };
    [
        format!("Use the skill named `{skill_name}` for this turn."),
        format!("First call the `Skill` tool with name `{skill_name}` before doing the task."),
        "After the skill content is loaded, follow its instructions and continue.".to_string(),
        String::new(),
        task_block,
    ]
    .join("\n")
}

/// `manualSkillCommandUsage()`.
pub fn manual_skill_command_usage() -> &'static str {
    SKILL_COMMAND_USAGE
}

/// `listSlashCommandSuggestions(customCommands, options)`.
pub fn list_slash_command_suggestions(
    custom_commands: Option<&CommandCenterCustomCommandListOutcome>,
    options: SlashCommandSurfaceOptions,
) -> Vec<TuiSlashCommandSuggestion> {
    visible_help_entries(options)
        .map(|entry| TuiSlashCommandSuggestion {
            aliases: entry
                .aliases
                .map(|aliases| aliases.iter().map(|alias| alias.to_string()).collect()),
            name: entry.name.to_string(),
            summary: entry.summary.to_string(),
            usage: entry.usage.to_string(),
        })
        .chain(list_custom_command_suggestions(custom_commands))
        .collect()
}

/// `formatSlashCommandHelp(args, customCommands, options)`.
pub fn format_slash_command_help(
    args: &str,
    custom_commands: Option<&CommandCenterCustomCommandListOutcome>,
    options: SlashCommandSurfaceOptions,
) -> String {
    if let Some(target) = normalize_help_target(args) {
        let entry = visible_help_entries(options).find(|entry| {
            entry.name == target
                || entry
                    .aliases
                    .is_some_and(|aliases| aliases.contains(&target.as_str()))
        });
        if let Some(entry) = entry {
            return format_slash_command_help_entry(entry);
        }
        if let Some(custom) = find_custom_command_help_entry(&target, custom_commands) {
            return format_custom_command_help_entry(custom);
        }
        return format!(
            "Unknown slash command: /{target}. Available commands: {}.",
            format_available_command_names(&list_available_command_names(options), custom_commands)
        );
    }

    let mut lines = vec!["Slash commands:".to_string()];
    lines.extend(
        visible_help_entries(options).map(|entry| format!("- {}: {}", entry.usage, entry.summary)),
    );
    if let Some(outcome) = custom_commands.filter(|outcome| !outcome.commands.is_empty()) {
        lines.push(String::new());
        lines.push("Custom commands:".to_string());
        lines.extend(outcome.commands.iter().map(|command| {
            let hint = match command.argument_hint.as_deref() {
                Some(hint) if !hint.is_empty() => format!(" {hint}"),
                _ => String::new(),
            };
            format!("- /{}{hint}: {}", command.name, command.description)
        }));
    }
    lines.push(String::new());
    lines.push("Use /help <command> for details.".to_string());
    lines.join("\n")
}

fn normalize_help_target(args: &str) -> Option<String> {
    let first = split_args(args).into_iter().next()?;
    let normalized = first.trim_start_matches('/').to_lowercase();
    (!normalized.is_empty()).then_some(normalized)
}

fn format_slash_command_help_entry(entry: &SlashCommandHelpEntry) -> String {
    let mut lines = vec![entry.usage.to_string(), entry.summary.to_string()];
    if let Some(aliases) = entry.aliases.filter(|aliases| !aliases.is_empty()) {
        let aliases: Vec<String> = aliases.iter().map(|alias| format!("/{alias}")).collect();
        lines.push(format!("Aliases: {}", aliases.join(", ")));
    }
    lines.extend(entry.details.iter().map(|detail| detail.to_string()));
    lines.join("\n")
}

#[cfg(test)]
mod tests {
    use serde_json::{Value, json};

    use super::*;

    fn command_json(command: SlashCommand) -> Value {
        let mut value = json!({
            "args": command.args,
            "rawName": command.raw_name,
            "type": if command.name.is_some() { "known" } else { "unknown" },
        });
        if let Some(name) = &command.name {
            value["name"] = json!(name.as_str());
            if let KnownSlashCommand::Skill { skill_name, task } = name {
                value["skillName"] = json!(skill_name);
                value["task"] = json!(task);
            }
        }
        value
    }

    fn surface(mode: &Value) -> SlashCommandSurfaceOptions {
        SlashCommandSurfaceOptions {
            workflow_mode: crate::workflow_mode::normalize_workflow_mode_option(mode.as_str())
                .expect("a mode"),
        }
    }

    /// Every `slash`, `skill-prompt`, `slash-help` and `suggestions` row of
    /// lanes/t23/leaves_probe.out.
    #[test]
    fn slash_commands_answer_as_recorded() {
        let mut rows = 0;
        let custom = |value: &Value| -> Option<CommandCenterCustomCommandListOutcome> {
            serde_json::from_value(value.clone()).expect("custom commands")
        };
        for line in include_str!("../../../../lanes/t23/leaves_probe.out").lines() {
            let row: Value = serde_json::from_str(line).expect("a recorded row");
            let input = &row[1];
            let answer = match row[0].as_str() {
                Some("slash") => {
                    json!(parse_slash_command(input.as_str().expect("an input")).map(command_json))
                }
                Some("skill-prompt") => json!(build_manual_skill_prompt(
                    input[0].as_str().expect("a name"),
                    input[1].as_str().expect("a task")
                )),
                Some("slash-help") => json!(format_slash_command_help(
                    input[0].as_str().expect("args"),
                    custom(&input[1]).as_ref(),
                    surface(&input[2])
                )),
                Some("suggestions") => json!(list_slash_command_suggestions(
                    custom(&input[0]).as_ref(),
                    surface(&input[1])
                )),
                _ => continue,
            };
            rows += 1;
            assert_eq!(answer, row[2], "row {}", row[1]);
        }
        assert_eq!(rows, 103);
    }
}
