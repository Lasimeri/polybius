//! Port of `apps/zcode-cli/packages/bootstrap/src/builtin-prompt-command.ts` (126 lines): the
//! built-in commands that become a prompt, `/init` and `/workflow`.
//!
//! Differences from the TypeScript:
//! - `workingDirectory` is always given.
//! - The prompt of `/init` names this program's project directory and data root where the original
//!   names its own.

use zc_json::number::is_js_whitespace;
use zc_shared::data_root::ZCODE_DATA_ROOT_DIR_NAME;
use zc_shared::project_names::PROJECT_DIR_NAME;

use crate::builtin_workflow_command::{
    BUILTIN_WORKFLOW_COMMAND_NAME, expand_builtin_workflow_command_prompt,
};
use crate::workspace_hook_trust_cli::resolve;

const INIT_COMMAND_NAME: &str = "init";

/// `ResolveZCodeBuiltinPromptCommandOptions`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ResolveZCodeBuiltinPromptCommandOptions {
    /// The rollout gate of the dynamic workflows. ONLY an explicit `false` stops `/workflow`: the
    /// screen and the headless mode never set it, there the feature is always on. A stopped
    /// command gives `None` like an unknown one; `workflow` is a reserved name, so the custom
    /// commands refuse it as well and the text goes to the model as an ordinary prompt, in
    /// agreement with the catalogue, which leaves the command out.
    pub dynamic_workflow_enabled: Option<bool>,
    /// `workingDirectory`.
    pub working_directory: String,
}

/// `ResolvedZCodeBuiltinPromptCommand`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ResolvedZCodeBuiltinPromptCommand {
    /// The built-in command (`init` or `workflow`): the caller attaches the side effects of that
    /// command to it (such as the activation on demand).
    pub name: &'static str,
    /// The prompt.
    pub prompt: String,
}

/// The command and the arguments of a prompt `/name arguments`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct PromptCommandInvocation {
    pub args: String,
    pub name: String,
}

/// `resolveZCodeBuiltinPromptCommand(input, options)`: the prompt alone.
pub fn resolve_zcode_builtin_prompt_command(
    input: &str,
    options: &ResolveZCodeBuiltinPromptCommandOptions,
) -> Option<String> {
    resolve_zcode_builtin_prompt_command_invocation(input, options).map(|command| command.prompt)
}

/// `resolveZCodeBuiltinPromptCommandInvocation(input, options)`.
pub fn resolve_zcode_builtin_prompt_command_invocation(
    input: &str,
    options: &ResolveZCodeBuiltinPromptCommandOptions,
) -> Option<ResolvedZCodeBuiltinPromptCommand> {
    let invocation = parse_prompt_command_invocation(input)?;
    match invocation.name.as_str() {
        INIT_COMMAND_NAME => Some(ResolvedZCodeBuiltinPromptCommand {
            name: INIT_COMMAND_NAME,
            prompt: build_init_agents_prompt(&invocation.args, &options.working_directory),
        }),
        BUILTIN_WORKFLOW_COMMAND_NAME if options.dynamic_workflow_enabled != Some(false) => {
            Some(ResolvedZCodeBuiltinPromptCommand {
                name: BUILTIN_WORKFLOW_COMMAND_NAME,
                prompt: expand_builtin_workflow_command_prompt(&invocation.args),
            })
        }
        _ => None,
    }
}

/// `parseBuiltinPromptCommandInvocation(input)`: `^\/([^\s]+)(?:\s+([\s\S]*))?$` over the trimmed
/// text. custom_command_prompt.rs uses it too (the original has the same function there under
/// the name `parsePromptCustomCommandInvocation`).
pub(crate) fn parse_prompt_command_invocation(input: &str) -> Option<PromptCommandInvocation> {
    let command = input.trim_matches(is_js_whitespace).strip_prefix('/')?;
    let (name, args) = command
        .split_once(is_js_whitespace)
        .unwrap_or((command, ""));
    (!name.is_empty()).then(|| PromptCommandInvocation {
        args: args.trim_matches(is_js_whitespace).to_string(),
        name: name.to_lowercase(),
    })
}

/// `buildInitAgentsPrompt(params)`.
fn build_init_agents_prompt(args: &str, working_directory: &str) -> String {
    let in_workspace = |path: &str| resolve(&format!("{working_directory}/{path}"));
    let additional_instructions = if args.is_empty() {
        String::new()
    } else {
        format!("\nAdditional user instructions supplied with /init:\n```text\n{args}\n```")
    };
    let hidden = format!("{PROJECT_DIR_NAME}/AGENTS.md");
    [
        "You are running ZCode's built-in /init command.",
        "",
        "Your task is to create or update a concise workspace instruction file for future ZCode agents.",
        "",
        "Target:",
        &format!("- Workspace directory: {working_directory}"),
        &format!("- Instruction file: {}", in_workspace("AGENTS.md")),
        &format!(
            "- Existing hidden instruction candidates: {} and {}",
            in_workspace(&hidden),
            in_workspace(".agents/AGENTS.md")
        ),
        "- File name must be exactly AGENTS.md.",
        &format!(
            "- This command targets the current workspace only. Do not write ~/{ZCODE_DATA_ROOT_DIR_NAME}/AGENTS.md."
        ),
        &additional_instructions,
        "",
        "Process:",
        &format!(
            "1. First check whether {hidden} or .agents/AGENTS.md exists in the workspace. If either exists, tell the user they already have an instructions file, mention the path found, and stop without creating a new AGENTS.md."
        ),
        "2. Inspect the repository before writing. Prefer Read, Glob, Grep, and safe Bash commands such as ls, find, git status, and package-manager script inspection.",
        "3. If AGENTS.md already exists, read it first and update it with Edit instead of replacing it wholesale.",
        "4. If AGENTS.md does not exist, create it at the workspace root.",
        "5. Keep the file practical and short enough for future agents to read quickly.",
        "6. Include only project-specific facts future ZCode agents would otherwise miss.",
        "7. Ask the user only if a repository-specific decision cannot be inferred and would materially change the file.",
        "",
        "Recommended AGENTS.md content:",
        "- Repository purpose and major directories.",
        "- Build, typecheck, lint, and focused test commands discovered from the repo.",
        "- Architecture boundaries and layer rules that matter for edits.",
        "- Coding conventions, import/path rules, logging rules, UI/design rules, and platform compatibility constraints if present.",
        "- Known gotchas for desktop app, web, remote, stdio, protocols, or agent runtime if this repo has them.",
        "- Any documentation files that agents should read before changing sensitive areas.",
        "",
        "After creating or editing AGENTS.md, summarize the main sections you wrote and mention the file path.",
    ]
    .join("\n")
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{Value, json};
    use zc_shared::data_root::port_names;
    use zc_shared::project_names::ORIGINAL_PROJECT_DIR_NAME;

    /// The rows `resolve` of lanes/t23/builtin_commands_probe.out.
    #[test]
    fn the_recorded_inputs_resolve_as_the_original() {
        let mut rows = 0;
        for line in include_str!("../../../lanes/t23/builtin_commands_probe.out").lines() {
            let row: Value = serde_json::from_str(line).expect("a row");
            if row[0] != "resolve" {
                continue;
            }
            rows += 1;
            let input = row[1].as_str().expect("an input");
            let options = ResolveZCodeBuiltinPromptCommandOptions {
                dynamic_workflow_enabled: row[2]["dynamicWorkflowEnabled"].as_bool(),
                working_directory: row[2]["workingDirectory"]
                    .as_str()
                    .expect("a working directory")
                    .to_string(),
            };
            let actual = resolve_zcode_builtin_prompt_command_invocation(input, &options)
                .map(|command| json!({"name": command.name, "prompt": command.prompt}));
            let expected = port_names(&row[3].to_string()).replace(
                &format!("{ORIGINAL_PROJECT_DIR_NAME}/"),
                &format!("{PROJECT_DIR_NAME}/"),
            );
            assert_eq!(json!(actual).to_string(), expected, "{input:?}");
        }
        assert_eq!(rows, 17);
    }
}
