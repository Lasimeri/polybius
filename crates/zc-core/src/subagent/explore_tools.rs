//! Port of `apps/zcode-cli/packages/core/src/subagent/explore-tools.ts`: the tool set of the
//! file-search subagent Explore. The direct branch offers Glob and Grep; the embedded search
//! branch searches through Bash's `find` and `grep`. The list deliberately holds no file writing
//! tool (Write, Edit, ApplyPatch), so Bash is the only way to a side effect. Explore inherits the
//! parent session's permission mode and plan state; whether a Bash command is read-only is
//! decided by the shell AST (a command that is not read-only asks or is denied by the parent's
//! mode), and the prompt forbids changes as well.

/// `EXPLORE_AGENT_ALLOWED_TOOLS`.
pub const EXPLORE_AGENT_ALLOWED_TOOLS: &[&str] = &[
    "ToolSearch",
    "DeferredToolCall",
    "Bash",
    "Glob",
    "Grep",
    "Read",
    "WebFetch",
    "WebSearch",
    "TodoWrite",
];

/// `EXPLORE_AGENT_EMBEDDED_SEARCH_ALLOWED_TOOLS`.
pub const EXPLORE_AGENT_EMBEDDED_SEARCH_ALLOWED_TOOLS: &[&str] = &[
    "ToolSearch",
    "DeferredToolCall",
    "Bash",
    "Read",
    "WebFetch",
    "WebSearch",
    "TodoWrite",
];

/// `EXPLORE_AGENT_DESCRIPTION_TOOL_PRIORITY`.
const EXPLORE_AGENT_DESCRIPTION_TOOL_PRIORITY: &[&str] = &[
    "Glob",
    "Grep",
    "Read",
    "Bash",
    "WebFetch",
    "WebSearch",
    "TodoWrite",
];

/// `buildExploreAllowedTools`.
pub fn build_explore_allowed_tools(
    embedded_search_enabled: Option<bool>,
) -> &'static [&'static str] {
    if embedded_search_enabled == Some(true) {
        EXPLORE_AGENT_EMBEDDED_SEARCH_ALLOWED_TOOLS
    } else {
        EXPLORE_AGENT_ALLOWED_TOOLS
    }
}

/// `formatExploreAllowedToolsForAgentDescription`: the allowed tools in the description's
/// priority order, then any other allowed tool except the two search plumbing tools.
pub fn format_explore_allowed_tools_for_agent_description(
    embedded_search_enabled: Option<bool>,
) -> String {
    let allowed = build_explore_allowed_tools(embedded_search_enabled);
    let prioritized = EXPLORE_AGENT_DESCRIPTION_TOOL_PRIORITY
        .iter()
        .filter(|tool| allowed.contains(tool));
    let unprioritized = allowed.iter().filter(|tool| {
        **tool != "ToolSearch"
            && **tool != "DeferredToolCall"
            && !EXPLORE_AGENT_DESCRIPTION_TOOL_PRIORITY.contains(tool)
    });
    prioritized
        .chain(unprioritized)
        .copied()
        .collect::<Vec<_>>()
        .join(", ")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_description_lists_the_tools_of_each_branch() {
        assert_eq!(
            format_explore_allowed_tools_for_agent_description(None),
            "Glob, Grep, Read, Bash, WebFetch, WebSearch, TodoWrite"
        );
        // The golden first request (ref/golden/req-001.json) was recorded on the embedded
        // search branch.
        assert_eq!(
            format_explore_allowed_tools_for_agent_description(Some(true)),
            "Read, Bash, WebFetch, WebSearch, TodoWrite"
        );
    }
}
