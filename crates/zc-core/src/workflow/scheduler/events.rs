//! Port of `apps/zcode-cli/packages/core/src/workflow/scheduler/events.ts` (142 lines).
//!
//! A rejected store promise is the [`PortError`] the port returns; the `await`s run in the
//! original's order and the first failure ends the method, as the rejection does.

use serde_json::{Map, Value, json};
use zc_contracts::interfaces::session_port::PortError;
use zc_contracts::workflow::index::{
    CollectionRecordType, EdgeRecordType, NodeRecordType, OpRecordType, WorkflowEvent,
    WorkflowEventType, WorkflowGraphCollection, WorkflowGraphCollectionRecord,
    WorkflowGraphEdgeRecord, WorkflowGraphNodeRecord, WorkflowGraphOpRecord, WorkflowGraphRecord,
    WorkflowNodeStatus, WorkflowRunSnapshot,
};
use zc_rt::CancelToken;

use super::graph::edge_id;
use super::types::{
    AppendEventFn, AppendGraphRecordFn, AppliedPlannerExpansion, WorkflowEventSink,
    WorkflowGraphSchedulerDeps,
};
use std::sync::Arc;

/// The `options` of [`WorkflowSchedulerEventLog::emit_event`].
#[derive(Debug, Clone, Default)]
pub struct EmitEventOptions {
    pub message: Option<String>,
    pub node_id: Option<String>,
    pub payload: Option<Map<String, Value>>,
    pub phase: Option<String>,
    pub signal: Option<CancelToken>,
}

#[derive(Clone)]
pub struct WorkflowSchedulerEventLog {
    append_event: AppendEventFn,
    append_graph_record: AppendGraphRecordFn,
    now: Arc<dyn Fn() -> i64 + Send + Sync>,
    on_workflow_event: Option<WorkflowEventSink>,
}

impl WorkflowSchedulerEventLog {
    pub fn new(deps: &WorkflowGraphSchedulerDeps) -> Self {
        Self {
            append_event: deps.append_event.clone(),
            append_graph_record: deps.append_graph_record.clone(),
            now: deps.now.clone(),
            on_workflow_event: deps.on_workflow_event.clone(),
        }
    }

    /// `this.now().toISOString()`.
    pub fn timestamp(&self) -> String {
        zc_json::date::to_iso((self.now)())
    }

    pub fn append_graph_status(
        &self,
        snapshot: &WorkflowRunSnapshot,
        node_id: &str,
        phase: &str,
        status: WorkflowNodeStatus,
        signal: Option<&CancelToken>,
    ) -> Result<(), PortError> {
        (self.append_graph_record)(
            &snapshot.run_id,
            &WorkflowGraphRecord::Op(WorkflowGraphOpRecord {
                collection_id: None,
                edge_ids: None,
                record_type: OpRecordType::Value,
                node_id: Some(node_id.to_string()),
                node_ids: None,
                phase: Some(phase.to_string()),
                payload: None,
                run_id: snapshot.run_id.clone(),
                status: Some(status),
                timestamp: self.timestamp(),
                type_: "update_status".to_string(),
            }),
            signal,
        )
    }

    pub fn append_collection_record(
        &self,
        snapshot: &WorkflowRunSnapshot,
        collection: &WorkflowGraphCollection,
        signal: Option<&CancelToken>,
    ) -> Result<(), PortError> {
        (self.append_graph_record)(
            &snapshot.run_id,
            &WorkflowGraphRecord::Collection(WorkflowGraphCollectionRecord {
                record_type: CollectionRecordType::Value,
                collection: collection.clone(),
                run_id: snapshot.run_id.clone(),
                timestamp: self.timestamp(),
            }),
            signal,
        )
    }

    pub fn append_expansion_records(
        &self,
        snapshot: &WorkflowRunSnapshot,
        expansion: &AppliedPlannerExpansion,
        phase: &str,
        signal: Option<&CancelToken>,
    ) -> Result<(), PortError> {
        for node in &expansion.added_nodes {
            (self.append_graph_record)(
                &snapshot.run_id,
                &WorkflowGraphRecord::Node(WorkflowGraphNodeRecord {
                    record_type: NodeRecordType::Value,
                    node: node.clone(),
                    run_id: snapshot.run_id.clone(),
                    timestamp: self.timestamp(),
                }),
                signal,
            )?;
        }
        for edge in &expansion.added_edges {
            (self.append_graph_record)(
                &snapshot.run_id,
                &WorkflowGraphRecord::Edge(WorkflowGraphEdgeRecord {
                    record_type: EdgeRecordType::Value,
                    edge: edge.clone(),
                    run_id: snapshot.run_id.clone(),
                    timestamp: self.timestamp(),
                }),
                signal,
            )?;
        }
        self.append_collection_record(snapshot, &expansion.collection, signal)?;
        // `{ exhausted, plannerRuns, status }` of the normalized collection.
        let mut payload = Map::new();
        payload.insert(
            "exhausted".to_string(),
            json!(expansion.collection.exhausted),
        );
        payload.insert(
            "plannerRuns".to_string(),
            json!(expansion.collection.planner_runs),
        );
        payload.insert("status".to_string(), json!(expansion.collection.status));
        (self.append_graph_record)(
            &snapshot.run_id,
            &WorkflowGraphRecord::Op(WorkflowGraphOpRecord {
                collection_id: Some(expansion.collection.collection_id.clone()),
                edge_ids: Some(expansion.added_edges.iter().map(edge_id).collect()),
                record_type: OpRecordType::Value,
                node_id: None,
                node_ids: Some(
                    expansion
                        .added_nodes
                        .iter()
                        .map(|node| node.id.clone())
                        .collect(),
                ),
                phase: Some(phase.to_string()),
                payload: Some(payload),
                run_id: snapshot.run_id.clone(),
                status: None,
                timestamp: self.timestamp(),
                type_: "graph_expanded".to_string(),
            }),
            signal,
        )
    }

    pub fn emit_event(
        &self,
        snapshot: &WorkflowRunSnapshot,
        type_: WorkflowEventType,
        options: EmitEventOptions,
    ) -> Result<(), PortError> {
        let event = WorkflowEvent {
            kind: snapshot.kind.clone(),
            message: options.message,
            node_id: options.node_id,
            payload: options.payload,
            phase: options.phase,
            run_id: snapshot.run_id.clone(),
            timestamp: self.timestamp(),
            type_,
        };
        (self.append_event)(&event, options.signal.as_ref())?;
        if let Some(on_workflow_event) = &self.on_workflow_event {
            on_workflow_event(&event);
        }
        Ok(())
    }
}
