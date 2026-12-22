//! Port of `apps/zcode-cli/packages/core/src/workflow/scheduler/graph.ts` (241 lines).
//!
//! `Partial<WorkflowGraphCollection>` (the `patch` of `updateGraphCollection`) is the JSON
//! object the original spreads: its keys are set over the collection's own. The patch of
//! `updateGraphNode` is [`GraphNodePatch`]: a key the original's literal sets to `undefined`
//! (the spread then removes the value) is `Some(None)`. A returned literal's key order is the
//! struct's schema order (the order every stored snapshot has after schema parsing).

use std::collections::HashSet;

use serde_json::{Map, Value};
use zc_contracts::workflow::index::{
    WorkflowActivitySnapshot, WorkflowArtifact, WorkflowGraph, WorkflowGraphCollection,
    WorkflowGraphCollectionStatus, WorkflowGraphNode, WorkflowNodeStatus, WorkflowRunSnapshot,
    WorkflowSchedulerBlockedNode, derive_workflow_scheduler_state, derive_workflow_session_links,
};

use super::types::{SchedulerCollection, WorkflowGraphRecordEdge};

/// `COMPLETED_NODE_STATUSES`.
fn is_completed_node_status(status: WorkflowNodeStatus) -> bool {
    matches!(
        status,
        WorkflowNodeStatus::Cancelled | WorkflowNodeStatus::Completed | WorkflowNodeStatus::Skipped
    )
}

pub fn ready_executable_nodes(
    graph: &WorkflowGraph,
    executable_node_ids: &HashSet<String>,
) -> Vec<WorkflowGraphNode> {
    let state = derive_workflow_scheduler_state(graph);
    let ready_node_ids: HashSet<&str> = state.ready_node_ids.iter().map(String::as_str).collect();
    graph
        .nodes
        .iter()
        .filter(|node| {
            executable_node_ids.contains(&node.id) && ready_node_ids.contains(node.id.as_str())
        })
        .cloned()
        .collect()
}

pub fn ordered_ready_executable_nodes(
    graph: &WorkflowGraph,
    executable_node_ids: &HashSet<String>,
) -> Vec<WorkflowGraphNode> {
    let ready_nodes = ready_executable_nodes(graph, executable_node_ids);
    let mut exploration_node_ids: HashSet<String> = HashSet::new();
    // A `Map` in insertion order.
    let mut exploration_by_collection: Vec<(String, Vec<WorkflowGraphNode>)> = Vec::new();
    for collection in graph_collections(graph) {
        if collection.explorable != Some(true) || collection.exhausted == Some(true) {
            continue;
        }
        let node_ids: HashSet<String> = collection_node_ids_for_graph(&collection, graph)
            .into_iter()
            .collect();
        for node in &ready_nodes {
            if !node_ids.contains(&node.id) {
                continue;
            }
            exploration_node_ids.insert(node.id.clone());
            match exploration_by_collection
                .iter_mut()
                .find(|(id, _)| *id == collection.collection_id)
            {
                Some((_, list)) => list.push(node.clone()),
                None => exploration_by_collection
                    .push((collection.collection_id.clone(), vec![node.clone()])),
            }
        }
    }

    let engineering_nodes: Vec<WorkflowGraphNode> = ready_nodes
        .iter()
        .filter(|node| !exploration_node_ids.contains(&node.id))
        .cloned()
        .collect();
    let mut exploration_nodes: Vec<WorkflowGraphNode> = Vec::new();
    let mut index = 0usize;
    while !exploration_by_collection.is_empty() {
        let collection_index = index % exploration_by_collection.len();
        let nodes = &mut exploration_by_collection[collection_index].1;
        if !nodes.is_empty() {
            exploration_nodes.push(nodes.remove(0));
        }
        if nodes.is_empty() {
            exploration_by_collection.remove(collection_index);
        } else {
            index += 1;
        }
    }

    let mut ordered = engineering_nodes;
    ordered.extend(exploration_nodes);
    ordered
}

pub fn blocked_executable_nodes(
    graph: &WorkflowGraph,
    executable_node_ids: &HashSet<String>,
) -> Vec<WorkflowSchedulerBlockedNode> {
    derive_workflow_scheduler_state(graph)
        .blocked_nodes
        .into_iter()
        .filter(|entry| executable_node_ids.contains(&entry.node_id))
        .collect()
}

pub fn are_executable_nodes_complete(
    graph: &WorkflowGraph,
    executable_node_ids: &HashSet<String>,
    waits_for_collections: bool,
) -> bool {
    if !graph
        .nodes
        .iter()
        .filter(|node| executable_node_ids.contains(&node.id))
        .all(|node| is_completed_node_status(node.status))
    {
        return false;
    }
    if !waits_for_collections {
        return true;
    }
    graph_collections(graph)
        .iter()
        .filter(|collection| {
            collection.explorable == Some(true) && is_collection_relevant(collection, graph)
        })
        .all(|collection| {
            collection.exhausted == Some(true)
                || collection.status == Some(WorkflowGraphCollectionStatus::Exhausted)
        })
}

/// `Partial<Pick<WorkflowGraphNode, "attempts" | "error" | "status">>`: `None` leaves the key
/// out of the literal; `Some(None)` sets it to `undefined`.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct GraphNodePatch {
    pub attempts: Option<Option<i64>>,
    pub error: Option<Option<String>>,
    pub status: Option<WorkflowNodeStatus>,
}

pub fn update_graph_node(
    snapshot: &WorkflowRunSnapshot,
    node_id: &str,
    patch: &GraphNodePatch,
) -> WorkflowRunSnapshot {
    let mut next = snapshot.clone();
    next.graph = WorkflowGraph {
        collections: snapshot.graph.collections.clone(),
        edges: snapshot.graph.edges.clone(),
        nodes: snapshot
            .graph
            .nodes
            .iter()
            .map(|node| {
                if node.id != node_id {
                    return node.clone();
                }
                let mut updated = node.clone();
                if let Some(attempts) = patch.attempts {
                    updated.attempts = attempts;
                }
                if let Some(error) = &patch.error {
                    updated.error = error.clone();
                }
                if let Some(status) = patch.status {
                    updated.status = status;
                }
                updated
            })
            .collect(),
    };
    next
}

pub fn update_graph_collection(
    snapshot: &WorkflowRunSnapshot,
    collection_id: &str,
    patch: &Map<String, Value>,
    timestamp: &str,
) -> WorkflowRunSnapshot {
    let collections = graph_collections(&snapshot.graph);
    let existing = collections
        .iter()
        .find(|collection| collection.collection_id == collection_id);
    let mut merged = match existing {
        Some(existing) => match serde_json::to_value(existing) {
            Ok(Value::Object(map)) => map,
            _ => Map::new(),
        },
        None => {
            let mut map = Map::new();
            map.insert(
                "collectionId".to_string(),
                Value::String(collection_id.to_string()),
            );
            map
        }
    };
    for (key, value) in patch {
        merged.insert(key.clone(), value.clone());
    }
    merged.insert(
        "collectionId".to_string(),
        Value::String(collection_id.to_string()),
    );
    let next_collection = normalize_collection(
        &serde_json::from_value::<WorkflowGraphCollection>(Value::Object(merged))
            .expect("a collection patch holds collection fields"),
    );
    let found = existing.is_some();
    let mut next = snapshot.clone();
    next.graph = WorkflowGraph {
        collections: Some(if found {
            collections
                .iter()
                .map(|collection| {
                    if collection.collection_id == collection_id {
                        next_collection.clone()
                    } else {
                        collection.clone()
                    }
                })
                .collect()
        } else {
            let mut all = collections.clone();
            all.push(next_collection);
            all
        }),
        edges: snapshot.graph.edges.clone(),
        nodes: snapshot.graph.nodes.clone(),
    };
    next.updated_at = timestamp.to_string();
    next
}

pub fn upsert_activity(
    snapshot: &WorkflowRunSnapshot,
    activity: &WorkflowActivitySnapshot,
    timestamp: &str,
) -> WorkflowRunSnapshot {
    let mut activities: Vec<WorkflowActivitySnapshot> = snapshot
        .activities
        .iter()
        .filter(|item| item.activity_id != activity.activity_id)
        .cloned()
        .collect();
    activities.push(activity.clone());
    let mut next = snapshot.clone();
    next.session_links = derive_workflow_session_links(&activities, &snapshot.run_id);
    next.activities = activities;
    next.updated_at = timestamp.to_string();
    next
}

pub fn add_artifact(
    snapshot: &WorkflowRunSnapshot,
    artifact: &WorkflowArtifact,
    timestamp: &str,
) -> WorkflowRunSnapshot {
    let mut next = snapshot.clone();
    next.artifacts = snapshot
        .artifacts
        .iter()
        .filter(|item| item.path != artifact.path)
        .cloned()
        .chain(std::iter::once(artifact.clone()))
        .collect();
    next.updated_at = timestamp.to_string();
    next
}

pub fn graph_collections(graph: &WorkflowGraph) -> Vec<SchedulerCollection> {
    graph
        .collections
        .as_deref()
        .unwrap_or(&[])
        .iter()
        .map(normalize_collection)
        .collect()
}

pub fn normalize_collection(collection: &WorkflowGraphCollection) -> SchedulerCollection {
    let mut normalized = collection.clone();
    normalized.analyzed_node_ids = Some(collection.analyzed_node_ids.clone().unwrap_or_default());
    normalized.error_count = Some(collection.error_count.unwrap_or(0));
    normalized.exhausted = Some(collection.exhausted.unwrap_or(false));
    normalized.explorable = Some(collection.explorable.unwrap_or(false));
    normalized.node_ids = Some(collection.node_ids.clone().unwrap_or_default());
    normalized.planner_runs = Some(collection.planner_runs.unwrap_or(0));
    normalized.status = Some(
        collection
            .status
            .unwrap_or(WorkflowGraphCollectionStatus::Active),
    );
    normalized
}

pub fn collection_node_ids_for_graph(
    collection: &WorkflowGraphCollection,
    graph: &WorkflowGraph,
) -> Vec<String> {
    let mut ids: Vec<String> = Vec::new();
    let graph_ids = graph
        .nodes
        .iter()
        .filter(|node| node.collection_id.as_deref() == Some(collection.collection_id.as_str()))
        .map(|node| node.id.clone());
    for id in collection
        .node_ids
        .clone()
        .unwrap_or_default()
        .into_iter()
        .chain(graph_ids)
    {
        if !ids.contains(&id) {
            ids.push(id);
        }
    }
    ids
}

/// `compactWorkflowPayload(value)`: the entries whose value is not `undefined`, in order.
pub fn compact_workflow_payload(value: Vec<(&str, Option<Value>)>) -> Map<String, Value> {
    value
        .into_iter()
        .filter_map(|(key, entry)| entry.map(|entry| (key.to_string(), entry)))
        .collect()
}

pub fn collection_frontier(graph: &WorkflowGraph, collection: &WorkflowGraphCollection) -> usize {
    collection_node_ids_for_graph(collection, graph)
        .iter()
        .filter(|node_id| {
            matches!(
                node_by_id(graph, node_id).map(|node| node.status),
                Some(WorkflowNodeStatus::Pending | WorkflowNodeStatus::Active)
            )
        })
        .count()
}

pub fn node_by_id<'a>(graph: &'a WorkflowGraph, node_id: &str) -> Option<&'a WorkflowGraphNode> {
    graph.nodes.iter().find(|node| node.id == node_id)
}

pub fn is_collection_in_phase(
    collection: &WorkflowGraphCollection,
    graph: &WorkflowGraph,
    executable_node_ids: &HashSet<String>,
    phase: &str,
) -> bool {
    if let Some(collection_phase) = collection.phase.as_deref().filter(|p| !p.is_empty()) {
        return collection_phase == phase;
    }
    let node_ids = collection_node_ids_for_graph(collection, graph);
    node_ids.is_empty()
        || node_ids
            .iter()
            .any(|node_id| executable_node_ids.contains(node_id))
}

fn is_collection_relevant(collection: &WorkflowGraphCollection, graph: &WorkflowGraph) -> bool {
    !collection_node_ids_for_graph(collection, graph).is_empty()
}

pub fn edge_id(edge: &WorkflowGraphRecordEdge) -> String {
    format!("{}->{}", edge.from, edge.to)
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;

    use super::*;

    fn json<T: serde::Serialize>(value: T) -> Value {
        serde_json::to_value(value).expect("serializes")
    }

    /// Rows of `lanes/t19/graph_probe.ts`, compared as JSON values (a literal's key order is
    /// the struct's schema order here).
    #[test]
    fn graph_matches_the_original() {
        let rows = include_str!("../../../../../lanes/t19/graph_probe.out");
        let empty = include_str!("../../../../../lanes/t19/prompts_probe.out")
            .lines()
            .map(|line| serde_json::from_str::<Value>(line).expect("row"))
            .find(|row| row[0] == "snapshot" && row[1] == "empty")
            .expect("empty snapshot")[2]
            .clone();
        let snapshot_with = |keys: &[(&str, Value)]| -> WorkflowRunSnapshot {
            let mut snapshot = empty.clone();
            snapshot["updatedAt"] = Value::String("old".to_string());
            for (key, value) in keys {
                snapshot[*key] = value.clone();
            }
            serde_json::from_value(snapshot).expect("snapshot")
        };
        let mut graphs: HashMap<String, Value> = HashMap::new();
        let mut sets: HashMap<String, HashSet<String>> = HashMap::new();
        let mut activities_before = Value::Null;
        let mut replayed = 0;
        for line in rows.lines() {
            let row: Value = serde_json::from_str(line).expect("probe row is JSON");
            let name = row[0].as_str().expect("name");
            let input = &row[2];
            let graph_of = |input: &Value| -> WorkflowGraph {
                serde_json::from_value(graphs[input["graph"].as_str().expect("graph")].clone())
                    .expect("graph")
            };
            let got = match name {
                "graph" => {
                    graphs.insert(row[1].as_str().expect("name").to_string(), row[2].clone());
                    continue;
                }
                "set" => {
                    let ids = row[2].as_array().expect("ids");
                    sets.insert(
                        row[1].as_str().expect("name").to_string(),
                        ids.iter()
                            .map(|id| id.as_str().expect("id").to_string())
                            .collect(),
                    );
                    continue;
                }
                "activitiesBefore" => {
                    activities_before = row[1].clone();
                    continue;
                }
                "executable" => {
                    let graph = graph_of(input);
                    let set = &sets[input["set"].as_str().expect("set")];
                    let ids = |nodes: Vec<WorkflowGraphNode>| -> Vec<String> {
                        nodes.into_iter().map(|node| node.id).collect()
                    };
                    let in_phase = |phase: &str| -> Vec<bool> {
                        graph
                            .collections
                            .as_deref()
                            .unwrap_or(&[])
                            .iter()
                            .map(|c| is_collection_in_phase(c, &graph, set, phase))
                            .collect()
                    };
                    serde_json::json!({
                        "ready": ids(ready_executable_nodes(&graph, set)),
                        "ordered": ids(ordered_ready_executable_nodes(&graph, set)),
                        "blocked": json(blocked_executable_nodes(&graph, set)),
                        "complete": [
                            are_executable_nodes_complete(&graph, set, false),
                            are_executable_nodes_complete(&graph, set, true),
                        ],
                        "inPhase": { "exec": in_phase("exec"), "plan": in_phase("plan") },
                    })
                }
                "collections" => json(graph_collections(&graph_of(input))),
                "collectionNodeIds" | "frontier" => {
                    let graph = graph_of(input);
                    let collections = graph.collections.clone().unwrap_or_default();
                    if name == "frontier" {
                        json(
                            collections
                                .iter()
                                .map(|c| collection_frontier(&graph, c))
                                .collect::<Vec<_>>(),
                        )
                    } else {
                        json(
                            collections
                                .iter()
                                .map(|c| collection_node_ids_for_graph(c, &graph))
                                .collect::<Vec<_>>(),
                        )
                    }
                }
                "nodeById" => {
                    let graph = graph_of(input);
                    json(
                        ["a", "x2", "zz"]
                            .iter()
                            .map(|id| node_by_id(&graph, id))
                            .collect::<Vec<_>>(),
                    )
                }
                "edgeId" => json(edge_id(
                    &serde_json::from_value(input.clone()).expect("edge"),
                )),
                "compact" => json(compact_workflow_payload(vec![
                    ("a", Some(serde_json::json!(1))),
                    ("b", None),
                    ("c", Some(Value::Null)),
                    ("d", Some(serde_json::json!("x"))),
                    ("e", Some(serde_json::json!(false))),
                ])),
                "updateNode" => {
                    let snapshot = snapshot_with(&[(
                        "graph",
                        graphs[input["graph"].as_str().expect("g")].clone(),
                    )]);
                    let patch_json = &input["patch"];
                    let undefined =
                        |key: &str| patch_json.get(key) == Some(&serde_json::json!("<undefined>"));
                    let patch = GraphNodePatch {
                        attempts: patch_json.get("attempts").map(|v| {
                            if undefined("attempts") {
                                None
                            } else {
                                v.as_i64()
                            }
                        }),
                        error: patch_json.get("error").map(|v| {
                            if undefined("error") {
                                None
                            } else {
                                v.as_str().map(str::to_string)
                            }
                        }),
                        status: patch_json
                            .get("status")
                            .map(|v| serde_json::from_value(v.clone()).expect("status")),
                    };
                    json(
                        update_graph_node(&snapshot, input["nodeId"].as_str().expect("id"), &patch)
                            .graph
                            .nodes,
                    )
                }
                "updateCollection" => {
                    let snapshot = snapshot_with(&[(
                        "graph",
                        graphs[input["graph"].as_str().expect("g")].clone(),
                    )]);
                    let next = update_graph_collection(
                        &snapshot,
                        input["collectionId"].as_str().expect("id"),
                        input["patch"].as_object().expect("patch"),
                        "2026-02-02T00:00:00.000Z",
                    );
                    serde_json::json!({ "collections": json(next.graph.collections), "updatedAt": next.updated_at })
                }
                "upsertActivity" => {
                    let snapshot = snapshot_with(&[
                        ("activities", activities_before.clone()),
                        ("graph", graphs["plain"].clone()),
                    ]);
                    let activity: WorkflowActivitySnapshot =
                        serde_json::from_value(input.clone()).expect("activity");
                    let next = upsert_activity(&snapshot, &activity, "2026-03-03T00:00:00.000Z");
                    serde_json::json!({
                        "activities": json(next.activities),
                        "sessionLinks": json(next.session_links),
                        "updatedAt": next.updated_at,
                    })
                }
                "addArtifact" => {
                    let snapshot = snapshot_with(&[
                        ("artifacts", input["artifacts"].clone()),
                        ("graph", graphs["plain"].clone()),
                    ]);
                    let artifact: WorkflowArtifact =
                        serde_json::from_value(input["artifact"].clone()).expect("artifact");
                    let next = add_artifact(&snapshot, &artifact, "2026-04-04T00:00:00.000Z");
                    serde_json::json!({ "artifacts": json(next.artifacts), "updatedAt": next.updated_at })
                }
                _ => panic!("unknown row {line}"),
            };
            assert_eq!(got, row[3], "{line}");
            replayed += 1;
        }
        assert_eq!(replayed, 46);
    }
}
