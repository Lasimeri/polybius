//! Port of `apps/zcode-cli/packages/core/src/workflow/scheduler/planner-expansion.ts` (178 lines).
//!
//! A thrown value is the runtime's caught value [`RuntimeError`]: `throw new Error(message)` is
//! `RuntimeError::new(message)`, and the `ZodError` of `WorkflowGraphPlannerResultSchema.parse`
//! is a `RuntimeError` named `"ZodError"` with zod 3's message (ruling R-SCHEMA-1).

use std::collections::{HashMap, HashSet, VecDeque};

use zc_contracts::workflow::index::{
    WorkflowGraph, WorkflowGraphCollectionStatus, WorkflowGraphNode, WorkflowGraphPlannerNode,
    WorkflowGraphPlannerResult, WorkflowNodeStatus, WorkflowRunSnapshot,
    workflow_graph_planner_result_schema,
};

use super::graph::{
    collection_frontier, collection_node_ids_for_graph, edge_id, graph_collections,
    normalize_collection,
};
use super::types::{
    AppliedPlannerExpansion, SchedulerCollection, WorkflowGraphRecordEdge,
    WorkflowGraphSchedulerPlannerRunResult,
};
use crate::runtime::types::RuntimeError;

/// `WorkflowGraphPlannerResultSchema.parse(rawResult)`: the planner result part of the run
/// result (the other keys are stripped by the schema).
fn parse_planner_result(
    raw_result: &WorkflowGraphSchedulerPlannerRunResult,
) -> Result<WorkflowGraphPlannerResult, RuntimeError> {
    let raw = serde_json::to_value(&raw_result.result)
        .map_err(|error| RuntimeError::new(error.to_string()))?;
    let parsed = zc_schema::zod3::parse(&workflow_graph_planner_result_schema(), &raw)
        .map_err(|error| RuntimeError::named("ZodError", error.to_string()))?;
    serde_json::from_value(parsed).map_err(|error| RuntimeError::new(error.to_string()))
}

pub fn apply_planner_expansion(
    snapshot: &WorkflowRunSnapshot,
    collection: &SchedulerCollection,
    raw_result: &WorkflowGraphSchedulerPlannerRunResult,
    unseen_completions: &[String],
    timestamp: &str,
) -> Result<AppliedPlannerExpansion, RuntimeError> {
    let result = parse_planner_result(raw_result)?;
    let mut existing_node_ids: HashSet<String> = snapshot
        .graph
        .nodes
        .iter()
        .map(|node| node.id.clone())
        .collect();
    let added_nodes: Vec<WorkflowGraphNode> = result
        .nodes
        .iter()
        .map(|node| workflow_node_from_planner_node(node, &collection.collection_id))
        .collect();
    for node in &added_nodes {
        if existing_node_ids.contains(&node.id) {
            return Err(RuntimeError::new(format!(
                "Planner returned duplicate workflow node: {}",
                node.id
            )));
        }
        existing_node_ids.insert(node.id.clone());
    }

    let added_edges = normalize_planner_edges(&snapshot.graph, &added_nodes, &result.edges);
    validate_new_edges(&snapshot.graph, &added_nodes, &added_edges)?;

    let existing_collection_node_ids = collection_node_ids_for_graph(collection, &snapshot.graph);
    let mut collection_node_ids: Vec<String> = Vec::new();
    let result_ids = match &result.collection_node_ids {
        Some(ids) => ids.clone(),
        None => added_nodes.iter().map(|node| node.id.clone()).collect(),
    };
    for id in existing_collection_node_ids.into_iter().chain(result_ids) {
        if !collection_node_ids.contains(&id) {
            collection_node_ids.push(id);
        }
    }
    let graph_changed = !added_nodes.is_empty() || !added_edges.is_empty();
    let next_status = if result.exhausted == Some(true) {
        WorkflowGraphCollectionStatus::Exhausted
    } else if !graph_changed
        && collection_frontier(&snapshot.graph, collection) == 0
        && unseen_completions.is_empty()
    {
        if collection.status == Some(WorkflowGraphCollectionStatus::Draining) {
            WorkflowGraphCollectionStatus::Exhausted
        } else {
            WorkflowGraphCollectionStatus::Draining
        }
    } else {
        WorkflowGraphCollectionStatus::Active
    };
    let mut analyzed: Vec<String> = Vec::new();
    for id in collection
        .analyzed_node_ids
        .clone()
        .unwrap_or_default()
        .into_iter()
        .chain(unseen_completions.iter().cloned())
    {
        if !analyzed.contains(&id) {
            analyzed.push(id);
        }
    }
    let mut next = collection.clone();
    next.analyzed_node_ids = Some(analyzed);
    next.exhausted = Some(next_status == WorkflowGraphCollectionStatus::Exhausted);
    next.last_graph_change_at = if graph_changed {
        Some(timestamp.to_string())
    } else {
        collection.last_graph_change_at.clone()
    };
    next.node_ids = Some(collection_node_ids);
    next.status = Some(next_status);
    let next_collection = normalize_collection(&next);

    let mut next_snapshot = snapshot.clone();
    next_snapshot.graph = WorkflowGraph {
        collections: Some(
            graph_collections(&snapshot.graph)
                .into_iter()
                .map(|item| {
                    if item.collection_id == collection.collection_id {
                        next_collection.clone()
                    } else {
                        item
                    }
                })
                .collect(),
        ),
        edges: snapshot
            .graph
            .edges
            .iter()
            .chain(added_edges.iter())
            .cloned()
            .collect(),
        nodes: snapshot
            .graph
            .nodes
            .iter()
            .chain(added_nodes.iter())
            .cloned()
            .collect(),
    };
    next_snapshot.updated_at = timestamp.to_string();

    Ok(AppliedPlannerExpansion {
        added_edges,
        added_nodes,
        collection: next_collection,
        snapshot: next_snapshot,
    })
}

fn workflow_node_from_planner_node(
    node: &WorkflowGraphPlannerNode,
    fallback_collection_id: &str,
) -> WorkflowGraphNode {
    WorkflowGraphNode {
        collection_id: Some(
            node.collection_id
                .clone()
                .unwrap_or_else(|| fallback_collection_id.to_string()),
        ),
        id: node.id.clone(),
        attempts: None,
        depends_on: node.depends_on.clone(),
        description: node.description.clone(),
        error: None,
        // `node.kind ?? "task"`: the parsed planner node always holds a kind (schema default).
        kind: node.kind,
        phase: node.phase.clone(),
        prompt: node.prompt.clone(),
        reopen_attempts: None,
        status: WorkflowNodeStatus::Pending,
        title: node.title.clone(),
    }
}

fn normalize_planner_edges(
    graph: &WorkflowGraph,
    added_nodes: &[WorkflowGraphNode],
    planner_edges: &[WorkflowGraphRecordEdge],
) -> Vec<WorkflowGraphRecordEdge> {
    let mut edges: Vec<WorkflowGraphRecordEdge> = planner_edges.to_vec();
    let mut existing: HashSet<String> = graph
        .edges
        .iter()
        .chain(edges.iter())
        .map(edge_id)
        .collect();
    for node in added_nodes {
        for dependency_id in &node.depends_on {
            let edge = WorkflowGraphRecordEdge {
                from: dependency_id.clone(),
                to: node.id.clone(),
            };
            if existing.contains(&edge_id(&edge)) {
                continue;
            }
            existing.insert(edge_id(&edge));
            edges.push(edge);
        }
    }
    edges
}

fn validate_new_edges(
    graph: &WorkflowGraph,
    added_nodes: &[WorkflowGraphNode],
    added_edges: &[WorkflowGraphRecordEdge],
) -> Result<(), RuntimeError> {
    let node_ids: HashSet<&str> = graph
        .nodes
        .iter()
        .chain(added_nodes.iter())
        .map(|node| node.id.as_str())
        .collect();
    let mut existing_edge_ids: HashSet<String> = graph.edges.iter().map(edge_id).collect();
    let mut pending_edges: Vec<WorkflowGraphRecordEdge> = graph.edges.clone();
    for edge in added_edges {
        if edge.from == edge.to {
            return Err(RuntimeError::new(format!(
                "Planner returned a self-loop edge: {} -> {}",
                edge.from, edge.to
            )));
        }
        if !node_ids.contains(edge.from.as_str()) {
            return Err(RuntimeError::new(format!(
                "Planner returned an edge with unknown source node: {}",
                edge.from
            )));
        }
        if !node_ids.contains(edge.to.as_str()) {
            return Err(RuntimeError::new(format!(
                "Planner returned an edge with unknown target node: {}",
                edge.to
            )));
        }
        let id = edge_id(edge);
        if existing_edge_ids.contains(&id) {
            return Err(RuntimeError::new(format!(
                "Planner returned duplicate workflow edge: {id}"
            )));
        }
        if would_form_cycle(&pending_edges, edge) {
            return Err(RuntimeError::new(format!(
                "Planner returned an edge that would create a cycle: {id}"
            )));
        }
        existing_edge_ids.insert(id);
        pending_edges.push(edge.clone());
    }
    Ok(())
}

fn would_form_cycle(edges: &[WorkflowGraphRecordEdge], new_edge: &WorkflowGraphRecordEdge) -> bool {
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

#[cfg(test)]
mod tests {
    use serde_json::{Value, json};

    use super::*;
    use crate::workflow::scheduler::prompts::tests::snapshot_over;

    fn to_json<T: serde::Serialize>(value: T) -> Value {
        serde_json::to_value(value).expect("serializes")
    }

    /// The `expand` rows of `lanes/t19/expansion_probe.ts`, compared as JSON values (a
    /// literal's key order is the struct's schema order here).
    #[test]
    fn planner_expansion_matches_the_original() {
        let rows = include_str!("../../../../../lanes/t19/expansion_probe.out");
        let mut replayed = 0;
        for line in rows.lines() {
            let row: Value = serde_json::from_str(line).expect("probe row is JSON");
            if row[0] != "expand" {
                continue;
            }
            let input = &row[2];
            let snapshot = snapshot_over(&input["over"]);
            let collection = graph_collections(&snapshot.graph)
                .into_iter()
                .find(|c| c.collection_id == input["collectionId"].as_str().expect("id"))
                .expect("collection");
            let raw = WorkflowGraphSchedulerPlannerRunResult {
                result: serde_json::from_value(input["raw"].clone()).expect("planner result"),
                model: Some("m".to_string()),
                response: "r".to_string(),
                session_id: "s".to_string(),
                trace_id: Some("tr".to_string()),
                turn_id: Some("u".to_string()),
            };
            let unseen: Vec<String> =
                serde_json::from_value(input["unseen"].clone()).expect("unseen");
            let got = match apply_planner_expansion(
                &snapshot,
                &collection,
                &raw,
                &unseen,
                "2026-05-05T00:00:00.000Z",
            ) {
                Ok(applied) => json!({
                    "addedEdges": to_json(&applied.added_edges),
                    "addedNodes": to_json(&applied.added_nodes),
                    "collection": to_json(&applied.collection),
                    "collections": to_json(&applied.snapshot.graph.collections),
                    "edges": to_json(&applied.snapshot.graph.edges),
                    "nodes": to_json(&applied.snapshot.graph.nodes),
                    "updatedAt": applied.snapshot.updated_at,
                }),
                Err(error) => json!({ "error": error.message() }),
            };
            assert_eq!(got, row[3], "{line}");
            replayed += 1;
        }
        assert_eq!(replayed, 17);
    }
}
