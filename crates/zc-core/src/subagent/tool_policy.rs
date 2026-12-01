//! Port of `apps/zcode-cli/packages/core/src/subagent/tool-policy.ts`: the tools a subagent never
//! gets. A child has no plan approval surface of its own: offering the plan tools would let
//! ExitPlanMode wait for the user's confirmation and hang the parent turn, so every child's tool
//! set drops them.

use zc_contracts::tools::plan_mode::{ENTER_PLAN_MODE_TOOL_NAME, EXIT_PLAN_MODE_TOOL_NAME};

use crate::tool::tool_visibility::filter_disallowed_tool_names;

/// `SUBAGENT_CHILD_FORCED_DISALLOWED_TOOLS`.
pub const SUBAGENT_CHILD_FORCED_DISALLOWED_TOOLS: [&str; 2] =
    [ENTER_PLAN_MODE_TOOL_NAME, EXIT_PLAN_MODE_TOOL_NAME];

/// `buildSubagentChildDisallowRules`: the forced rules, then the profile's.
pub fn build_subagent_child_disallow_rules(disallowed_tools: Option<&[String]>) -> Vec<String> {
    SUBAGENT_CHILD_FORCED_DISALLOWED_TOOLS
        .iter()
        .map(|name| name.to_string())
        .chain(disallowed_tools.unwrap_or_default().iter().cloned())
        .collect()
}

/// `filterSubagentChildToolNames`.
pub fn filter_subagent_child_tool_names(
    tool_names: &[String],
    disallowed_tools: Option<&[String]>,
) -> Vec<String> {
    filter_disallowed_tool_names(
        tool_names,
        Some(&build_subagent_child_disallow_rules(disallowed_tools)),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_child_never_gets_the_plan_tools() {
        let names: Vec<String> = ["Read", "EnterPlanMode", "Bash", "ExitPlanMode", "Write"]
            .iter()
            .map(|name| name.to_string())
            .collect();
        assert_eq!(
            filter_subagent_child_tool_names(&names, Some(&["Write(x)".to_string()])),
            vec!["Read".to_string(), "Bash".to_string()]
        );
        assert_eq!(
            build_subagent_child_disallow_rules(None),
            vec!["EnterPlanMode".to_string(), "ExitPlanMode".to_string()]
        );
    }
}
