//! Port of `apps/zcode-cli/packages/core/src/workflow/expert/parsers/graph-seed.ts` (189 lines).
//!
//! The candidate objects are built as JSON values with the original's key order; a key whose
//! value is `undefined` in the original is left out. `WorkflowGraphSeedSchema.safeParse` is
//! `zc_schema::zod3::safe_parse` (ruling R-SCHEMA-1).

use std::collections::HashSet;

use serde_json::{Map, Value};
use zc_contracts::workflow::index::{
    WorkflowGraphEdge, WorkflowGraphNodeKind, WorkflowGraphPlannerNode, WorkflowGraphSeed,
    workflow_graph_seed_schema,
};

use super::json::{
    is_record, parse_planner_json, read_loose_array, read_loose_boolean,
    read_loose_positive_integer, read_loose_string, read_loose_string_array, read_loose_value,
    string_value,
};
use crate::workflow::expert::ids::edge_id;

pub fn parse_workflow_graph_seed(response: &str, default_phase: &str) -> Option<WorkflowGraphSeed> {
    let raw = parse_planner_json(response).ok()?;
    normalize_workflow_graph_seed_candidate(&raw, default_phase)
}

pub fn gate_root_seed_nodes(seed: &WorkflowGraphSeed, gate_node_id: &str) -> WorkflowGraphSeed {
    let incoming_node_ids: HashSet<&str> = seed.edges.iter().map(|edge| edge.to.as_str()).collect();
    let mut root_node_ids: Vec<&str> = Vec::new();
    for node in &seed.nodes {
        if node.depends_on.is_empty()
            && !incoming_node_ids.contains(node.id.as_str())
            && !root_node_ids.contains(&node.id.as_str())
        {
            root_node_ids.push(node.id.as_str());
        }
    }
    if root_node_ids.is_empty() {
        return seed.clone();
    }

    let mut edge_ids: HashSet<String> = seed.edges.iter().map(edge_id).collect();
    let mut edges = seed.edges.clone();
    for node_id in &root_node_ids {
        let edge = WorkflowGraphEdge {
            from: gate_node_id.to_string(),
            to: (*node_id).to_string(),
        };
        if edge_ids.contains(&edge_id(&edge)) {
            continue;
        }
        edge_ids.insert(edge_id(&edge));
        edges.push(edge);
    }

    WorkflowGraphSeed {
        collections: seed.collections.clone(),
        edges,
        nodes: seed
            .nodes
            .iter()
            .map(|node| {
                if root_node_ids.contains(&node.id.as_str()) {
                    let mut depends_on: Vec<String> = Vec::new();
                    for id in node
                        .depends_on
                        .iter()
                        .map(String::as_str)
                        .chain([gate_node_id])
                    {
                        if !depends_on.iter().any(|seen| seen == id) {
                            depends_on.push(id.to_string());
                        }
                    }
                    WorkflowGraphPlannerNode {
                        depends_on,
                        ..node.clone()
                    }
                } else {
                    node.clone()
                }
            })
            .collect(),
        reasoning: seed.reasoning.clone(),
    }
}

fn wrap(key: &str, value: &[Value]) -> Value {
    let mut map = Map::new();
    map.insert(key.to_string(), Value::Array(value.to_vec()));
    Value::Object(map)
}

pub(crate) fn put(map: &mut Map<String, Value>, key: &str, value: Option<Value>) {
    if let Some(value) = value {
        map.insert(key.to_string(), value);
    }
}

pub(crate) fn put_str(map: &mut Map<String, Value>, key: &str, value: Option<String>) {
    put(map, key, value.map(Value::String));
}

fn strings(values: Vec<String>) -> Value {
    Value::Array(values.into_iter().map(Value::String).collect())
}

pub fn normalize_workflow_graph_seed_candidate(
    value: &Value,
    default_phase: &str,
) -> Option<WorkflowGraphSeed> {
    if let Some(items) = value.as_array() {
        if items.iter().all(is_collection_like_seed_record) {
            return normalize_workflow_graph_seed_candidate(
                &wrap("collections", items),
                default_phase,
            );
        }
        if items.iter().all(is_node_like_seed_record) {
            return normalize_workflow_graph_seed_candidate(&wrap("nodes", items), default_phase);
        }
        if items.iter().all(is_edge_like_seed_record) {
            return normalize_workflow_graph_seed_candidate(&wrap("edges", items), default_phase);
        }
    }

    let record = value.as_object()?;
    let node_candidates = read_loose_array(record, &["nodes", "newNodes", "new_nodes"]);
    let edge_candidates = read_loose_array(record, &["edges", "newEdges", "new_edges"]);
    let self_collection = [value.clone()];
    let collection_candidates: Option<&[Value]> = read_loose_array(record, &["collections"])
        .map(Vec::as_slice)
        .or_else(|| is_collection_like_seed_record(value).then_some(&self_collection[..]));
    let nodes: Vec<Value> = node_candidates
        .map(Vec::as_slice)
        .unwrap_or_default()
        .iter()
        .filter_map(|node| normalize_workflow_graph_seed_node(node, default_phase))
        .collect();
    let edges: Vec<Value> = edge_candidates
        .map(Vec::as_slice)
        .unwrap_or_default()
        .iter()
        .filter_map(normalize_workflow_graph_seed_edge)
        .collect();
    let collections: Vec<Value> = collection_candidates
        .unwrap_or_default()
        .iter()
        .filter_map(|collection| {
            normalize_workflow_graph_seed_collection(collection, default_phase)
        })
        .collect();
    let mut candidate = Map::new();
    candidate.insert("collections".into(), Value::Array(collections));
    candidate.insert("edges".into(), Value::Array(edges));
    candidate.insert("nodes".into(), Value::Array(nodes));
    put_str(
        &mut candidate,
        "reasoning",
        string_value(record.get("reasoning")),
    );
    let parsed =
        zc_schema::zod3::safe_parse(&workflow_graph_seed_schema(), &Value::Object(candidate));
    if !parsed.success {
        return None;
    }
    serde_json::from_value(parsed.data?).ok()
}

/// One node of `WorkflowGraphSeed["nodes"]`, as the JSON object the original builds.
fn normalize_workflow_graph_seed_node(value: &Value, default_phase: &str) -> Option<Value> {
    let record = value.as_object()?;
    let id = read_loose_string(record, &["id", "name", "nodeName", "node_name"])?;
    let title = read_loose_string(record, &["title", "summary"]).unwrap_or_else(|| id.clone());
    let depends_on =
        read_loose_string_array(record, &["dependsOn", "depends_on", "references", "inputs"])
            .unwrap_or_default();
    let kind = if record.get("kind").and_then(Value::as_str) == Some("phase") {
        WorkflowGraphNodeKind::Phase
    } else {
        WorkflowGraphNodeKind::Task
    };
    let mut node = Map::new();
    put_str(
        &mut node,
        "collectionId",
        read_loose_string(record, &["collectionId", "collection_id", "collection"]),
    );
    node.insert("dependsOn".into(), strings(depends_on));
    put_str(
        &mut node,
        "description",
        read_loose_string(record, &["description", "goal"]),
    );
    node.insert("id".into(), Value::String(id));
    node.insert("kind".into(), Value::String(kind.as_str().to_string()));
    node.insert(
        "phase".into(),
        Value::String(
            read_loose_string(record, &["phase"]).unwrap_or_else(|| default_phase.to_string()),
        ),
    );
    put_str(
        &mut node,
        "prompt",
        read_loose_string(record, &["prompt", "instructions"]),
    );
    node.insert("title".into(), Value::String(title));
    Some(Value::Object(node))
}

fn normalize_workflow_graph_seed_edge(value: &Value) -> Option<Value> {
    let record = value.as_object()?;
    let from = read_loose_string(record, &["from", "source"]);
    let to = read_loose_string(record, &["to", "target"]);
    let (from, to) = (from?, to?);
    let mut edge = Map::new();
    edge.insert("from".into(), Value::String(from));
    edge.insert("to".into(), Value::String(to));
    Some(Value::Object(edge))
}

fn normalize_workflow_graph_seed_collection(value: &Value, default_phase: &str) -> Option<Value> {
    let record = value.as_object()?;
    let collection_id = read_loose_string(
        record,
        &[
            "collectionId",
            "collection_id",
            "name",
            "id",
            "collectionsname",
        ],
    )?;
    let mut collection = Map::new();
    collection.insert("collectionId".into(), Value::String(collection_id.clone()));
    put(
        &mut collection,
        "explorable",
        read_loose_boolean(record, &["explorable"]).map(Value::Bool),
    );
    put(
        &mut collection,
        "frontierTarget",
        read_loose_positive_integer(record, &["frontierTarget", "frontier_target"]),
    );
    put_str(
        &mut collection,
        "goal",
        read_loose_string(record, &["goal"]),
    );
    put_str(
        &mut collection,
        "metric",
        read_loose_string(record, &["metric"]),
    );
    collection.insert(
        "nodeIds".into(),
        strings(
            read_loose_string_array(record, &["nodeIds", "node_ids", "nodeNames", "node_names"])
                .unwrap_or_default(),
        ),
    );
    collection.insert(
        "phase".into(),
        Value::String(
            read_loose_string(record, &["phase"]).unwrap_or_else(|| default_phase.to_string()),
        ),
    );
    collection.insert(
        "title".into(),
        Value::String(read_loose_string(record, &["title"]).unwrap_or(collection_id)),
    );
    Some(Value::Object(collection))
}

fn is_string(value: Option<&Value>) -> bool {
    value.is_some_and(Value::is_string)
}

fn is_node_like_seed_record(value: &Value) -> bool {
    let Some(record) = value.as_object() else {
        return false;
    };
    let kind = record.get("kind").and_then(Value::as_str);
    kind == Some("task")
        || kind == Some("phase")
        || is_string(read_loose_value(
            record,
            &["id", "name", "nodeName", "node_name"],
        ))
        || is_string(read_loose_value(record, &["description", "goal"]))
        || read_loose_value(record, &["dependsOn", "depends_on", "references", "inputs"])
            .is_some_and(Value::is_array)
}

fn is_edge_like_seed_record(value: &Value) -> bool {
    let Some(record) = value.as_object() else {
        return false;
    };
    is_string(read_loose_value(record, &["from", "source"]))
        || is_string(read_loose_value(record, &["to", "target"]))
}

fn is_collection_like_seed_record(value: &Value) -> bool {
    if !is_record(value) {
        return false;
    }
    let Some(record) = value.as_object() else {
        return false;
    };
    is_string(read_loose_value(
        record,
        &["collectionId", "collection_id", "name", "id"],
    )) || read_loose_value(record, &["nodeIds", "node_ids", "nodeNames", "node_names"])
        .is_some_and(Value::is_array)
        || is_string(read_loose_value(record, &["goal"]))
        || is_string(read_loose_value(record, &["metric"]))
        || read_loose_value(record, &["explorable"]).is_some_and(Value::is_boolean)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Rows of `lanes/t19/parsers_probe.ts`: `["seed", case, input, phase, output]` and
    /// `["gate", case, seed, gateNodeId, output]`.
    #[test]
    fn graph_seed_matches_the_original() {
        let rows = include_str!("../../../../../../lanes/t19/parsers_probe.out");
        let mut replayed = 0;
        for line in rows.lines() {
            let row: Value = serde_json::from_str(line).expect("probe row is JSON");
            let got = match row[0].as_str() {
                Some("seed") => serde_json::to_value(parse_workflow_graph_seed(
                    row[2].as_str().expect("input"),
                    row[3].as_str().expect("phase"),
                )),
                Some("gate") => {
                    let seed: WorkflowGraphSeed =
                        serde_json::from_value(row[2].clone()).expect("seed");
                    serde_json::to_value(gate_root_seed_nodes(
                        &seed,
                        row[3].as_str().expect("gate"),
                    ))
                }
                _ => continue,
            }
            .expect("serializes");
            assert_eq!(
                zc_json::stringify::to_string(&got),
                zc_json::stringify::to_string(&row[4]),
                "{line}"
            );
            replayed += 1;
        }
        assert!(replayed > 0);
    }
}
