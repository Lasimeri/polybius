//! Port of `apps/zcode-cli/packages/bootstrap/src/builtin-workflow-command.ts` (66 lines): the
//! built-in command `/workflow`.
//!
//! It was once a file of the built-in plugin zcode-guide: with the plugin removed or switched off
//! the command and its menu entry disappeared while the ten workflow tools stayed. Now its text
//! is compiled in, a prompt command defined in code like `/init`, and its name is reserved, so a
//! command of the same name from the user or a plugin is not expanded.
//!
//! The text goes through the expansion of the custom commands (the replacement of `$ARGUMENTS`
//! and the preamble of `skills:`), so that the model sees word for word the prompt of the plugin.
//!
//! Difference from the TypeScript: the constants computed at load time are functions.

use zc_contracts::commands::index::{
    CustomCommandContent, CustomCommandMetadata, CustomCommandScope, CustomCommandSource,
    expand_custom_command_prompt,
};
use zc_contracts::tools::create_workflow::DYNAMIC_WORKFLOW_SKILL_NAME;
use zc_shared::zcode_slash_command_help::{
    BUILTIN_ZCODE_SLASH_COMMAND_HELP_ENTRIES, BuiltinZCodeSlashCommandHelpEntry,
};

/// `BUILTIN_WORKFLOW_COMMAND_NAME`.
pub const BUILTIN_WORKFLOW_COMMAND_NAME: &str = "workflow";

fn help_entry() -> &'static BuiltinZCodeSlashCommandHelpEntry {
    // The shared help table is the one source of the reserved names, the candidates of the screen
    // and the app's catalogue: without its entry the command could not be addressed at all.
    BUILTIN_ZCODE_SLASH_COMMAND_HELP_ENTRIES
        .iter()
        .find(|entry| entry.name == BUILTIN_WORKFLOW_COMMAND_NAME)
        .expect("the help table has an entry for the built-in workflow command")
}

/// `BUILTIN_WORKFLOW_COMMAND_DESCRIPTION`.
pub fn builtin_workflow_command_description() -> &'static str {
    help_entry().summary
}

/// `BUILTIN_WORKFLOW_COMMAND_ARGUMENT_HINT`: the usage without the command.
pub fn builtin_workflow_command_argument_hint() -> &'static str {
    help_entry()
        .usage
        .strip_prefix('/')
        .and_then(|usage| usage.strip_prefix(BUILTIN_WORKFLOW_COMMAND_NAME))
        .and_then(|usage| usage.strip_prefix(' '))
        .unwrap_or_default()
}

/// The body of the command. `$ARGUMENTS` has to be in it: without it the expansion would append
/// the arguments as a block "User arguments:" at a place nobody chose.
fn body() -> String {
    [
        &format!(
            "Use the `{DYNAMIC_WORKFLOW_SKILL_NAME}` skill to design and launch a dynamic workflow for this request:"
        ),
        "",
        "$ARGUMENTS",
        "",
        "Decide the subagent topology before writing any code: how many subagents, which of them",
        "share a context, what result each one returns. Then write the script and call the",
        "`CreateWorkflow` tool. (`CreateWorkflow` is the dynamic-workflow tool. Do not use the",
        "legacy `Workflow` tool, and do not substitute the `Agent` tool.)",
        "",
    ]
    .join("\n")
}

/// `BUILTIN_WORKFLOW_COMMAND`.
pub fn builtin_workflow_command() -> CustomCommandContent {
    let content = body();
    let size = i64::try_from(content.len()).unwrap_or(i64::MAX);
    CustomCommandContent {
        bytes_read: size,
        content,
        metadata: CustomCommandMetadata {
            allowed_tools: Vec::new(),
            argument_hint: Some(builtin_workflow_command_argument_hint().to_string()),
            description: builtin_workflow_command_description().to_string(),
            disable_non_interactive: false,
            frontmatter_keys: ["description", "argument-hint", "skills"]
                .map(str::to_string)
                .to_vec(),
            model: None,
            name: BUILTIN_WORKFLOW_COMMAND_NAME.to_string(),
            path: format!("builtin:{BUILTIN_WORKFLOW_COMMAND_NAME}"),
            plugin: None,
            root_path: "builtin:".to_string(),
            scope: CustomCommandScope::System,
            skills: vec![DYNAMIC_WORKFLOW_SKILL_NAME.to_string()],
            source: CustomCommandSource::Zcode,
        },
        size_bytes: size,
        truncated: false,
    }
}

/// `expandBuiltinWorkflowCommandPrompt(args)`.
pub fn expand_builtin_workflow_command_prompt(args: &str) -> String {
    expand_custom_command_prompt(args, &builtin_workflow_command()).prompt
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::Value;

    /// The rows `workflow-command` and `expand` of lanes/t23/builtin_commands_probe.out.
    #[test]
    fn the_command_and_its_expansion_are_the_originals() {
        let mut rows = 0;
        for line in include_str!("../../../lanes/t23/builtin_commands_probe.out").lines() {
            let row: Value = serde_json::from_str(line).expect("a row");
            match row[0].as_str() {
                // As values: the original writes this object's keys in alphabetical order, and
                // the command is never written out as JSON.
                Some("workflow-command") => {
                    let command = serde_json::to_value(builtin_workflow_command()).expect("JSON");
                    assert_eq!(command, row[1]);
                }
                Some("expand") => {
                    let args = row[1].as_str().expect("arguments");
                    assert_eq!(expand_builtin_workflow_command_prompt(args), row[2]);
                }
                _ => continue,
            }
            rows += 1;
        }
        assert_eq!(rows, 7);
    }
}
