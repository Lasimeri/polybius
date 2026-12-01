//! Port of `apps/zcode-cli/packages/core/src/tool/compat.ts`: the Agent tool and its Claude
//! Code-compatible alias Task, and the tool names a hook matcher of a tool also matches.

/// `AGENT_TOOL_NAME`.
pub const AGENT_TOOL_NAME: &str = "Agent";

/// `TASK_TOOL_NAME`.
pub const TASK_TOOL_NAME: &str = "Task";

/// `isSubagentDispatchToolName`: Agent or Task.
pub fn is_subagent_dispatch_tool_name(tool_name: Option<&str>) -> bool {
    matches!(tool_name, Some(AGENT_TOOL_NAME) | Some(TASK_TOOL_NAME))
}

/// The aliases of `hookMatcherAliasesByToolName`.
fn hook_matcher_aliases(tool_name: &str) -> &'static [&'static str] {
    match tool_name {
        AGENT_TOOL_NAME => &[TASK_TOOL_NAME],
        TASK_TOOL_NAME => &[AGENT_TOOL_NAME],
        "ApplyPatch" => &["Write", "Edit"],
        _ => &[],
    }
}

/// `hookMatcherToolNamesForTool`: the tool, then its aliases, without repeats.
pub fn hook_matcher_tool_names_for_tool(tool_name: &str) -> Vec<String> {
    let mut values = vec![tool_name.to_string()];
    for alias in hook_matcher_aliases(tool_name) {
        if !values.iter().any(|value| value == alias) {
            values.push(alias.to_string());
        }
    }
    values
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn agent_and_task_are_aliases_of_each_other() {
        assert!(is_subagent_dispatch_tool_name(Some("Task")));
        assert!(!is_subagent_dispatch_tool_name(Some("Bash")));
        assert!(!is_subagent_dispatch_tool_name(None));
        assert_eq!(hook_matcher_tool_names_for_tool("Agent"), ["Agent", "Task"]);
        assert_eq!(
            hook_matcher_tool_names_for_tool("ApplyPatch"),
            ["ApplyPatch", "Write", "Edit"]
        );
        assert_eq!(hook_matcher_tool_names_for_tool("Read"), ["Read"]);
    }
}
