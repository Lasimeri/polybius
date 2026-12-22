//! Port of `apps/zcode-cli/packages/core/src/workflow/scheduler/collection-events.ts` (73 lines).

use serde_json::{Map, Value, json};
use zc_contracts::interfaces::session_port::PortError;
use zc_contracts::workflow::index::{
    WorkflowEventType, WorkflowGraphCollectionStatus, WorkflowRunSnapshot,
};

use super::collection_runtime::WorkflowCollectionPlannerRuntime;
use super::events::EmitEventOptions;
use super::graph::{edge_id, update_graph_collection};
use super::types::{
    AppliedPlannerExpansion, SchedulerCollection, WorkflowGraphSchedulerRunOptions,
};

pub fn emit_expansion_events(
    snapshot: &WorkflowRunSnapshot,
    expansion: &AppliedPlannerExpansion,
    collection_id: &str,
    options: &WorkflowGraphSchedulerRunOptions,
    runtime: &WorkflowCollectionPlannerRuntime,
) -> Result<(), PortError> {
    if !expansion.added_nodes.is_empty() || !expansion.added_edges.is_empty() {
        let mut payload = Map::new();
        payload.insert("collectionId".to_string(), json!(collection_id));
        payload.insert(
            "edgeIds".to_string(),
            json!(
                expansion
                    .added_edges
                    .iter()
                    .map(edge_id)
                    .collect::<Vec<_>>()
            ),
        );
        payload.insert(
            "nodeIds".to_string(),
            json!(
                expansion
                    .added_nodes
                    .iter()
                    .map(|node| node.id.clone())
                    .collect::<Vec<_>>()
            ),
        );
        runtime.event_log.emit_event(
            snapshot,
            WorkflowEventType::GraphExpanded,
            EmitEventOptions {
                message: Some(format!("Graph expanded for collection: {collection_id}")),
                payload: Some(payload),
                phase: Some(options.phase.clone()),
                signal: options.abort_signal.clone(),
                ..EmitEventOptions::default()
            },
        )?;
    }
    if expansion.collection.exhausted == Some(true)
        || expansion.collection.status == Some(WorkflowGraphCollectionStatus::Exhausted)
    {
        let mut payload = Map::new();
        payload.insert("collectionId".to_string(), json!(collection_id));
        runtime.event_log.emit_event(
            snapshot,
            WorkflowEventType::CollectionExhausted,
            EmitEventOptions {
                message: Some(format!("Collection exhausted: {collection_id}")),
                payload: Some(payload),
                phase: Some(options.phase.clone()),
                signal: options.abort_signal.clone(),
                ..EmitEventOptions::default()
            },
        )?;
    }
    Ok(())
}

/// `exhaustCollection(snapshot, collection, options, runtime, payload)`: `payload` is the
/// object spread after `collectionId` in the event's payload.
pub fn exhaust_collection(
    snapshot: &WorkflowRunSnapshot,
    collection: &SchedulerCollection,
    options: &WorkflowGraphSchedulerRunOptions,
    runtime: &WorkflowCollectionPlannerRuntime,
    payload: Map<String, Value>,
) -> Result<WorkflowRunSnapshot, PortError> {
    let mut exhausted_collection = collection.clone();
    exhausted_collection.exhausted = Some(true);
    exhausted_collection.status = Some(WorkflowGraphCollectionStatus::Exhausted);
    let patch = match serde_json::to_value(&exhausted_collection) {
        Ok(Value::Object(map)) => map,
        _ => Map::new(),
    };
    let exhausted_snapshot = update_graph_collection(
        snapshot,
        &collection.collection_id,
        &patch,
        &runtime.event_log.timestamp(),
    );
    (runtime.write_snapshot)(&exhausted_snapshot, options.abort_signal.as_ref())?;
    runtime.event_log.append_collection_record(
        &exhausted_snapshot,
        &exhausted_collection,
        options.abort_signal.as_ref(),
    )?;
    let mut event_payload = Map::new();
    event_payload.insert("collectionId".to_string(), json!(collection.collection_id));
    for (key, value) in payload {
        event_payload.insert(key, value);
    }
    runtime.event_log.emit_event(
        &exhausted_snapshot,
        WorkflowEventType::CollectionExhausted,
        EmitEventOptions {
            message: Some(format!(
                "Collection exhausted: {}",
                collection.collection_id
            )),
            payload: Some(event_payload),
            phase: Some(options.phase.clone()),
            signal: options.abort_signal.clone(),
            ..EmitEventOptions::default()
        },
    )?;
    Ok(exhausted_snapshot)
}
