//! Port of `apps/zcode-cli/packages/core/src/workflow/expert/graph-artifacts.ts` (172 lines).
//!
//! A store call takes `&CancelToken` (an absent signal never fires); a rejection is a
//! [`RuntimeError`].

use serde_json::{Map, Value, json};
use zc_contracts::workflow::index::{
    CollectionRecordType, EdgeRecordType, ExpertWorkflowRunSnapshot, NodeRecordType, OpRecordType,
    WorkflowEventType, WorkflowGraphCollectionRecord, WorkflowGraphEdgeRecord,
    WorkflowGraphNodeRecord, WorkflowGraphOpRecord, WorkflowGraphRecord, WorkflowPhaseDefinition,
};
use zc_rt::CancelToken;

use super::ids::{edge_id, phase_node_id};
use super::parsers::graph_seed::{gate_root_seed_nodes, parse_workflow_graph_seed};
use super::parsers::node_prompts::parse_workflow_node_prompt_update_set;
use super::runtime_context::ExpertWorkflowRuntimeContext;
use crate::runtime::types::RuntimeError;
use crate::workflow::lifecycle::{
    ApplyWorkflowGraphSeedOptions, ApplyWorkflowGraphSeedResult,
    ApplyWorkflowNodePromptUpdatesOptions, apply_workflow_graph_seed,
    apply_workflow_node_prompt_updates,
};
use crate::workflow::scheduler::events::EmitEventOptions;

fn object(entries: Vec<(&str, Value)>) -> Map<String, Value> {
    entries
        .into_iter()
        .map(|(key, value)| (key.to_string(), value))
        .collect()
}

pub fn seed_graph_from_phase_artifact(
    ctx: &ExpertWorkflowRuntimeContext,
    snapshot: &ExpertWorkflowRunSnapshot,
    definition: &WorkflowPhaseDefinition,
    response: &str,
    signal: Option<&CancelToken>,
) -> Result<ExpertWorkflowRunSnapshot, RuntimeError> {
    let Some(source) = &definition.seed_graph_from_artifact else {
        return Ok(snapshot.clone());
    };

    let target_phase = &source.target_phase;
    let Some(seed) = parse_workflow_graph_seed(response, target_phase) else {
        return Ok(snapshot.clone());
    };
    if seed.nodes.is_empty() && seed.collections.is_empty() {
        return Ok(snapshot.clone());
    }

    let normalized_seed = match source.gate_after_phase.as_ref().filter(|p| !p.is_empty()) {
        Some(gate_after_phase) => gate_root_seed_nodes(&seed, &phase_node_id(gate_after_phase)),
        None => seed,
    };
    let applied = apply_workflow_graph_seed(
        snapshot,
        &normalized_seed,
        &ApplyWorkflowGraphSeedOptions {
            phase: Some(target_phase.clone()),
            timestamp: ctx.timestamp(),
        },
    )?;
    if !applied.changed {
        return Ok(snapshot.clone());
    }

    let cancel = signal.cloned().unwrap_or_default();
    ctx.store.write_snapshot(&applied.snapshot, &cancel)?;
    append_graph_seed_records(ctx, &applied.snapshot, &applied, &definition.phase, signal)?;
    ctx.append_event(
        &applied.snapshot.run_id,
        WorkflowEventType::GraphExpanded,
        EmitEventOptions {
            message: Some(format!("Workflow graph seeded from {}.", definition.title)),
            payload: Some(object(vec![
                (
                    "collectionIds",
                    json!(
                        applied
                            .added_collections
                            .iter()
                            .map(|collection| collection.collection_id.clone())
                            .collect::<Vec<_>>()
                    ),
                ),
                (
                    "edgeIds",
                    json!(applied.added_edges.iter().map(edge_id).collect::<Vec<_>>()),
                ),
                (
                    "nodeIds",
                    json!(
                        applied
                            .added_nodes
                            .iter()
                            .map(|node| node.id.clone())
                            .collect::<Vec<_>>()
                    ),
                ),
                ("sourcePhase", json!(definition.phase)),
                ("targetPhase", json!(target_phase)),
            ])),
            phase: Some(definition.phase.clone()),
            signal: signal.cloned(),
            ..EmitEventOptions::default()
        },
    )?;
    Ok(applied.snapshot)
}

pub fn update_node_prompts_from_phase_artifact(
    ctx: &ExpertWorkflowRuntimeContext,
    snapshot: &ExpertWorkflowRunSnapshot,
    definition: &WorkflowPhaseDefinition,
    response: &str,
    signal: Option<&CancelToken>,
) -> Result<ExpertWorkflowRunSnapshot, RuntimeError> {
    let Some(source) = &definition.node_prompts_from_artifact else {
        return Ok(snapshot.clone());
    };

    let target_phase = &source.target_phase;
    let Some(update_set) = parse_workflow_node_prompt_update_set(response) else {
        return Ok(snapshot.clone());
    };
    if update_set.nodes.is_empty() {
        return Ok(snapshot.clone());
    }

    let applied = apply_workflow_node_prompt_updates(
        snapshot,
        &update_set.nodes,
        &ApplyWorkflowNodePromptUpdatesOptions {
            phase: target_phase.clone(),
            timestamp: ctx.timestamp(),
        },
    )?;
    if !applied.changed {
        return Ok(snapshot.clone());
    }

    let cancel = signal.cloned().unwrap_or_default();
    ctx.store.write_snapshot(&applied.snapshot, &cancel)?;
    let node_ids: Vec<String> = applied
        .updated_nodes
        .iter()
        .map(|node| node.id.clone())
        .collect();
    ctx.store.append_graph_record(
        &applied.snapshot.run_id,
        &WorkflowGraphRecord::Op(WorkflowGraphOpRecord {
            collection_id: None,
            edge_ids: None,
            record_type: OpRecordType::Value,
            node_id: None,
            node_ids: Some(node_ids.clone()),
            phase: Some(definition.phase.clone()),
            payload: Some(object(vec![
                ("sourcePhase", json!(definition.phase)),
                ("targetPhase", json!(target_phase)),
            ])),
            run_id: applied.snapshot.run_id.clone(),
            status: None,
            timestamp: ctx.timestamp(),
            type_: "node_prompts_updated".to_string(),
        }),
        &cancel,
    )?;
    ctx.append_event(
        &applied.snapshot.run_id,
        WorkflowEventType::GraphUpdated,
        EmitEventOptions {
            message: Some(format!(
                "Workflow node prompts updated from {}.",
                definition.title
            )),
            payload: Some(object(vec![
                ("nodeIds", json!(node_ids)),
                ("sourcePhase", json!(definition.phase)),
                ("targetPhase", json!(target_phase)),
            ])),
            phase: Some(definition.phase.clone()),
            signal: signal.cloned(),
            ..EmitEventOptions::default()
        },
    )?;
    Ok(applied.snapshot)
}

fn append_graph_seed_records(
    ctx: &ExpertWorkflowRuntimeContext,
    snapshot: &ExpertWorkflowRunSnapshot,
    applied: &ApplyWorkflowGraphSeedResult,
    phase: &str,
    signal: Option<&CancelToken>,
) -> Result<(), RuntimeError> {
    let cancel = signal.cloned().unwrap_or_default();
    for node in &applied.added_nodes {
        ctx.store.append_graph_record(
            &snapshot.run_id,
            &WorkflowGraphRecord::Node(WorkflowGraphNodeRecord {
                record_type: NodeRecordType::Value,
                node: node.clone(),
                run_id: snapshot.run_id.clone(),
                timestamp: ctx.timestamp(),
            }),
            &cancel,
        )?;
    }
    for edge in &applied.added_edges {
        ctx.store.append_graph_record(
            &snapshot.run_id,
            &WorkflowGraphRecord::Edge(WorkflowGraphEdgeRecord {
                record_type: EdgeRecordType::Value,
                edge: edge.clone(),
                run_id: snapshot.run_id.clone(),
                timestamp: ctx.timestamp(),
            }),
            &cancel,
        )?;
    }
    for collection in &applied.added_collections {
        ctx.store.append_graph_record(
            &snapshot.run_id,
            &WorkflowGraphRecord::Collection(WorkflowGraphCollectionRecord {
                record_type: CollectionRecordType::Value,
                collection: collection.clone(),
                run_id: snapshot.run_id.clone(),
                timestamp: ctx.timestamp(),
            }),
            &cancel,
        )?;
    }
    ctx.store.append_graph_record(
        &snapshot.run_id,
        &WorkflowGraphRecord::Op(WorkflowGraphOpRecord {
            collection_id: None,
            edge_ids: Some(applied.added_edges.iter().map(edge_id).collect()),
            record_type: OpRecordType::Value,
            node_id: None,
            node_ids: Some(
                applied
                    .added_nodes
                    .iter()
                    .map(|node| node.id.clone())
                    .collect(),
            ),
            phase: Some(phase.to_string()),
            payload: Some(object(vec![
                (
                    "collectionIds",
                    json!(
                        applied
                            .added_collections
                            .iter()
                            .map(|collection| collection.collection_id.clone())
                            .collect::<Vec<_>>()
                    ),
                ),
                ("sourcePhase", json!(phase)),
            ])),
            run_id: snapshot.run_id.clone(),
            status: None,
            timestamp: ctx.timestamp(),
            type_: "graph_seeded".to_string(),
        }),
        &cancel,
    )?;
    Ok(())
}
