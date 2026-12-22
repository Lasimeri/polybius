//! Port of `apps/zcode-cli/packages/core/src/workflow/expert/retry-state.ts` (86 lines).
//!
//! `Pick<ExpertWorkflowRetryOptions, "activityId" | "nodeId" | "phase">` is
//! [`RetryStateOptions`]. A spread literal keeps the struct's schema key order.

use std::collections::HashSet;

use zc_contracts::workflow::index::{
    ExpertWorkflowRunSnapshot, WorkflowGraph, WorkflowGraphNode, WorkflowNodeStatus,
    WorkflowPhaseSnapshot, WorkflowRunStatus, derive_workflow_session_links,
};

use super::ids::phase_node_id;
use super::runtime_context::{ExpertWorkflowRuntimeContext, dedupe_workflow_node_changes};
use crate::workflow::lifecycle::{
    ReconcileWorkflowSnapshotForResumeOptions, WorkflowGraphNodeChange,
    reconcile_workflow_snapshot_for_resume,
};

#[derive(Debug, Clone, Default, PartialEq)]
pub struct RetryStateOptions {
    pub activity_id: Option<String>,
    pub node_id: Option<String>,
    pub phase: Option<String>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct PreparedRetry {
    pub node_changes: Vec<WorkflowGraphNodeChange>,
    pub snapshot: ExpertWorkflowRunSnapshot,
}

fn truthy(value: Option<&String>) -> Option<String> {
    value.filter(|text| !text.is_empty()).cloned()
}

fn failed_or_active(status: WorkflowNodeStatus) -> bool {
    matches!(
        status,
        WorkflowNodeStatus::Failed | WorkflowNodeStatus::Active
    )
}

pub fn prepare_snapshot_for_retry(
    ctx: &ExpertWorkflowRuntimeContext,
    snapshot: &ExpertWorkflowRunSnapshot,
    options: &RetryStateOptions,
) -> PreparedRetry {
    let timestamp = ctx.timestamp();
    let activity = truthy(options.activity_id.as_ref()).and_then(|activity_id| {
        snapshot
            .activities
            .iter()
            .find(|entry| entry.activity_id == activity_id)
            .cloned()
    });
    // `??` keeps an empty string; only an absent value falls through.
    let phase: Option<String> = options
        .phase
        .clone()
        .or_else(|| activity.as_ref().map(|activity| activity.phase.clone()))
        .or_else(|| {
            snapshot
                .failure
                .as_ref()
                .and_then(|failure| failure.phase.clone())
        })
        .or_else(|| snapshot.current_phase.clone());
    let node_id: Option<String> = options
        .node_id
        .clone()
        .or_else(|| {
            activity
                .as_ref()
                .and_then(|activity| activity.node_id.clone())
        })
        .or_else(|| {
            snapshot
                .failure
                .as_ref()
                .and_then(|failure| failure.node_id.clone())
        });
    let truthy_phase = phase.clone().filter(|phase| !phase.is_empty());
    let mut node_scope_order: Vec<String> = Vec::new();
    match node_id.as_ref().filter(|id| !id.is_empty()) {
        Some(node_id) => node_scope_order.push(node_id.clone()),
        None => {
            for node in &snapshot.graph.nodes {
                let in_phase = match &truthy_phase {
                    None => true,
                    Some(phase) => {
                        node.phase.as_deref() == Some(phase.as_str())
                            || node.id == phase_node_id(phase)
                    }
                };
                if in_phase && failed_or_active(node.status) && !node_scope_order.contains(&node.id)
                {
                    node_scope_order.push(node.id.clone());
                }
            }
        }
    }
    let node_scope: HashSet<String> = node_scope_order.iter().cloned().collect();
    let resume_repair = reconcile_workflow_snapshot_for_resume(
        snapshot,
        &ReconcileWorkflowSnapshotForResumeOptions {
            node_ids: (!node_scope.is_empty()).then(|| node_scope_order.clone()),
            timestamp: timestamp.clone(),
            ..ReconcileWorkflowSnapshotForResumeOptions::default()
        },
    );
    let mut node_changes = resume_repair.node_changes.clone();
    let reset_nodes: Vec<WorkflowGraphNode> = resume_repair
        .snapshot
        .graph
        .nodes
        .iter()
        .map(|node| {
            if !node_scope.contains(&node.id) || !failed_or_active(node.status) {
                return node.clone();
            }
            node_changes.push(WorkflowGraphNodeChange {
                node_id: node.id.clone(),
                phase: node.phase.clone(),
                status: WorkflowNodeStatus::Pending,
            });
            let mut next = node.clone();
            next.error = None;
            next.status = WorkflowNodeStatus::Pending;
            next
        })
        .collect();
    let reset_phases: Vec<WorkflowPhaseSnapshot> = resume_repair
        .snapshot
        .phases
        .iter()
        .map(|entry| {
            if let Some(phase) = &truthy_phase
                && entry.phase == *phase
                && failed_or_active(entry.status)
            {
                let mut next = entry.clone();
                next.completed_at = None;
                next.error = None;
                next.status = WorkflowNodeStatus::Pending;
                return next;
            }
            entry.clone()
        })
        .collect();
    let repaired = &resume_repair.snapshot;
    let mut next = repaired.clone();
    next.failure = None;
    next.graph = WorkflowGraph {
        collections: repaired.graph.collections.clone(),
        edges: repaired.graph.edges.clone(),
        nodes: reset_nodes,
    };
    next.pause_reason = None;
    next.phases = reset_phases;
    next.recovery_actions = Vec::new();
    next.session_links = derive_workflow_session_links(&repaired.activities, &repaired.run_id);
    next.status = WorkflowRunStatus::Running;
    next.updated_at = timestamp;
    PreparedRetry {
        node_changes: dedupe_workflow_node_changes(&node_changes),
        snapshot: next,
    }
}
