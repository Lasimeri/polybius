//! Port of `apps/zcode-cli/packages/core/src/workflow/expert/prompts.ts` (207 lines).
//!
//! A number in a prompt prints through `zc_json::number::to_js_string`; an empty optional
//! string is falsy in the original and is left out the same way here.

use zc_contracts::workflow::index::{
    ExpertWorkflowRunSnapshot, WorkflowDefinition, WorkflowGraph, WorkflowGraphEdge,
    WorkflowGraphNode, WorkflowGraphNodeKind, WorkflowNodeStatus, WorkflowPhaseDefinition,
};
use zc_json::number::to_js_string;

use super::ids::phase_node_id;
use super::parsers::json::WorkflowError;
use crate::workflow::definition::workflow_definition_phase_map;

fn filled(value: &Option<String>) -> Option<&str> {
    value.as_deref().filter(|text| !text.is_empty())
}

fn previous_artifacts(snapshot: &ExpertWorkflowRunSnapshot) -> String {
    snapshot
        .artifacts
        .iter()
        .map(|artifact| format!("- {}: {}", artifact.label, artifact.path))
        .collect::<Vec<_>>()
        .join("\n")
}

fn previous_artifacts_line(previous: &str) -> String {
    if previous.is_empty() {
        "No previous artifacts yet.".to_string()
    } else {
        format!("Previous artifacts available on disk:\n{previous}")
    }
}

pub fn build_phase_prompt(
    snapshot: &ExpertWorkflowRunSnapshot,
    definition: &WorkflowPhaseDefinition,
) -> String {
    let previous = previous_artifacts(snapshot);
    let architecture_graph_contract: Vec<String> = match &definition.seed_graph_from_artifact {
        Some(seed) => vec![
            String::new(),
            "Architecture graph contract:".to_string(),
            format!(
                "Return a JSON object, either raw or fenced as ```json, so the workflow runtime can seed the {} DAG:",
                seed.target_phase
            ),
            r#"{"nodes":[{"id":"implement_auth","title":"Implement auth","description":"small executable unit","dependsOn":["setup_config"],"collectionId":"implementation","prompt":"optional node-specific instructions"}],"edges":[{"from":"setup_config","to":"implement_auth"}],"collections":[{"collectionId":"implementation","title":"Implementation","nodeIds":["setup_config","implement_auth"],"explorable":false,"goal":"ship the feature","metric":"tests pass"}],"reasoning":"brief rationale"}"#.to_string(),
            "Node ids must be unique, references must point to real node ids, and edges must not create cycles.".to_string(),
        ],
        None => Vec::new(),
    };
    let strategy = &snapshot.strategy;
    let mut lines = vec![
        format!(
            "You are running the ZCode workflow phase: {}.",
            definition.phase
        ),
        format!("Workflow run: {}", snapshot.run_id),
        format!("Working directory: {}", snapshot.cwd),
        String::new(),
        format!("User task:\n{}", snapshot.task),
        String::new(),
        "Scheduling strategy:".to_string(),
        format!(
            "- Clarify max rounds: {}, min rounds: {}, confidence threshold: {}",
            strategy.clarify.max_rounds,
            strategy.clarify.min_rounds,
            to_js_string(strategy.clarify.confidence_threshold)
        ),
        format!(
            "- Executor frontier target: {}, max concurrent loops: {}, max planner runs: {}",
            strategy.executor.frontier_target,
            strategy.executor.max_concurrent_loops,
            strategy.executor.max_planner_runs
        ),
        format!(
            "- React loop max rounds: {}",
            strategy.react_loop.max_rounds
        ),
        format!(
            "- Final critic max iterations: {}",
            strategy.final_critic.max_iterations
        ),
        String::new(),
        format!("Phase objective:\n{}", definition.description),
        String::new(),
        previous_artifacts_line(&previous),
    ];
    lines.extend(architecture_graph_contract);
    lines.push(String::new());
    lines.push("Output a concise Markdown artifact for this phase. Preserve concrete file paths, commands, risks, and next actions. If this phase executes code, make the edits and run focused validation when practical.".to_string());
    lines.join("\n")
}

pub fn build_scheduled_node_prompt(
    snapshot: &ExpertWorkflowRunSnapshot,
    definition: &WorkflowPhaseDefinition,
    node: &WorkflowGraphNode,
) -> String {
    if node.phase.as_deref() == Some(definition.phase.as_str())
        && node.kind == WorkflowGraphNodeKind::Phase
    {
        return build_phase_prompt(snapshot, definition);
    }
    let previous = previous_artifacts(snapshot);
    let mut lines = vec![
        format!(
            "You are running a ZCode workflow node inside phase: {}.",
            definition.phase
        ),
        format!("Workflow run: {}", snapshot.run_id),
        format!("Working directory: {}", snapshot.cwd),
        String::new(),
        format!("User task:\n{}", snapshot.task),
        String::new(),
        format!("Node: {}", node.title),
        format!("Node id: {}", node.id),
    ];
    if let Some(description) = filled(&node.description) {
        lines.push(format!("Node objective:\n{description}"));
    }
    if let Some(prompt) = filled(&node.prompt) {
        lines.push(format!("Node prompt:\n{prompt}"));
    }
    lines.extend([
        String::new(),
        "Scheduling constraints:".to_string(),
        format!(
            "- Max concurrent loops: {}",
            snapshot.strategy.executor.max_concurrent_loops
        ),
        format!(
            "- React loop max rounds: {}",
            snapshot.strategy.react_loop.max_rounds
        ),
        String::new(),
        previous_artifacts_line(&previous),
        String::new(),
        "Execute only this node's scope. Return a concise Markdown artifact with changes, validation, and residual risk.".to_string(),
    ]);
    lines.join("\n")
}

pub fn build_scheduled_phase_summary(snapshot: &ExpertWorkflowRunSnapshot, phase: &str) -> String {
    let activity_lines: Vec<String> = snapshot
        .activities
        .iter()
        .filter(|activity| activity.phase == phase)
        .map(|activity| {
            format!(
                "- {}: {}{}{}",
                activity.node_id.as_deref().unwrap_or(&activity.activity_id),
                activity.status.as_str(),
                filled(&activity.artifact_path)
                    .map(|path| format!(" ({path})"))
                    .unwrap_or_default(),
                filled(&activity.error)
                    .map(|error| format!(" error={error}"))
                    .unwrap_or_default()
            )
        })
        .collect();
    let node_lines: Vec<String> = snapshot
        .graph
        .nodes
        .iter()
        .filter(|node| {
            node.phase.as_deref() == Some(phase) || node.kind == WorkflowGraphNodeKind::Task
        })
        .map(|node| {
            format!(
                "- {}: {}{}{}",
                node.id,
                node.status.as_str(),
                node.attempts
                    .filter(|attempts| *attempts != 0)
                    .map(|attempts| format!(" attempts={attempts}"))
                    .unwrap_or_default(),
                filled(&node.error)
                    .map(|error| format!(" error={error}"))
                    .unwrap_or_default()
            )
        })
        .collect();
    let mut lines = vec![
        format!("# {phase} Scheduler Summary"),
        String::new(),
        format!("Run: {}", snapshot.run_id),
        format!("Status: {}", snapshot.status.as_str()),
        format!("Updated: {}", snapshot.updated_at),
        String::new(),
        "## Nodes".to_string(),
        String::new(),
    ];
    if node_lines.is_empty() {
        lines.push("- No scheduled nodes.".to_string());
    } else {
        lines.extend(node_lines);
    }
    lines.extend([String::new(), "## Activities".to_string(), String::new()]);
    if activity_lines.is_empty() {
        lines.push("- No activities.".to_string());
    } else {
        lines.extend(activity_lines);
    }
    lines.push(String::new());
    lines.join("\n")
}

pub fn build_report(snapshot: &ExpertWorkflowRunSnapshot) -> String {
    let mut lines = vec![
        "# Workflow Report".to_string(),
        String::new(),
        format!("Run: {}", snapshot.run_id),
        format!("Task: {}", snapshot.task),
        format!("Status: {}", snapshot.status.as_str()),
        format!("Directory: {}", snapshot.cwd),
        format!("Created: {}", snapshot.created_at),
        format!("Updated: {}", snapshot.updated_at),
        String::new(),
        "## Phases".to_string(),
        String::new(),
    ];
    lines.extend(snapshot.phases.iter().map(|phase| {
        format!(
            "- {}: {}{}",
            phase.phase,
            phase.status.as_str(),
            filled(&phase.artifact_path)
                .map(|path| format!(" ({path})"))
                .unwrap_or_default()
        )
    }));
    lines.extend([String::new(), "## Activities".to_string(), String::new()]);
    lines.extend(snapshot.activities.iter().map(|activity| {
        format!(
            "- {}: {} ({}){}{}",
            activity.phase,
            activity.status.as_str(),
            activity.activity_id,
            filled(&activity.session_id)
                .map(|session| format!(" session={session}"))
                .unwrap_or_default(),
            filled(&activity.turn_id)
                .map(|turn| format!(" turn={turn}"))
                .unwrap_or_default()
        )
    }));
    lines.extend([String::new(), "## Artifacts".to_string(), String::new()]);
    lines.extend(
        snapshot
            .artifacts
            .iter()
            .map(|artifact| format!("- {}: {}", artifact.label, artifact.path)),
    );
    lines.push(String::new());
    lines.join("\n")
}

pub fn create_phase_graph(definition: &WorkflowDefinition) -> Result<WorkflowGraph, WorkflowError> {
    let phase_definitions = workflow_definition_phase_map(definition);
    let mut nodes: Vec<WorkflowGraphNode> = Vec::new();
    for phase in &definition.phase_order {
        let Some(phase_definition) = phase_definitions.get(phase) else {
            return Err(WorkflowError::new(format!(
                "{} definition is missing phase: {phase}",
                definition.title
            )));
        };
        nodes.push(WorkflowGraphNode {
            collection_id: None,
            id: phase_node_id(&phase_definition.phase),
            attempts: None,
            depends_on: Vec::new(),
            description: Some(phase_definition.description.clone()),
            error: None,
            kind: WorkflowGraphNodeKind::Phase,
            phase: Some(phase_definition.phase.clone()),
            prompt: None,
            reopen_attempts: None,
            status: WorkflowNodeStatus::Pending,
            title: phase_definition.title.clone(),
        });
    }
    let mut edges: Vec<WorkflowGraphEdge> = Vec::new();
    for index in 1..definition.phase_order.len() {
        let previous = &definition.phase_order[index - 1];
        let current = &definition.phase_order[index];
        edges.push(WorkflowGraphEdge {
            from: phase_node_id(previous),
            to: phase_node_id(current),
        });
        nodes[index].depends_on = vec![phase_node_id(previous)];
    }
    Ok(WorkflowGraph {
        collections: Some(Vec::new()),
        edges,
        nodes,
    })
}

pub fn update_graph_node_status(
    graph: &WorkflowGraph,
    phase: &str,
    status: Option<WorkflowNodeStatus>,
) -> WorkflowGraph {
    let Some(status) = status else {
        return graph.clone();
    };
    let target_node_id = phase_node_id(phase);
    WorkflowGraph {
        collections: graph.collections.clone(),
        edges: graph.edges.clone(),
        nodes: graph
            .nodes
            .iter()
            .map(|node| {
                if node.id == target_node_id && node.kind == WorkflowGraphNodeKind::Phase {
                    WorkflowGraphNode {
                        status,
                        ..node.clone()
                    }
                } else {
                    node.clone()
                }
            })
            .collect(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::Value;

    /// Rows of `lanes/t19/prompts_probe.ts`: line 1 is the expert definition, then
    /// `["snapshot", name, value]` rows, then `[function, input, output]`. Inputs name a
    /// snapshot, a phase of the expert definition, or carry their own value.
    #[test]
    fn prompts_match_the_original() {
        let rows = include_str!("../../../../../lanes/t19/prompts_probe.out");
        let mut lines = rows.lines();
        let expert: WorkflowDefinition =
            serde_json::from_str(lines.next().expect("definition line")).expect("definition");
        let phases = workflow_definition_phase_map(&expert);
        let mut snapshots: std::collections::HashMap<String, ExpertWorkflowRunSnapshot> =
            std::collections::HashMap::new();
        let mut replayed = 0;
        for line in lines {
            let row: Value = serde_json::from_str(line).expect("probe row is JSON");
            if row[0] == "snapshot" {
                snapshots.insert(
                    row[1].as_str().expect("name").to_string(),
                    serde_json::from_value(row[2].clone()).expect("snapshot"),
                );
                continue;
            }
            let input = &row[1];
            let snapshot = || snapshots[input["snapshot"].as_str().expect("snapshot")].clone();
            let phase = || phases[input["definition"].as_str().expect("phase")].clone();
            let got: Value = match row[0].as_str().expect("name") {
                "phasePrompt" => Value::String(build_phase_prompt(&snapshot(), &phase())),
                "nodePrompt" => Value::String(build_scheduled_node_prompt(
                    &snapshot(),
                    &phase(),
                    &serde_json::from_value(input["node"].clone()).expect("node"),
                )),
                "summary" => Value::String(build_scheduled_phase_summary(
                    &snapshot(),
                    input["phase"].as_str().expect("phase"),
                )),
                "report" => Value::String(build_report(&snapshot())),
                "phaseGraph" => {
                    let definition: WorkflowDefinition = if input["definition"] == "expert" {
                        expert.clone()
                    } else {
                        serde_json::from_value(input["definition"].clone()).expect("definition")
                    };
                    match create_phase_graph(&definition) {
                        Ok(graph) => serde_json::json!({
                            "ok": serde_json::to_value(graph).expect("graph")
                        }),
                        Err(error) => serde_json::json!({ "err": error.message }),
                    }
                }
                "updateStatus" => {
                    let graph = snapshots[input["graph"].as_str().expect("graph")]
                        .graph
                        .clone();
                    let status: Option<WorkflowNodeStatus> =
                        serde_json::from_value(input["status"].clone()).expect("status");
                    serde_json::to_value(update_graph_node_status(
                        &graph,
                        input["phase"].as_str().expect("phase"),
                        status,
                    ))
                    .expect("graph")
                }
                other => panic!("unknown row {other}"),
            };
            if row[0] == "phaseGraph" {
                // The original prints the object literal's key order; the struct prints the
                // schema order a stored snapshot has. Compared as values (see STATUS.md).
                assert_eq!(got, row[2], "{line}");
            } else {
                assert_eq!(
                    zc_json::stringify::to_string(&got),
                    zc_json::stringify::to_string(&row[2]),
                    "{line}"
                );
            }
            replayed += 1;
        }
        assert!(replayed > 0);
    }
}
