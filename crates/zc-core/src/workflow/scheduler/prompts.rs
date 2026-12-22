//! Port of `apps/zcode-cli/packages/core/src/workflow/scheduler/prompts.ts` (77 lines).

use zc_contracts::workflow::index::{
    WorkflowGraphCollection, WorkflowGraphNode, WorkflowRunSnapshot,
};

use super::graph::{collection_node_ids_for_graph, node_by_id};

/// `value ? text : undefined` for an optional string (`""` is falsy).
fn truthy(value: Option<&String>) -> Option<&str> {
    value.map(String::as_str).filter(|text| !text.is_empty())
}

pub fn build_default_node_prompt(
    snapshot: &WorkflowRunSnapshot,
    node: &WorkflowGraphNode,
    phase: &str,
) -> String {
    let previous_artifacts = snapshot
        .artifacts
        .iter()
        .map(|artifact| format!("- {}: {}", artifact.label, artifact.path))
        .collect::<Vec<_>>()
        .join("\n");
    let lines: Vec<Option<String>> = vec![
        Some(format!(
            "You are running a ZCode workflow node for phase: {phase}."
        )),
        Some(format!("Workflow run: {}", snapshot.run_id)),
        Some(format!("Working directory: {}", snapshot.cwd)),
        Some(String::new()),
        Some(format!("User task:\n{}", snapshot.task)),
        Some(String::new()),
        Some(format!("Node: {}", node.title)),
        Some(format!("Node id: {}", node.id)),
        truthy(node.description.as_ref()).map(|text| format!("Node objective:\n{text}")),
        truthy(node.prompt.as_ref()).map(|text| format!("Node prompt:\n{text}")),
        Some(String::new()),
        Some(if previous_artifacts.is_empty() {
            "No previous artifacts yet.".to_string()
        } else {
            format!("Previous artifacts available on disk:\n{previous_artifacts}")
        }),
        Some(String::new()),
        Some(
            "Execute only this node's scope. Return a concise Markdown artifact with changes, validation, and residual risk."
                .to_string(),
        ),
    ];
    lines.into_iter().flatten().collect::<Vec<_>>().join("\n")
}

pub fn build_default_planner_prompt(
    snapshot: &WorkflowRunSnapshot,
    collection: &WorkflowGraphCollection,
    phase: &str,
) -> String {
    let collection_nodes = collection_node_ids_for_graph(collection, &snapshot.graph)
        .iter()
        .filter_map(|node_id| node_by_id(&snapshot.graph, node_id))
        .map(|node| {
            format!(
                "- {} [{}]: {}{}",
                node.id,
                node.status.as_str(),
                node.title,
                truthy(node.description.as_ref())
                    .map(|text| format!(" - {text}"))
                    .unwrap_or_default()
            )
        })
        .collect::<Vec<_>>()
        .join("\n");
    let lines: Vec<Option<String>> = vec![
        Some(format!(
            "You are running a ZCode workflow exploration planner for phase: {phase}."
        )),
        Some(format!("Workflow run: {}", snapshot.run_id)),
        Some(format!("Working directory: {}", snapshot.cwd)),
        Some(String::new()),
        Some(format!("User task:\n{}", snapshot.task)),
        Some(String::new()),
        // `collection.title ?? collection.collectionId`: an empty title stays.
        Some(format!(
            "Collection: {}",
            collection
                .title
                .as_deref()
                .unwrap_or(collection.collection_id.as_str())
        )),
        Some(format!("Collection id: {}", collection.collection_id)),
        truthy(collection.goal.as_ref()).map(|text| format!("Goal:\n{text}")),
        truthy(collection.metric.as_ref()).map(|text| format!("Metric:\n{text}")),
        Some(String::new()),
        Some(if collection_nodes.is_empty() {
            "No existing collection nodes.".to_string()
        } else {
            format!("Existing collection nodes:\n{collection_nodes}")
        }),
        Some(String::new()),
        Some("Return only JSON matching this shape:".to_string()),
        Some(
            r#"{"nodes":[{"id":"string","title":"string","description":"string","dependsOn":["node-id"],"prompt":"string"}],"edges":[{"from":"node-id","to":"node-id"}],"collectionNodeIds":["node-id"],"exhausted":false,"reasoning":"string"}"#
                .to_string(),
        ),
        Some(
            "Use unique node ids, avoid cycles, and set exhausted=true only when no useful expansion remains."
                .to_string(),
        ),
    ];
    lines.into_iter().flatten().collect::<Vec<_>>().join("\n")
}

/// `value.replace(/[^a-zA-Z0-9._-]/g, "_").slice(0, 100) || "node"`: the regex replaces each
/// UTF-16 unit, so a character outside the BMP becomes two `_`; the result is ASCII, so the
/// slice of 100 UTF-16 units is 100 bytes.
pub fn safe_artifact_name(value: &str) -> String {
    let mut replaced = String::with_capacity(value.len());
    for c in value.chars() {
        if c.is_ascii_alphanumeric() || c == '.' || c == '_' || c == '-' {
            replaced.push(c);
        } else {
            for _ in 0..c.len_utf16() {
                replaced.push('_');
            }
        }
    }
    replaced.truncate(100);
    if replaced.is_empty() {
        "node".to_string()
    } else {
        replaced
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use serde_json::Value;

    use super::*;

    /// The "empty" snapshot of `lanes/t19/prompts_probe.out` with `over`'s keys set over it.
    pub(crate) fn snapshot_over(over: &Value) -> WorkflowRunSnapshot {
        let mut snapshot = include_str!("../../../../../lanes/t19/prompts_probe.out")
            .lines()
            .map(|line| serde_json::from_str::<Value>(line).expect("row"))
            .find(|row| row[0] == "snapshot" && row[1] == "empty")
            .expect("empty snapshot")[2]
            .clone();
        for (key, value) in over.as_object().expect("over") {
            snapshot[key] = value.clone();
        }
        serde_json::from_value(snapshot).expect("snapshot")
    }

    /// The `safeName`, `nodePrompt` and `plannerPrompt` rows of `lanes/t19/expansion_probe.ts`.
    #[test]
    fn scheduler_prompts_match_the_original() {
        let rows = include_str!("../../../../../lanes/t19/expansion_probe.out");
        let mut replayed = 0;
        for line in rows.lines() {
            let row: Value = serde_json::from_str(line).expect("probe row is JSON");
            let (got, expected) = match row[0].as_str() {
                Some("safeName") => (safe_artifact_name(row[1].as_str().expect("input")), &row[2]),
                Some("nodePrompt") => {
                    let input = &row[2];
                    let node: WorkflowGraphNode =
                        serde_json::from_value(input["node"].clone()).expect("node");
                    (
                        build_default_node_prompt(
                            &snapshot_over(&input["over"]),
                            &node,
                            input["phase"].as_str().expect("phase"),
                        ),
                        &row[3],
                    )
                }
                Some("plannerPrompt") => {
                    let input = &row[2];
                    let collection: WorkflowGraphCollection =
                        serde_json::from_value(input["collection"].clone()).expect("collection");
                    (
                        build_default_planner_prompt(
                            &snapshot_over(&input["over"]),
                            &collection,
                            input["phase"].as_str().expect("phase"),
                        ),
                        &row[3],
                    )
                }
                _ => continue,
            };
            assert_eq!(Some(got.as_str()), expected.as_str(), "{line}");
            replayed += 1;
        }
        assert_eq!(replayed, 13);
    }
}
