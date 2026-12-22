//! Port of `apps/zcode-cli/packages/core/src/workflow/lifecycle.ts` (590 lines).
//!
//! The generic `TSnapshot extends WorkflowRunSnapshot` is [`WorkflowRunSnapshot`] itself
//! (`ExpertWorkflowRunSnapshot` is the same type in `zc-contracts`). A thrown `Error` is
//! [`RuntimeError::new`] with the original's text; the `ZodError` of a schema `parse` is a
//! `RuntimeError` named `"ZodError"` with zod 3's message (ruling R-SCHEMA-1). A spread literal
//! (`{ ...node, error, status }`) keeps the struct's schema key order.

use std::collections::{HashMap, HashSet, VecDeque};

use zc_contracts::workflow::index::{
    WorkflowActivitySnapshot, WorkflowGraph, WorkflowGraphCollection, WorkflowGraphEdge,
    WorkflowGraphNode, WorkflowGraphSeed, WorkflowNodePromptUpdate, WorkflowNodePromptUpdateSet,
    WorkflowNodeStatus, WorkflowPhaseSnapshot, WorkflowRunSnapshot, WorkflowRunStatus,
    derive_workflow_session_links, workflow_graph_seed_schema,
    workflow_node_prompt_update_set_schema,
};

use crate::runtime::types::RuntimeError;

#[derive(Debug, Clone, PartialEq)]
pub struct WorkflowGraphNodeChange {
    pub node_id: String,
    pub phase: Option<String>,
    pub status: WorkflowNodeStatus,
}

#[derive(Debug, Clone, PartialEq)]
pub struct WorkflowSnapshotLifecycleResult {
    pub activity_ids: Vec<String>,
    pub changed: bool,
    pub node_changes: Vec<WorkflowGraphNodeChange>,
    pub phase_ids: Vec<String>,
    pub snapshot: WorkflowRunSnapshot,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct ReconcileWorkflowSnapshotForResumeOptions {
    /// `Iterable<string>`.
    pub node_ids: Option<Vec<String>>,
    pub reason: Option<String>,
    pub reset_activities: Option<bool>,
    pub reset_phases: Option<bool>,
    pub timestamp: String,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct CancelWorkflowSnapshotOptions {
    pub reason: Option<String>,
    pub timestamp: String,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct ReopenWorkflowGraphNodeOptions {
    pub max_reopens: Option<i64>,
    pub node_id: String,
    pub reason: Option<String>,
    pub timestamp: String,
}

#[derive(Debug, Clone, PartialEq)]
pub struct ReopenWorkflowGraphNodeResult {
    pub changed: bool,
    pub node_change: WorkflowGraphNodeChange,
    pub reopen_attempts: i64,
    pub snapshot: WorkflowRunSnapshot,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct ApplyWorkflowGraphSeedOptions {
    pub phase: Option<String>,
    pub timestamp: String,
}

#[derive(Debug, Clone, PartialEq)]
pub struct ApplyWorkflowGraphSeedResult {
    pub added_collections: Vec<WorkflowGraphCollection>,
    pub added_edges: Vec<WorkflowGraphEdge>,
    pub added_nodes: Vec<WorkflowGraphNode>,
    pub changed: bool,
    pub snapshot: WorkflowRunSnapshot,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct ApplyWorkflowNodePromptUpdatesOptions {
    pub phase: String,
    pub timestamp: String,
}

#[derive(Debug, Clone, PartialEq)]
pub struct ApplyWorkflowNodePromptUpdatesResult {
    pub changed: bool,
    pub snapshot: WorkflowRunSnapshot,
    pub updated_nodes: Vec<WorkflowGraphNode>,
}

const DEFAULT_RESUME_RESET_REASON: &str =
    "Reset during workflow resume because the previous process stopped before completion.";
const DEFAULT_CANCEL_REASON: &str = "Workflow cancelled.";
const DEFAULT_REOPEN_REASON: &str = "Reopened by workflow critic.";

fn is_cancellable(status: WorkflowNodeStatus) -> bool {
    matches!(
        status,
        WorkflowNodeStatus::Active | WorkflowNodeStatus::Pending
    )
}

fn is_reopenable(status: WorkflowNodeStatus) -> bool {
    matches!(
        status,
        WorkflowNodeStatus::Completed | WorkflowNodeStatus::Failed | WorkflowNodeStatus::Skipped
    )
}

fn with_graph_nodes(
    snapshot: &WorkflowRunSnapshot,
    nodes: Vec<WorkflowGraphNode>,
) -> WorkflowGraph {
    WorkflowGraph {
        collections: snapshot.graph.collections.clone(),
        edges: snapshot.graph.edges.clone(),
        nodes,
    }
}

pub fn reconcile_workflow_snapshot_for_resume(
    snapshot: &WorkflowRunSnapshot,
    options: &ReconcileWorkflowSnapshotForResumeOptions,
) -> WorkflowSnapshotLifecycleResult {
    let reason = options
        .reason
        .clone()
        .unwrap_or_else(|| DEFAULT_RESUME_RESET_REASON.to_string());
    let node_scope: Option<HashSet<String>> = options
        .node_ids
        .as_ref()
        .map(|ids| ids.iter().cloned().collect());
    let reset_activities = options.reset_activities.unwrap_or(true);
    let reset_phases = options.reset_phases.unwrap_or(true);
    let mut node_changes: Vec<WorkflowGraphNodeChange> = Vec::new();
    let mut reset_phase_ids_from_nodes: HashSet<String> = HashSet::new();

    let nodes: Vec<WorkflowGraphNode> = snapshot
        .graph
        .nodes
        .iter()
        .map(|node| {
            if node.status != WorkflowNodeStatus::Active || !is_in_scope(&node.id, &node_scope) {
                return node.clone();
            }
            node_changes.push(node_change(node, WorkflowNodeStatus::Pending));
            if let Some(phase) = node.phase.as_ref().filter(|phase| !phase.is_empty()) {
                reset_phase_ids_from_nodes.insert(phase.clone());
            }
            let mut next = node.clone();
            next.error = Some(reason.clone());
            next.status = WorkflowNodeStatus::Pending;
            next
        })
        .collect();

    let mut phase_ids: Vec<String> = Vec::new();
    let phases: Vec<WorkflowPhaseSnapshot> = snapshot
        .phases
        .iter()
        .map(|phase| {
            if !reset_phases
                || phase.status != WorkflowNodeStatus::Active
                || !should_repair_phase(&phase.phase, &node_scope, &reset_phase_ids_from_nodes)
            {
                return phase.clone();
            }
            phase_ids.push(phase.phase.clone());
            reset_phase_for_retry(phase, &reason)
        })
        .collect();

    let mut activity_ids: Vec<String> = Vec::new();
    let activities: Vec<WorkflowActivitySnapshot> = snapshot
        .activities
        .iter()
        .map(|activity| {
            if !reset_activities
                || activity.status != WorkflowNodeStatus::Active
                || !should_repair_activity(activity, &node_scope, &reset_phase_ids_from_nodes)
            {
                return activity.clone();
            }
            activity_ids.push(activity.activity_id.clone());
            close_activity(
                activity,
                WorkflowNodeStatus::Cancelled,
                &options.timestamp,
                &reason,
            )
        })
        .collect();

    let changed = !node_changes.is_empty() || !phase_ids.is_empty() || !activity_ids.is_empty();
    let snapshot = if changed {
        let mut next = snapshot.clone();
        next.session_links = derive_workflow_session_links(&activities, &snapshot.run_id);
        next.activities = activities;
        next.graph = with_graph_nodes(snapshot, nodes);
        next.phases = phases;
        next.updated_at = options.timestamp.clone();
        next
    } else {
        snapshot.clone()
    };
    WorkflowSnapshotLifecycleResult {
        activity_ids,
        changed,
        node_changes,
        phase_ids,
        snapshot,
    }
}

pub fn cancel_workflow_snapshot(
    snapshot: &WorkflowRunSnapshot,
    options: &CancelWorkflowSnapshotOptions,
) -> WorkflowSnapshotLifecycleResult {
    let reason = options
        .reason
        .clone()
        .unwrap_or_else(|| DEFAULT_CANCEL_REASON.to_string());
    let mut node_changes: Vec<WorkflowGraphNodeChange> = Vec::new();

    let nodes: Vec<WorkflowGraphNode> = snapshot
        .graph
        .nodes
        .iter()
        .map(|node| {
            if !is_cancellable(node.status) {
                return node.clone();
            }
            node_changes.push(node_change(node, WorkflowNodeStatus::Cancelled));
            let mut next = node.clone();
            next.error = Some(reason.clone());
            next.status = WorkflowNodeStatus::Cancelled;
            next
        })
        .collect();

    let mut phase_ids: Vec<String> = Vec::new();
    let phases: Vec<WorkflowPhaseSnapshot> = snapshot
        .phases
        .iter()
        .map(|phase| {
            if !is_cancellable(phase.status) {
                return phase.clone();
            }
            phase_ids.push(phase.phase.clone());
            close_phase(
                phase,
                WorkflowNodeStatus::Cancelled,
                &options.timestamp,
                &reason,
            )
        })
        .collect();

    let mut activity_ids: Vec<String> = Vec::new();
    let activities: Vec<WorkflowActivitySnapshot> = snapshot
        .activities
        .iter()
        .map(|activity| {
            if !is_cancellable(activity.status) {
                return activity.clone();
            }
            activity_ids.push(activity.activity_id.clone());
            close_activity(
                activity,
                WorkflowNodeStatus::Cancelled,
                &options.timestamp,
                &reason,
            )
        })
        .collect();

    let changed = snapshot.status != WorkflowRunStatus::Cancelled
        || snapshot.completed_at.as_deref() != Some(options.timestamp.as_str())
        || !node_changes.is_empty()
        || !phase_ids.is_empty()
        || !activity_ids.is_empty();

    let snapshot = if changed {
        let mut next = snapshot.clone();
        next.session_links = derive_workflow_session_links(&activities, &snapshot.run_id);
        next.activities = activities;
        next.completed_at = Some(options.timestamp.clone());
        next.graph = with_graph_nodes(snapshot, nodes);
        next.phases = phases;
        next.status = WorkflowRunStatus::Cancelled;
        next.updated_at = options.timestamp.clone();
        next
    } else {
        snapshot.clone()
    };
    WorkflowSnapshotLifecycleResult {
        activity_ids,
        changed,
        node_changes,
        phase_ids,
        snapshot,
    }
}

pub fn reopen_workflow_graph_node(
    snapshot: &WorkflowRunSnapshot,
    options: &ReopenWorkflowGraphNodeOptions,
) -> Result<ReopenWorkflowGraphNodeResult, RuntimeError> {
    let Some(node) = snapshot
        .graph
        .nodes
        .iter()
        .find(|item| item.id == options.node_id)
    else {
        return Err(RuntimeError::new(format!(
            "Workflow graph node not found: {}",
            options.node_id
        )));
    };
    if !is_reopenable(node.status) {
        return Err(RuntimeError::new(format!(
            "Cannot reopen workflow node \"{}\": status is \"{}\", expected completed, failed, or skipped",
            options.node_id,
            node.status.as_str()
        )));
    }

    let max_reopens = options.max_reopens.unwrap_or(2);
    let reopen_attempts = node.reopen_attempts.unwrap_or(0);
    if reopen_attempts >= max_reopens {
        return Err(RuntimeError::new(format!(
            "Workflow node \"{}\" already reopened {}x (max={})",
            options.node_id, reopen_attempts, max_reopens
        )));
    }

    let next_attempts = reopen_attempts + 1;
    let reason = options
        .reason
        .clone()
        .unwrap_or_else(|| DEFAULT_REOPEN_REASON.to_string());
    let nodes: Vec<WorkflowGraphNode> = snapshot
        .graph
        .nodes
        .iter()
        .map(|item| {
            if item.id != options.node_id {
                return item.clone();
            }
            let mut next = item.clone();
            next.error = Some(reason.clone());
            next.reopen_attempts = Some(next_attempts);
            next.status = WorkflowNodeStatus::Pending;
            next
        })
        .collect();

    let mut next = snapshot.clone();
    next.graph = with_graph_nodes(snapshot, nodes);
    next.updated_at = options.timestamp.clone();
    Ok(ReopenWorkflowGraphNodeResult {
        changed: true,
        node_change: node_change(node, WorkflowNodeStatus::Pending),
        reopen_attempts: next_attempts,
        snapshot: next,
    })
}

pub fn apply_workflow_graph_seed(
    snapshot: &WorkflowRunSnapshot,
    seed: &WorkflowGraphSeed,
    options: &ApplyWorkflowGraphSeedOptions,
) -> Result<ApplyWorkflowGraphSeedResult, RuntimeError> {
    let raw = serde_json::to_value(seed).map_err(|error| RuntimeError::new(error.to_string()))?;
    let parsed = zc_schema::zod3::parse(&workflow_graph_seed_schema(), &raw)
        .map_err(|error| RuntimeError::named("ZodError", error.to_string()))?;
    let parsed_seed: WorkflowGraphSeed =
        serde_json::from_value(parsed).map_err(|error| RuntimeError::new(error.to_string()))?;
    let existing_node_ids: HashSet<&str> = snapshot
        .graph
        .nodes
        .iter()
        .map(|node| node.id.as_str())
        .collect();
    let mut added_nodes: Vec<WorkflowGraphNode> = Vec::new();
    let mut pending_node_ids: HashSet<String> = HashSet::new();

    for node in &parsed_seed.nodes {
        if existing_node_ids.contains(node.id.as_str()) || pending_node_ids.contains(&node.id) {
            return Err(RuntimeError::new(format!(
                "Workflow graph seed returned duplicate node: {}",
                node.id
            )));
        }
        pending_node_ids.insert(node.id.clone());
        added_nodes.push(WorkflowGraphNode {
            collection_id: node.collection_id.clone(),
            id: node.id.clone(),
            attempts: None,
            depends_on: unique_strings(&node.depends_on),
            description: node.description.clone(),
            error: None,
            kind: node.kind,
            phase: node.phase.clone().or_else(|| options.phase.clone()),
            prompt: node.prompt.clone(),
            reopen_attempts: None,
            status: WorkflowNodeStatus::Pending,
            title: node.title.clone(),
        });
    }

    let added_edges = normalize_seed_edges(&snapshot.graph.edges, &added_nodes, &parsed_seed.edges);
    validate_added_edges(
        &snapshot.graph.nodes,
        &snapshot.graph.edges,
        &added_nodes,
        &added_edges,
    )?;

    let known_node_ids: HashSet<&str> = snapshot
        .graph
        .nodes
        .iter()
        .chain(added_nodes.iter())
        .map(|node| node.id.as_str())
        .collect();
    let existing_collection_ids: HashSet<&str> = snapshot
        .graph
        .collections
        .as_deref()
        .unwrap_or(&[])
        .iter()
        .map(|collection| collection.collection_id.as_str())
        .collect();
    let mut added_collections: Vec<WorkflowGraphCollection> = Vec::new();
    let mut pending_collection_ids: HashSet<String> = HashSet::new();
    for collection in &parsed_seed.collections {
        if existing_collection_ids.contains(collection.collection_id.as_str())
            || pending_collection_ids.contains(&collection.collection_id)
        {
            return Err(RuntimeError::new(format!(
                "Workflow graph seed returned duplicate collection: {}",
                collection.collection_id
            )));
        }
        pending_collection_ids.insert(collection.collection_id.clone());
        let implicit_node_ids = added_nodes
            .iter()
            .filter(|node| node.collection_id.as_deref() == Some(collection.collection_id.as_str()))
            .map(|node| node.id.clone());
        let all: Vec<String> = collection
            .node_ids
            .iter()
            .cloned()
            .chain(implicit_node_ids)
            .collect();
        let node_ids = unique_strings(&all);
        for node_id in &node_ids {
            if !known_node_ids.contains(node_id.as_str()) {
                return Err(RuntimeError::new(format!(
                    "Workflow graph seed collection \"{}\" references unknown node: {}",
                    collection.collection_id, node_id
                )));
            }
        }
        added_collections.push(WorkflowGraphCollection {
            analyzed_node_ids: None,
            collection_id: collection.collection_id.clone(),
            error_count: None,
            exhausted: None,
            explorable: collection.explorable,
            frontier_target: collection.frontier_target,
            goal: collection.goal.clone(),
            last_completion_at: None,
            last_graph_change_at: None,
            metric: collection.metric.clone(),
            node_ids: Some(node_ids),
            phase: collection.phase.clone().or_else(|| options.phase.clone()),
            planner_runs: None,
            status: None,
            title: collection.title.clone(),
        });
    }

    let changed =
        !added_nodes.is_empty() || !added_edges.is_empty() || !added_collections.is_empty();
    let snapshot = if changed {
        let mut next = snapshot.clone();
        let mut collections = snapshot.graph.collections.clone().unwrap_or_default();
        collections.extend(added_collections.iter().cloned());
        let mut edges = snapshot.graph.edges.clone();
        edges.extend(added_edges.iter().cloned());
        let mut nodes = snapshot.graph.nodes.clone();
        nodes.extend(added_nodes.iter().cloned());
        next.graph = WorkflowGraph {
            collections: Some(collections),
            edges,
            nodes,
        };
        next.updated_at = options.timestamp.clone();
        next
    } else {
        snapshot.clone()
    };
    Ok(ApplyWorkflowGraphSeedResult {
        added_collections,
        added_edges,
        added_nodes,
        changed,
        snapshot,
    })
}

pub fn apply_workflow_node_prompt_updates(
    snapshot: &WorkflowRunSnapshot,
    updates: &[WorkflowNodePromptUpdate],
    options: &ApplyWorkflowNodePromptUpdatesOptions,
) -> Result<ApplyWorkflowNodePromptUpdatesResult, RuntimeError> {
    let raw = serde_json::json!({ "nodes": updates });
    let parsed = zc_schema::zod3::parse(&workflow_node_prompt_update_set_schema(), &raw)
        .map_err(|error| RuntimeError::named("ZodError", error.to_string()))?;
    let parsed_updates: WorkflowNodePromptUpdateSet =
        serde_json::from_value(parsed).map_err(|error| RuntimeError::new(error.to_string()))?;
    let mut updates_by_node_id: HashMap<String, WorkflowNodePromptUpdate> = HashMap::new();
    let mut update_order: Vec<String> = Vec::new();
    for update in parsed_updates.nodes {
        if updates_by_node_id.contains_key(&update.id) {
            return Err(RuntimeError::new(format!(
                "Workflow node prompt update returned duplicate node: {}",
                update.id
            )));
        }
        update_order.push(update.id.clone());
        updates_by_node_id.insert(update.id.clone(), update);
    }
    if updates_by_node_id.is_empty() {
        return Ok(ApplyWorkflowNodePromptUpdatesResult {
            changed: false,
            snapshot: snapshot.clone(),
            updated_nodes: Vec::new(),
        });
    }

    let node_ids: HashSet<&str> = snapshot
        .graph
        .nodes
        .iter()
        .map(|node| node.id.as_str())
        .collect();
    for node_id in &update_order {
        if !node_ids.contains(node_id.as_str()) {
            return Err(RuntimeError::new(format!(
                "Workflow node prompt update references unknown node: {node_id}"
            )));
        }
    }

    let mut updated_nodes: Vec<WorkflowGraphNode> = Vec::new();
    let mut nodes: Vec<WorkflowGraphNode> = Vec::new();
    for node in &snapshot.graph.nodes {
        let Some(update) = updates_by_node_id.get(&node.id) else {
            nodes.push(node.clone());
            continue;
        };
        if let Some(phase) = &node.phase
            && phase != &options.phase
        {
            return Err(RuntimeError::new(format!(
                "Workflow node prompt update for \"{}\" targets phase \"{}\" but node belongs to \"{}\"",
                node.id, options.phase, phase
            )));
        }

        let mut next_node = node.clone();
        next_node.description = update.description.clone().or(node.description.clone());
        next_node.prompt = update.prompt.clone().or(node.prompt.clone());
        next_node.title = update.title.clone().unwrap_or_else(|| node.title.clone());
        if next_node.description == node.description
            && next_node.prompt == node.prompt
            && next_node.title == node.title
        {
            nodes.push(node.clone());
            continue;
        }
        updated_nodes.push(next_node.clone());
        nodes.push(next_node);
    }

    if updated_nodes.is_empty() {
        return Ok(ApplyWorkflowNodePromptUpdatesResult {
            changed: false,
            snapshot: snapshot.clone(),
            updated_nodes: Vec::new(),
        });
    }

    let mut next = snapshot.clone();
    next.graph = with_graph_nodes(snapshot, nodes);
    next.updated_at = options.timestamp.clone();
    Ok(ApplyWorkflowNodePromptUpdatesResult {
        changed: true,
        snapshot: next,
        updated_nodes,
    })
}

fn is_in_scope(value: &str, scope: &Option<HashSet<String>>) -> bool {
    scope.as_ref().is_none_or(|scope| scope.contains(value))
}

fn should_repair_phase(
    phase: &str,
    node_scope: &Option<HashSet<String>>,
    reset_phase_ids_from_nodes: &HashSet<String>,
) -> bool {
    if node_scope.is_none() {
        return true;
    }
    reset_phase_ids_from_nodes.contains(phase)
}

fn should_repair_activity(
    activity: &WorkflowActivitySnapshot,
    node_scope: &Option<HashSet<String>>,
    reset_phase_ids_from_nodes: &HashSet<String>,
) -> bool {
    let Some(scope) = node_scope else {
        return true;
    };
    if let Some(node_id) = activity.node_id.as_ref().filter(|id| !id.is_empty())
        && scope.contains(node_id)
    {
        return true;
    }
    reset_phase_ids_from_nodes.contains(&activity.phase)
}

fn node_change(node: &WorkflowGraphNode, status: WorkflowNodeStatus) -> WorkflowGraphNodeChange {
    WorkflowGraphNodeChange {
        node_id: node.id.clone(),
        phase: node.phase.clone().filter(|phase| !phase.is_empty()),
        status,
    }
}

fn reset_phase_for_retry(phase: &WorkflowPhaseSnapshot, reason: &str) -> WorkflowPhaseSnapshot {
    WorkflowPhaseSnapshot {
        artifact_path: None,
        activity_id: None,
        completed_at: None,
        error: Some(reason.to_string()),
        phase: phase.phase.clone(),
        session_id: None,
        started_at: None,
        status: WorkflowNodeStatus::Pending,
        trace_id: None,
        turn_id: None,
    }
}

fn close_phase(
    phase: &WorkflowPhaseSnapshot,
    status: WorkflowNodeStatus,
    timestamp: &str,
    reason: &str,
) -> WorkflowPhaseSnapshot {
    let mut next = phase.clone();
    next.completed_at = Some(
        phase
            .completed_at
            .clone()
            .unwrap_or_else(|| timestamp.to_string()),
    );
    next.error = Some(phase.error.clone().unwrap_or_else(|| reason.to_string()));
    next.status = status;
    next
}

fn close_activity(
    activity: &WorkflowActivitySnapshot,
    status: WorkflowNodeStatus,
    timestamp: &str,
    reason: &str,
) -> WorkflowActivitySnapshot {
    let mut next = activity.clone();
    next.completed_at = Some(
        activity
            .completed_at
            .clone()
            .unwrap_or_else(|| timestamp.to_string()),
    );
    next.error = Some(activity.error.clone().unwrap_or_else(|| reason.to_string()));
    next.status = status;
    next
}

fn normalize_seed_edges(
    existing_edges: &[WorkflowGraphEdge],
    added_nodes: &[WorkflowGraphNode],
    seed_edges: &[WorkflowGraphEdge],
) -> Vec<WorkflowGraphEdge> {
    let mut edges: Vec<WorkflowGraphEdge> = seed_edges
        .iter()
        .map(|edge| WorkflowGraphEdge {
            from: edge.from.clone(),
            to: edge.to.clone(),
        })
        .collect();
    let mut known_edge_ids: HashSet<String> = existing_edges
        .iter()
        .chain(edges.iter())
        .map(edge_id)
        .collect();
    for node in added_nodes {
        for dependency_id in &node.depends_on {
            let edge = WorkflowGraphEdge {
                from: dependency_id.clone(),
                to: node.id.clone(),
            };
            let id = edge_id(&edge);
            if known_edge_ids.contains(&id) {
                continue;
            }
            edges.push(edge);
            known_edge_ids.insert(id);
        }
    }
    edges
}

fn validate_added_edges(
    existing_nodes: &[WorkflowGraphNode],
    existing_edges: &[WorkflowGraphEdge],
    added_nodes: &[WorkflowGraphNode],
    added_edges: &[WorkflowGraphEdge],
) -> Result<(), RuntimeError> {
    let node_ids: HashSet<&str> = existing_nodes
        .iter()
        .chain(added_nodes.iter())
        .map(|node| node.id.as_str())
        .collect();
    let mut seen_edge_ids: HashSet<String> = existing_edges.iter().map(edge_id).collect();
    let mut pending_edges: Vec<WorkflowGraphEdge> = existing_edges.to_vec();
    for edge in added_edges {
        if edge.from == edge.to {
            return Err(RuntimeError::new(format!(
                "Workflow graph seed returned a self-loop edge: {} -> {}",
                edge.from, edge.to
            )));
        }
        if !node_ids.contains(edge.from.as_str()) {
            return Err(RuntimeError::new(format!(
                "Workflow graph seed returned an edge with unknown source node: {}",
                edge.from
            )));
        }
        if !node_ids.contains(edge.to.as_str()) {
            return Err(RuntimeError::new(format!(
                "Workflow graph seed returned an edge with unknown target node: {}",
                edge.to
            )));
        }
        let id = edge_id(edge);
        if seen_edge_ids.contains(&id) {
            return Err(RuntimeError::new(format!(
                "Workflow graph seed returned duplicate edge: {id}"
            )));
        }
        if would_form_cycle(&pending_edges, edge) {
            return Err(RuntimeError::new(format!(
                "Workflow graph seed returned an edge that would create a cycle: {id}"
            )));
        }
        seen_edge_ids.insert(id);
        pending_edges.push(edge.clone());
    }
    Ok(())
}

fn would_form_cycle(edges: &[WorkflowGraphEdge], new_edge: &WorkflowGraphEdge) -> bool {
    let mut outgoing: HashMap<&str, Vec<&str>> = HashMap::new();
    for edge in edges {
        outgoing
            .entry(edge.from.as_str())
            .or_default()
            .push(edge.to.as_str());
    }

    let mut visited: HashSet<&str> = HashSet::new();
    let mut queue: VecDeque<&str> = VecDeque::from([new_edge.to.as_str()]);
    while let Some(current) = queue.pop_front() {
        if current == new_edge.from {
            return true;
        }
        if !visited.insert(current) {
            continue;
        }
        if let Some(next) = outgoing.get(current) {
            queue.extend(next.iter().copied());
        }
    }
    false
}

fn edge_id(edge: &WorkflowGraphEdge) -> String {
    format!("{}->{}", edge.from, edge.to)
}

fn unique_strings(values: &[String]) -> Vec<String> {
    let mut seen: HashSet<&str> = HashSet::new();
    values
        .iter()
        .filter(|value| !value.is_empty() && seen.insert(value.as_str()))
        .cloned()
        .collect()
}

#[cfg(test)]
mod tests {
    use serde_json::{Value, json};

    use super::*;
    use crate::workflow::scheduler::prompts::tests::snapshot_over;

    fn brief(s: &WorkflowRunSnapshot) -> Value {
        json!({
            "nodes": s.graph.nodes.iter().map(|x| json!([
                x.id, x.status, x.error, x.reopen_attempts, x.title, x.prompt, x.description,
                x.phase, x.depends_on, x.collection_id, x.kind
            ])).collect::<Vec<_>>(),
            "edges": s.graph.edges.iter().map(edge_id).collect::<Vec<_>>(),
            "collections": s.graph.collections,
            "phases": s.phases,
            "activities": s.activities.iter().map(|a| json!([
                a.activity_id, a.status, a.completed_at, a.error
            ])).collect::<Vec<_>>(),
            "sessionLinks": s.session_links,
            "status": s.status,
            "completedAt": s.completed_at,
            "updatedAt": s.updated_at,
        })
    }

    fn change(change: &WorkflowGraphNodeChange) -> Value {
        let mut value = json!({ "nodeId": change.node_id });
        if let Some(phase) = &change.phase {
            value["phase"] = json!(phase);
        }
        value["status"] = json!(change.status);
        value
    }

    fn lifecycle(result: WorkflowSnapshotLifecycleResult) -> Value {
        json!({
            "activityIds": result.activity_ids,
            "changed": result.changed,
            "nodeChanges": result.node_changes.iter().map(change).collect::<Vec<_>>(),
            "phaseIds": result.phase_ids,
            "snapshot": brief(&result.snapshot),
        })
    }

    fn text(value: &Value, key: &str) -> Option<String> {
        value.get(key).and_then(Value::as_str).map(str::to_string)
    }

    /// Rows of `lanes/t19/lifecycle_probe.ts`, compared as JSON values. A row whose input
    /// cannot be built as the typed Rust argument (a seed node without `title`) is counted as
    /// not replayable.
    #[test]
    fn lifecycle_matches_the_original() {
        let rows = include_str!("../../../../lanes/t19/lifecycle_probe.out");
        let mut replayed = 0;
        let mut total = 0;
        for line in rows.lines() {
            total += 1;
            let row: Value = serde_json::from_str(line).expect("probe row is JSON");
            let input = &row[2];
            let snapshot = snapshot_over(&input["over"]);
            let options = &input["options"];
            let timestamp = text(options, "timestamp").expect("timestamp");
            let error = |error: RuntimeError| json!({ "error": error.message() });
            let got = match row[0].as_str().expect("function") {
                "reconcileWorkflowSnapshotForResume" => {
                    lifecycle(reconcile_workflow_snapshot_for_resume(
                        &snapshot,
                        &ReconcileWorkflowSnapshotForResumeOptions {
                            node_ids: options
                                .get("nodeIds")
                                .map(|ids| serde_json::from_value(ids.clone()).expect("ids")),
                            reason: text(options, "reason"),
                            reset_activities: options
                                .get("resetActivities")
                                .and_then(Value::as_bool),
                            reset_phases: options.get("resetPhases").and_then(Value::as_bool),
                            timestamp,
                        },
                    ))
                }
                "cancelWorkflowSnapshot" => lifecycle(cancel_workflow_snapshot(
                    &snapshot,
                    &CancelWorkflowSnapshotOptions {
                        reason: text(options, "reason"),
                        timestamp,
                    },
                )),
                "reopenWorkflowGraphNode" => match reopen_workflow_graph_node(
                    &snapshot,
                    &ReopenWorkflowGraphNodeOptions {
                        max_reopens: options.get("maxReopens").and_then(Value::as_i64),
                        node_id: text(options, "nodeId").expect("nodeId"),
                        reason: text(options, "reason"),
                        timestamp,
                    },
                ) {
                    Ok(r) => json!({
                        "changed": r.changed,
                        "nodeChange": change(&r.node_change),
                        "reopenAttempts": r.reopen_attempts,
                        "snapshot": brief(&r.snapshot),
                    }),
                    Err(e) => error(e),
                },
                "applyWorkflowGraphSeed" => {
                    let Ok(seed) =
                        serde_json::from_value::<WorkflowGraphSeed>(input["seed"].clone())
                    else {
                        continue;
                    };
                    match apply_workflow_graph_seed(
                        &snapshot,
                        &seed,
                        &ApplyWorkflowGraphSeedOptions {
                            phase: text(options, "phase"),
                            timestamp,
                        },
                    ) {
                        Ok(r) => json!({
                            "addedCollections": r.added_collections,
                            "addedEdges": r.added_edges,
                            "addedNodes": r.added_nodes,
                            "changed": r.changed,
                            "snapshot": brief(&r.snapshot),
                        }),
                        Err(e) => error(e),
                    }
                }
                "applyWorkflowNodePromptUpdates" => {
                    let updates: Vec<WorkflowNodePromptUpdate> =
                        serde_json::from_value(input["updates"].clone()).expect("updates");
                    match apply_workflow_node_prompt_updates(
                        &snapshot,
                        &updates,
                        &ApplyWorkflowNodePromptUpdatesOptions {
                            phase: text(options, "phase").expect("phase"),
                            timestamp,
                        },
                    ) {
                        Ok(r) => json!({
                            "changed": r.changed,
                            "snapshot": brief(&r.snapshot),
                            "updatedNodes": r.updated_nodes,
                        }),
                        Err(e) => error(e),
                    }
                }
                other => panic!("unknown function {other}"),
            };
            assert_eq!(got, row[3], "{} {}", row[0], row[1]);
            replayed += 1;
        }
        assert_eq!((replayed, total), (29, 30));
    }
}
