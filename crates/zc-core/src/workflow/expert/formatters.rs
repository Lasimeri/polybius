//! Port of `apps/zcode-cli/packages/core/src/workflow/expert/formatters.ts` (35 lines).
//!
//! An empty optional string is falsy in the original; `filled` keeps that test.

use zc_contracts::workflow::index::{ExpertWorkflowRunSnapshot, WorkflowNodeStatus};

fn filled(value: &Option<String>) -> Option<&str> {
    value.as_deref().filter(|text| !text.is_empty())
}

pub fn format_expert_workflow_status(snapshot: &ExpertWorkflowRunSnapshot) -> String {
    let mut lines = vec![
        format!("Expert workflow {}", snapshot.run_id),
        format!("Status: {}", snapshot.status.as_str()),
        format!("Task: {}", snapshot.task),
        format!("Directory: {}", snapshot.cwd),
        format!("Updated: {}", snapshot.updated_at),
        String::new(),
        "Phases:".to_string(),
    ];
    for phase in &snapshot.phases {
        let marker = match phase.status {
            WorkflowNodeStatus::Completed => "[x]",
            WorkflowNodeStatus::Active => ">",
            _ => "-",
        };
        let detail = filled(&phase.error)
            .map(|error| format!(" ({error})"))
            .unwrap_or_default();
        let activity_detail = match filled(&phase.activity_id) {
            Some(activity_id) => format!(
                " | activity {activity_id}{}",
                filled(&phase.session_id)
                    .map(|session_id| format!(" | session {session_id}"))
                    .unwrap_or_default()
            ),
            None => String::new(),
        };
        lines.push(format!(
            "  {marker} {}: {}{activity_detail}{detail}",
            phase.phase,
            phase.status.as_str()
        ));
    }
    if let Some(report_path) = filled(&snapshot.report_path) {
        lines.push(String::new());
        lines.push(format!("Report: {report_path}"));
    }
    lines.join("\n")
}

pub fn format_expert_workflow_completion(snapshot: &ExpertWorkflowRunSnapshot) -> String {
    let mut lines = vec![
        format!(
            "Expert workflow {} {}.",
            snapshot.run_id,
            snapshot.status.as_str()
        ),
        format!("Task: {}", snapshot.task),
    ];
    if let Some(report_path) = filled(&snapshot.report_path) {
        lines.push(format!("Report: {report_path}"));
    }
    lines
        .into_iter()
        .filter(|line| !line.is_empty())
        .collect::<Vec<_>>()
        .join("\n")
}

#[cfg(test)]
mod tests {
    use serde_json::Value;

    use super::*;
    use crate::workflow::scheduler::prompts::tests::snapshot_over;

    /// Rows of `lanes/t19/formatters_probe.ts`, compared byte for byte.
    #[test]
    fn formatters_match_the_original() {
        let rows = include_str!("../../../../../lanes/t19/formatters_probe.out");
        let mut replayed = 0;
        for line in rows.lines() {
            let row: Value = serde_json::from_str(line).expect("probe row is JSON");
            let snapshot = snapshot_over(&row[1]);
            assert_eq!(
                format_expert_workflow_status(&snapshot),
                row[2].as_str().expect("status"),
                "status of {}",
                row[0]
            );
            assert_eq!(
                format_expert_workflow_completion(&snapshot),
                row[3].as_str().expect("completion"),
                "completion of {}",
                row[0]
            );
            replayed += 1;
        }
        assert_eq!(replayed, 4);
    }
}
