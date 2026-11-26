//! Port of `apps/zcode-cli/packages/core/src/tool/provider-visible-order.ts`: the order in which
//! tool contracts are offered to the model (the reference tools sorted by name, then the local
//! ones in registration order).
//!
//! `localeCompare` on these ASCII names is the ICU root order: letters compared without case
//! first. Every listed name starts with an upper-case letter and has no digits or punctuation, so
//! that order is the case-insensitive comparison used here.

const SORTED_PROVIDER_TOOL_NAMES: [&str; 31] = [
    "Agent",
    "AskUserQuestion",
    "Bash",
    "CronCreate",
    "CronDelete",
    "CronList",
    "CronUpdate",
    "Edit",
    "EnterPlanMode",
    "EnterWorktree",
    "ExitPlanMode",
    "ExitWorktree",
    "Glob",
    "Grep",
    "LSP",
    "NotebookEdit",
    "Read",
    "ScheduleWakeup",
    "Skill",
    "TaskCreate",
    "TaskGet",
    "TaskList",
    "TaskOutput",
    "TaskStop",
    "TaskUpdate",
    "TodoRead",
    "TodoWrite",
    "WebFetch",
    "WebSearch",
    "Workflow",
    "Write",
];

/// Orders tools for the provider: names of the reference set sorted, then the rest as given.
pub fn order_provider_visible_tool_contracts<T>(
    tools: Vec<T>,
    name: impl Fn(&T) -> &str,
) -> Vec<T> {
    let (mut reference, local): (Vec<T>, Vec<T>) = tools
        .into_iter()
        .partition(|tool| SORTED_PROVIDER_TOOL_NAMES.contains(&name(tool)));
    reference.sort_by(|left, right| {
        let (left, right) = (name(left), name(right));
        left.to_lowercase()
            .cmp(&right.to_lowercase())
            .then_with(|| right.cmp(left))
    });
    reference.extend(local);
    reference
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reference_tools_are_sorted_and_local_ones_follow_in_order() {
        let names = [
            "Write",
            "SendMessage",
            "Read",
            "ReplyToChannel",
            "Agent",
            "TodoRead",
            "TaskStop",
            "ReadSessionContext",
            "TaskOutput",
            "LSP",
        ];
        let ordered = order_provider_visible_tool_contracts(names.to_vec(), |name| name);
        assert_eq!(
            ordered,
            [
                "Agent",
                "LSP",
                "Read",
                "TaskOutput",
                "TaskStop",
                "TodoRead",
                "Write",
                "SendMessage",
                "ReplyToChannel",
                "ReadSessionContext"
            ]
        );
    }
}
