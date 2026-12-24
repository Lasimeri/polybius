//! Port of `apps/zcode-cli/packages/core/src/tool/provider-visible-order.ts`: the order in which
//! tool contracts are offered to the model (the reference tools sorted by name, then the local
//! ones in registration order).
//!
//! `localeCompare` on these ASCII names is the ICU root order: letters compared without case
//! first. Every listed name starts with an upper-case letter and has no digits or punctuation, so
//! that order is the case-insensitive comparison used here.

use std::cmp::Ordering;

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
    reference.sort_by(|left, right| compare_reference_names(name(left), name(right)));
    reference.extend(local);
    reference
}

/// `left.localeCompare(right)` for texts of ASCII letters, the only ones the reference set holds.
fn compare_reference_names(left: &str, right: &str) -> Ordering {
    left.to_lowercase()
        .cmp(&right.to_lowercase())
        .then_with(|| right.cmp(left))
}

#[cfg(test)]
mod tests {
    use serde_json::Value;

    use super::*;
    use crate::tool::search::exposure::node_rows;

    /// The rows of one kind of lanes/t23/provider_order_probe.out (real node, the original's
    /// function).
    fn rows(kind: &str) -> Vec<Value> {
        let record = include_str!("../../../../lanes/t23/provider_order_probe.out");
        let rows = record.lines();
        let rows = rows.map(|line| serde_json::from_str::<Value>(line).expect("a row"));
        rows.filter(|row| row["kind"] == kind).collect()
    }

    #[test]
    fn reference_names_are_compared_as_node_compares_them() {
        let rows = rows("signs");
        let lefts: Vec<&str> = rows.iter().filter_map(|row| row["left"].as_str()).collect();
        assert_eq!(lefts, SORTED_PROVIDER_TOOL_NAMES);
        let (mut asked, mut wrong) = (0, Vec::new());
        for (left, row) in lefts.iter().zip(&rows) {
            let signs = row["signs"].as_array().expect("the signs");
            assert_eq!(signs.len(), lefts.len());
            for (right, sign) in lefts.iter().zip(signs) {
                asked += 1;
                let node = sign.as_i64().expect("a sign").cmp(&0);
                if compare_reference_names(left, right) != node {
                    wrong.push((left, right));
                }
            }
        }
        let first = &wrong[..wrong.len().min(5)];
        assert!(wrong.is_empty(), "{} of {asked}: {first:?}", wrong.len());
        assert_eq!(asked, 961);
        // The set's names are ASCII letters; so are the texts of nine pairs of the wider record.
        let letters =
            |text: &str| !text.is_empty() && text.bytes().all(|byte| byte.is_ascii_alphabetic());
        assert_eq!(node_rows::judge(letters, compare_reference_names), 9);
    }

    #[test]
    fn contracts_are_ordered_as_the_original_orders_them() {
        let rows = rows("order");
        assert_eq!(rows.len(), 5);
        for row in rows {
            let names = |key: &str| -> Vec<String> {
                serde_json::from_value(row[key].clone()).expect("names")
            };
            let ordered = order_provider_visible_tool_contracts(names("input"), String::as_str);
            assert!(ordered == names("output"), "{}", row["name"]);
        }
    }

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
