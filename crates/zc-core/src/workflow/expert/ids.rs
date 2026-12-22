//! Port of `apps/zcode-cli/packages/core/src/workflow/expert/ids.ts` (29 lines).
//!
//! The two regular expressions of `safeArtifactName` (`/[^a-zA-Z0-9._-]+/g` replaced by `-`,
//! then leading and trailing dashes trimmed) are written as character scans; a character outside
//! the Basic Multilingual Plane is two UTF-16 units in JavaScript but falls into the same run, so
//! the result is the same.

use zc_contracts::workflow::index::{
    WorkflowGraph, WorkflowGraphEdge, WorkflowGraphNodeKind, WorkflowRunStatus,
};

pub fn phase_node_id(phase: &str) -> String {
    format!("phase:{phase}")
}

pub fn edge_id(edge: &WorkflowGraphEdge) -> String {
    format!("{}->{}", edge.from, edge.to)
}

pub fn executable_node_ids_for_phase(graph: &WorkflowGraph, phase: &str) -> Vec<String> {
    let task_ids: Vec<String> = graph
        .nodes
        .iter()
        .filter(|node| {
            node.kind == WorkflowGraphNodeKind::Task
                && (node.phase.as_deref() == Some(phase)
                    || node.phase.as_deref().is_none_or(str::is_empty))
        })
        .map(|node| node.id.clone())
        .collect();
    if task_ids.is_empty() {
        vec![phase_node_id(phase)]
    } else {
        task_ids
    }
}

fn is_artifact_name_char(c: char) -> bool {
    c.is_ascii_alphanumeric() || c == '.' || c == '_' || c == '-'
}

pub fn safe_artifact_name(value: &str) -> String {
    let mut replaced = String::with_capacity(value.len());
    let mut in_run = false;
    for c in value.chars() {
        if is_artifact_name_char(c) {
            replaced.push(c);
            in_run = false;
        } else if !in_run {
            replaced.push('-');
            in_run = true;
        }
    }
    let safe = replaced.trim_matches('-');
    if safe.is_empty() {
        "workflow".to_string()
    } else {
        safe.to_string()
    }
}

pub fn safe_run_id_segment(value: &str) -> String {
    safe_artifact_name(value).replace('.', "-")
}

pub fn is_terminal_status(status: WorkflowRunStatus) -> bool {
    matches!(
        status,
        WorkflowRunStatus::Completed | WorkflowRunStatus::Failed | WorkflowRunStatus::Cancelled
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use zc_contracts::workflow::index::{WorkflowGraphNode, WorkflowNodeStatus};

    /// Rows printed by `lanes/t19/ids_probe.ts`: input, `safeArtifactName`, `safeRunIdSegment`.
    #[test]
    fn safe_names_match_the_original() {
        let cases = include_str!("../../../../../lanes/t19/ids_probe.out");
        let mut replayed = 0;
        for line in cases.lines() {
            let row: serde_json::Value = serde_json::from_str(line).expect("probe row is JSON");
            let input = row[0].as_str().expect("input");
            assert_eq!(
                safe_artifact_name(input),
                row[1].as_str().expect("name"),
                "{line}"
            );
            assert_eq!(
                safe_run_id_segment(input),
                row[2].as_str().expect("seg"),
                "{line}"
            );
            replayed += 1;
        }
        assert!(replayed > 0);
    }

    fn node(id: &str, kind: WorkflowGraphNodeKind, phase: Option<&str>) -> WorkflowGraphNode {
        WorkflowGraphNode {
            collection_id: None,
            id: id.to_string(),
            attempts: None,
            depends_on: Vec::new(),
            description: None,
            error: None,
            kind,
            phase: phase.map(str::to_string),
            prompt: None,
            reopen_attempts: None,
            status: WorkflowNodeStatus::Pending,
            title: id.to_string(),
        }
    }

    #[test]
    fn executable_node_ids() {
        let graph = WorkflowGraph {
            collections: None,
            edges: Vec::new(),
            nodes: vec![
                node("a", WorkflowGraphNodeKind::Task, Some("plan")),
                node("b", WorkflowGraphNodeKind::Task, None),
                node("c", WorkflowGraphNodeKind::Task, Some("other")),
                node("d", WorkflowGraphNodeKind::Phase, Some("plan")),
                node("e", WorkflowGraphNodeKind::Task, Some("")),
            ],
        };
        assert_eq!(
            executable_node_ids_for_phase(&graph, "plan"),
            ["a", "b", "e"]
        );
        let empty = WorkflowGraph {
            collections: None,
            edges: Vec::new(),
            nodes: Vec::new(),
        };
        assert_eq!(executable_node_ids_for_phase(&empty, "x"), ["phase:x"]);
        assert_eq!(
            edge_id(&WorkflowGraphEdge {
                from: "a".into(),
                to: "b".into()
            }),
            "a->b"
        );
        assert!(is_terminal_status(WorkflowRunStatus::Cancelled));
        assert!(!is_terminal_status(WorkflowRunStatus::Paused));
    }
}
