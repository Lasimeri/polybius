//! Port of `packages/services/src/zcode-agent/automationToolPolicy.ts` (24 lines): the tools that a
//! turn started by a schedule may not call.
//!
//! The second list is for a turn dispatched for an idle hour: such a turn must not create another
//! task of its kind, or it would schedule itself without end; reading the list of those tasks stays
//! allowed. The two lists are kept apart on purpose: a turn of a cron schedule may create a task
//! for an idle hour, and one common list would deny it that.
//!
//! Proven by the `tool-names` row and the 18 `denylist` rows of lanes/t26/group_e_probe.out (node
//! 26.15.0; 24.14.0, which the original pins, is not measured).

/// The tools that change a cron schedule.
pub const AUTOMATION_MUTATION_TOOL_NAMES: [&str; 3] = ["CronCreate", "CronUpdate", "CronDelete"];

/// The tools that create a task for an idle hour.
pub const OFF_PEAK_MUTATION_TOOL_NAMES: [&str; 1] = ["OffPeakCreate"];

/// `current` with the tools that change a cron schedule, each name once.
pub fn merge_automation_mutation_tool_denylist(current: Option<&[String]>) -> Vec<String> {
    merged(current, &AUTOMATION_MUTATION_TOOL_NAMES)
}

/// `current` with the tools that create a task for an idle hour, each name once.
pub fn merge_off_peak_mutation_tool_denylist(current: Option<&[String]>) -> Vec<String> {
    merged(current, &OFF_PEAK_MUTATION_TOOL_NAMES)
}

/// The names of both lists in the order in which each stands first.
fn merged(current: Option<&[String]>, added: &[&str]) -> Vec<String> {
    let current = current.unwrap_or_default().iter().map(String::as_str);
    let mut names: Vec<String> = Vec::new();
    for name in current.chain(added.iter().copied()) {
        if !names.iter().any(|standing| standing == name) {
            names.push(name.to_owned());
        }
    }
    names
}

#[cfg(test)]
mod tests {
    use serde_json::{Value, json};

    use super::*;

    fn rows(kind: &str) -> Vec<Value> {
        include_str!("../../../../lanes/t26/group_e_probe.out")
            .lines()
            .map(|line| serde_json::from_str::<Value>(line).expect("a row"))
            .filter(|row| row["kind"] == kind)
            .collect()
    }

    #[test]
    fn a_denylist_grows_as_the_rows_say() {
        let names = rows("tool-names");
        assert_eq!(names.len(), 1);
        assert_eq!(
            names[0]["automation"],
            json!(AUTOMATION_MUTATION_TOOL_NAMES)
        );
        assert_eq!(names[0]["offPeak"], json!(OFF_PEAK_MUTATION_TOOL_NAMES));

        let rows = rows("denylist");
        assert_eq!(rows.len(), 18);
        for row in &rows {
            let current: Option<Vec<String>> = row
                .get("current")
                .map(|current| serde_json::from_value(current.clone()).expect("the list of a row"));
            let merge = match row["name"].as_str().expect("a name") {
                "automation" => merge_automation_mutation_tool_denylist,
                "offPeak" => merge_off_peak_mutation_tool_denylist,
                other => panic!("no function for {other}"),
            };
            assert_eq!(row["answer"], json!(merge(current.as_deref())), "{row}");
        }
    }
}
