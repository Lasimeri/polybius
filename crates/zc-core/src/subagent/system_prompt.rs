//! Port of `apps/zcode-cli/packages/core/src/subagent/system-prompt.ts`: the notes every
//! subagent's system prompt carries and its environment block. The notes' two dashes are U+2014,
//! as in the original.
//!
//! Difference: the model is the context builder's [`ContextModel`] (provider and model id, all
//! the original reads of its `Model`).

use crate::context::sections::env_info::is_env_info_git_repository;
use crate::context::types::{ContextModel, EnvInfo};

/// `SubagentEnvironmentContextOptions`.
#[derive(Debug, Clone, Copy)]
pub struct SubagentEnvironmentContextOptions<'a> {
    /// The agent's prompt (not read by the block).
    pub agent_prompt: &'a str,
    /// The environment facts.
    pub env_info: &'a EnvInfo,
    /// The child's model.
    pub model: Option<&'a ContextModel>,
}

/// `buildSubagentCommonNotes`.
pub fn build_subagent_common_notes() -> String {
    [
        "Notes:",
        "- Agent threads always have their cwd reset between bash calls, as a result please only use absolute file paths.",
        "- In your final response, share file paths (always absolute, never relative) that are relevant to the task. Include code snippets only when the exact text is load-bearing (e.g., a bug you found, a function signature the caller asked for) \u{2014} do not recap code you merely read.",
        "- For clear communication with the user the assistant MUST avoid using emojis.",
        "- Do not use a colon before tool calls. Text like \"Let me read the file:\" followed by a read tool call should just be \"Let me read the file.\" with a period.",
        "- Do NOT Write report/summary/findings/analysis .md files. Return findings directly as your final assistant message \u{2014} the parent agent reads your text output, not files you create.",
    ]
    .join("\n")
}

/// `buildSubagentEnvironmentContext`.
pub fn build_subagent_environment_context(
    options: SubagentEnvironmentContextOptions<'_>,
) -> String {
    let info = options.env_info;
    let mut lines = vec![
        "Here is useful information about the environment you are running in:".to_string(),
        "<env>".to_string(),
        format!("Working directory: {}", info.cwd),
        format!(
            "Is directory a git repo: {}",
            if is_env_info_git_repository(info) {
                "Yes"
            } else {
                "No"
            }
        ),
        format!("Platform: {}", info.platform),
        format!("Shell: {}", info.shell),
        format!("OS Version: {}", info.os_version),
        "</env>".to_string(),
    ];
    if let Some(model) = options.model {
        lines.push(format!(
            "You are powered by the model named {}/{}.",
            model.provider_id, model.model_id
        ));
    }
    lines.join("\n")
}
