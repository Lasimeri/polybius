//! Port of `apps/zcode-cli/packages/core/src/workflow/expert/runtime-context.ts` (374 lines).
//!
//! - `randomUUID()` of `node:crypto` is `zc_libs::ids::uuid_v4()`; the seams a test fixes are
//!   `createActivityId` / `createRunId` of the deps, as in the original.
//! - A store call takes `&CancelToken`; an absent `AbortSignal` is a token that never fires.
//!   A rejected store promise is the [`PortError`] converted to [`RuntimeError`].
//! - `WorkflowDefinitionSchema.parse` (a `contracts` schema) is zod 3 (ruling R-SCHEMA-1); its
//!   `ZodError` is a `RuntimeError` named `"ZodError"`, so the constructor returns `Result`.
//! - `Partial<...>` patches are structs of `Option` fields (`Some(None)` sets a key to
//!   `undefined`). A spread literal keeps the struct's schema key order.
//! - `activeRunAbortControllers` holds a [`CancelToken`] per run; `registerRunAbortSignal`
//!   forwards the external signal's reason (every reason of a `CancelToken` is an `Error` in the
//!   original's terms) through an `on_cancel` guard that `dispose` drops.

use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

use serde_json::{Map, Value, json};
use zc_contracts::workflow::index::{
    CollectionRecordType, EdgeRecordType, ExpertWorkflowRunSnapshot, MetaRecordType,
    NodeRecordType, OpRecordType, WorkflowActivitySnapshot, WorkflowArtifact, WorkflowDefinition,
    WorkflowEvent, WorkflowEventType, WorkflowFailure, WorkflowGraphCollectionRecord,
    WorkflowGraphEdgeRecord, WorkflowGraphMetaRecord, WorkflowGraphNodeRecord,
    WorkflowGraphOpRecord, WorkflowGraphRecord, WorkflowNodeStatus, WorkflowPhaseDefinition,
    WorkflowPhaseSnapshot, WorkflowRecoveryAction, WorkflowRunStatus, WorkflowStorePort,
    WorkflowStoreReadLatestRunOptions, derive_workflow_session_links, workflow_definition_schema,
};
use zc_rt::{CancelGuard, CancelToken};

use super::ids::{phase_node_id, safe_run_id_segment};
use super::prompts::{create_phase_graph, update_graph_node_status};
use super::types::{
    ExpertWorkflowAgentRunner, ExpertWorkflowLookupOptions, ExpertWorkflowRuntimeDeps,
};
use crate::runtime::types::RuntimeError;
use crate::workflow::definition::{
    create_expert_workflow_definition, workflow_definition_phase_map,
};
use crate::workflow::lifecycle::{WorkflowGraphNodeChange, WorkflowSnapshotLifecycleResult};
use crate::workflow::scheduler::events::EmitEventOptions;
use crate::workflow::scheduler::types::WorkflowEventSink;

/// `Partial<Pick<ExpertWorkflowRunSnapshot, ...>>` of `updateSnapshot`.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct SnapshotPatch {
    pub completed_at: Option<Option<String>>,
    pub current_phase: Option<Option<String>>,
    pub failure: Option<Option<WorkflowFailure>>,
    pub pause_reason: Option<Option<String>>,
    pub recovery_actions: Option<Vec<WorkflowRecoveryAction>>,
    pub report_path: Option<Option<String>>,
    pub started_at: Option<Option<String>>,
    pub status: Option<WorkflowRunStatus>,
}

/// `Partial<WorkflowPhaseSnapshot>` of `updatePhase` (`phase` itself is never patched by the
/// original's callers).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct PhasePatch {
    pub artifact_path: Option<Option<String>>,
    pub activity_id: Option<Option<String>>,
    pub completed_at: Option<Option<String>>,
    pub error: Option<Option<String>>,
    pub session_id: Option<Option<String>>,
    pub started_at: Option<Option<String>>,
    pub status: Option<WorkflowNodeStatus>,
    pub trace_id: Option<Option<String>>,
    pub turn_id: Option<Option<String>>,
}

/// The value of `registerRunAbortSignal`.
pub struct RegisteredRunAbortSignal {
    pub signal: CancelToken,
    run_id: String,
    generation: u64,
    controllers: Arc<Mutex<HashMap<String, (u64, CancelToken)>>>,
    forward: Option<CancelGuard>,
}

impl RegisteredRunAbortSignal {
    /// `dispose()`.
    pub fn dispose(mut self) {
        drop(self.forward.take());
        let mut controllers = self
            .controllers
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        if controllers
            .get(&self.run_id)
            .is_some_and(|(generation, _)| *generation == self.generation)
        {
            controllers.remove(&self.run_id);
        }
    }
}

#[derive(Clone)]
pub struct ExpertWorkflowRuntimeContext {
    /// `Map<string, AbortController>`; the number tells registrations of one run apart.
    pub active_run_abort_controllers: Arc<Mutex<HashMap<String, (u64, CancelToken)>>>,
    pub agent_runner: Arc<dyn ExpertWorkflowAgentRunner>,
    pub create_activity_id: Arc<dyn Fn() -> String + Send + Sync>,
    pub create_run_id: Arc<dyn Fn() -> String + Send + Sync>,
    pub definition: WorkflowDefinition,
    pub now: Arc<dyn Fn() -> i64 + Send + Sync>,
    pub on_workflow_event: Option<WorkflowEventSink>,
    pub phase_definitions: HashMap<String, WorkflowPhaseDefinition>,
    pub store: Arc<dyn WorkflowStorePort>,
    generation: Arc<AtomicU64>,
}

/// The options of `createInitialSnapshot`.
#[derive(Debug, Clone, Default)]
pub struct CreateInitialSnapshotOptions {
    pub cwd: String,
    pub session_id: Option<String>,
    pub task: String,
    /// `traceContext?.traceId`.
    pub trace_id: Option<String>,
}

fn never() -> CancelToken {
    CancelToken::new()
}

impl ExpertWorkflowRuntimeContext {
    pub fn new(deps: ExpertWorkflowRuntimeDeps) -> Result<Self, RuntimeError> {
        let input = deps
            .definition
            .clone()
            .unwrap_or_else(create_expert_workflow_definition);
        let raw =
            serde_json::to_value(&input).map_err(|error| RuntimeError::new(error.to_string()))?;
        let parsed = zc_schema::zod3::parse(&workflow_definition_schema(), &raw)
            .map_err(|error| RuntimeError::named("ZodError", error.to_string()))?;
        let definition: WorkflowDefinition =
            serde_json::from_value(parsed).map_err(|error| RuntimeError::new(error.to_string()))?;
        let phase_definitions = workflow_definition_phase_map(&definition);
        let create_activity_id = deps
            .create_activity_id
            .unwrap_or_else(|| Arc::new(|| format!("act_{}", zc_libs::ids::uuid_v4())));
        let create_run_id = match deps.create_run_id {
            Some(create_run_id) => create_run_id,
            None => {
                let segment = safe_run_id_segment(&definition.kind);
                Arc::new(move || format!("wf_{}_{}", segment, zc_libs::ids::uuid_v4()))
            }
        };
        let now = deps.now.unwrap_or_else(|| {
            Arc::new(|| {
                std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .map(|elapsed| i64::try_from(elapsed.as_millis()).unwrap_or(i64::MAX))
                    .unwrap_or(0)
            })
        });
        Ok(Self {
            active_run_abort_controllers: Arc::new(Mutex::new(HashMap::new())),
            agent_runner: deps.agent_runner,
            create_activity_id,
            create_run_id,
            definition,
            now,
            on_workflow_event: deps.on_workflow_event,
            phase_definitions,
            store: deps.store,
            generation: Arc::new(AtomicU64::new(0)),
        })
    }

    pub fn create_initial_snapshot(
        &self,
        options: &CreateInitialSnapshotOptions,
    ) -> Result<ExpertWorkflowRunSnapshot, RuntimeError> {
        let run_id = (self.create_run_id)();
        let timestamp = self.timestamp();
        let phase_order = self.definition.phase_order.clone();
        let graph = create_phase_graph(&self.definition)
            .map_err(|error| RuntimeError::new(error.message))?;
        let snapshot = json!({
            "activities": [],
            "artifacts": [],
            "createdAt": timestamp,
            "cwd": options.cwd,
            "definitionId": self.definition.definition_id,
            "definitionVersion": self.definition.definition_version,
            "graph": graph,
            "kind": self.definition.kind,
            "phaseOrder": phase_order,
            "phases": phase_order.iter().map(|phase| json!({ "phase": phase, "status": "pending" })).collect::<Vec<_>>(),
            "recoveryActions": [],
            "runId": run_id,
            "schemaVersion": 1,
            "sessionId": options.session_id,
            "sessionLinks": [],
            "status": "pending",
            "strategy": self.definition.strategy,
            "task": options.task,
            "traceId": options.trace_id,
            "updatedAt": timestamp,
        });
        serde_json::from_value(snapshot).map_err(|error| RuntimeError::new(error.to_string()))
    }

    pub fn write_initial_graph(
        &self,
        snapshot: &ExpertWorkflowRunSnapshot,
        signal: Option<&CancelToken>,
    ) -> Result<(), RuntimeError> {
        let cancel = signal.cloned().unwrap_or_else(never);
        self.store.append_graph_record(
            &snapshot.run_id,
            &WorkflowGraphRecord::Meta(WorkflowGraphMetaRecord {
                record_type: MetaRecordType::Value,
                created_at: snapshot.created_at.clone(),
                definition_id: snapshot.definition_id.clone(),
                definition_version: snapshot.definition_version.clone(),
                phase_order: snapshot.phase_order.clone(),
                run_id: snapshot.run_id.clone(),
                schema_version: snapshot.schema_version,
                strategy: snapshot.strategy.clone(),
            }),
            &cancel,
        )?;
        for node in &snapshot.graph.nodes {
            self.store.append_graph_record(
                &snapshot.run_id,
                &WorkflowGraphRecord::Node(WorkflowGraphNodeRecord {
                    record_type: NodeRecordType::Value,
                    node: node.clone(),
                    run_id: snapshot.run_id.clone(),
                    timestamp: self.timestamp(),
                }),
                &cancel,
            )?;
        }
        for edge in &snapshot.graph.edges {
            self.store.append_graph_record(
                &snapshot.run_id,
                &WorkflowGraphRecord::Edge(WorkflowGraphEdgeRecord {
                    record_type: EdgeRecordType::Value,
                    edge: edge.clone(),
                    run_id: snapshot.run_id.clone(),
                    timestamp: self.timestamp(),
                }),
                &cancel,
            )?;
        }
        for collection in snapshot.graph.collections.as_deref().unwrap_or(&[]) {
            self.store.append_graph_record(
                &snapshot.run_id,
                &WorkflowGraphRecord::Collection(WorkflowGraphCollectionRecord {
                    record_type: CollectionRecordType::Value,
                    collection: collection.clone(),
                    run_id: snapshot.run_id.clone(),
                    timestamp: self.timestamp(),
                }),
                &cancel,
            )?;
        }
        Ok(())
    }

    pub fn append_graph_status(
        &self,
        snapshot: &ExpertWorkflowRunSnapshot,
        phase: &str,
        status: WorkflowNodeStatus,
        signal: Option<&CancelToken>,
    ) -> Result<(), RuntimeError> {
        self.append_graph_node_status(snapshot, &phase_node_id(phase), status, signal, Some(phase))
    }

    pub fn append_graph_node_status(
        &self,
        snapshot: &ExpertWorkflowRunSnapshot,
        node_id: &str,
        status: WorkflowNodeStatus,
        signal: Option<&CancelToken>,
        phase: Option<&str>,
    ) -> Result<(), RuntimeError> {
        let cancel = signal.cloned().unwrap_or_else(never);
        self.store.append_graph_record(
            &snapshot.run_id,
            &WorkflowGraphRecord::Op(WorkflowGraphOpRecord {
                collection_id: None,
                edge_ids: None,
                record_type: OpRecordType::Value,
                node_id: Some(node_id.to_string()),
                node_ids: None,
                phase: phase.map(str::to_string),
                payload: None,
                run_id: snapshot.run_id.clone(),
                status: Some(status),
                timestamp: self.timestamp(),
                type_: "update_status".to_string(),
            }),
            &cancel,
        )?;
        Ok(())
    }

    pub fn append_event(
        &self,
        run_id: &str,
        type_: WorkflowEventType,
        options: EmitEventOptions,
    ) -> Result<(), RuntimeError> {
        let event = WorkflowEvent {
            kind: self.definition.kind.clone(),
            message: options.message,
            node_id: options.node_id,
            payload: options.payload,
            phase: options.phase,
            run_id: run_id.to_string(),
            timestamp: self.timestamp(),
            type_,
        };
        let cancel = options.signal.unwrap_or_else(never);
        self.store.append_event(&event, &cancel)?;
        if let Some(on_workflow_event) = &self.on_workflow_event {
            on_workflow_event(&event);
        }
        Ok(())
    }

    pub fn append_lifecycle_graph_changes(
        &self,
        snapshot: &ExpertWorkflowRunSnapshot,
        node_changes: &[WorkflowGraphNodeChange],
        signal: Option<&CancelToken>,
    ) -> Result<(), RuntimeError> {
        for change in node_changes {
            self.append_graph_node_status(
                snapshot,
                &change.node_id,
                change.status,
                signal,
                change.phase.as_deref(),
            )?;
        }
        Ok(())
    }

    pub fn update_snapshot(
        &self,
        snapshot: &ExpertWorkflowRunSnapshot,
        patch: &SnapshotPatch,
    ) -> ExpertWorkflowRunSnapshot {
        let mut next = snapshot.clone();
        if let Some(value) = &patch.completed_at {
            next.completed_at = value.clone();
        }
        if let Some(value) = &patch.current_phase {
            next.current_phase = value.clone();
        }
        if let Some(value) = &patch.failure {
            next.failure = value.clone();
        }
        if let Some(value) = &patch.pause_reason {
            next.pause_reason = value.clone();
        }
        if let Some(value) = &patch.recovery_actions {
            next.recovery_actions = value.clone();
        }
        if let Some(value) = &patch.report_path {
            next.report_path = value.clone();
        }
        if let Some(value) = &patch.started_at {
            next.started_at = value.clone();
        }
        if let Some(value) = patch.status {
            next.status = value;
        }
        next.updated_at = self.timestamp();
        next
    }

    pub fn update_phase(
        &self,
        snapshot: &ExpertWorkflowRunSnapshot,
        phase: &str,
        patch: &PhasePatch,
    ) -> ExpertWorkflowRunSnapshot {
        let mut next = snapshot.clone();
        next.current_phase = Some(phase.to_string());
        next.graph = update_graph_node_status(&snapshot.graph, phase, patch.status);
        next.phases = snapshot
            .phases
            .iter()
            .map(|item| {
                if item.phase != phase {
                    return item.clone();
                }
                apply_phase_patch(item, patch)
            })
            .collect();
        self.update_snapshot(
            &next,
            &SnapshotPatch {
                current_phase: Some(Some(phase.to_string())),
                ..SnapshotPatch::default()
            },
        )
    }

    pub fn add_artifact(
        &self,
        snapshot: &ExpertWorkflowRunSnapshot,
        artifact: &WorkflowArtifact,
    ) -> ExpertWorkflowRunSnapshot {
        let mut artifacts: Vec<WorkflowArtifact> = snapshot
            .artifacts
            .iter()
            .filter(|item| item.path != artifact.path)
            .cloned()
            .collect();
        artifacts.push(artifact.clone());
        let mut next = snapshot.clone();
        next.artifacts = artifacts;
        next.updated_at = self.timestamp();
        next
    }

    pub fn upsert_activity(
        &self,
        snapshot: &ExpertWorkflowRunSnapshot,
        activity: &WorkflowActivitySnapshot,
    ) -> ExpertWorkflowRunSnapshot {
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
        next.updated_at = self.timestamp();
        next
    }

    pub fn resolve_snapshot(
        &self,
        options: &ExpertWorkflowLookupOptions,
    ) -> Result<Option<ExpertWorkflowRunSnapshot>, RuntimeError> {
        let cancel = options.abort_signal.clone().unwrap_or_else(never);
        if let Some(run_id) = options.run_id.as_ref().filter(|id| !id.is_empty()) {
            return Ok(self.store.read_run(run_id, &cancel)?);
        }
        Ok(self.store.read_latest_run(
            &WorkflowStoreReadLatestRunOptions {
                cwd: Some(options.cwd.clone()),
                kind: Some(self.definition.kind.clone()),
            },
            &cancel,
        )?)
    }

    pub fn get_phase_definition(
        &self,
        phase: &str,
    ) -> Result<WorkflowPhaseDefinition, RuntimeError> {
        self.phase_definitions.get(phase).cloned().ok_or_else(|| {
            RuntimeError::new(format!(
                "{} definition is missing phase: {}",
                self.definition.title, phase
            ))
        })
    }

    pub fn timestamp(&self) -> String {
        zc_json::date::to_iso((self.now)())
    }

    pub fn register_run_abort_signal(
        &self,
        run_id: &str,
        external_signal: Option<&CancelToken>,
    ) -> RegisteredRunAbortSignal {
        let controller = CancelToken::new();
        let generation = self.generation.fetch_add(1, Ordering::SeqCst);
        self.active_run_abort_controllers
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .insert(run_id.to_string(), (generation, controller.clone()));
        let mut forward = None;
        if let Some(external) = external_signal {
            match external.reason() {
                Some(reason) => {
                    controller.cancel(reason);
                }
                None => {
                    let target = controller.clone();
                    forward = Some(external.on_cancel(move |reason| {
                        target.cancel(reason.clone());
                    }));
                }
            }
        }
        RegisteredRunAbortSignal {
            signal: controller,
            run_id: run_id.to_string(),
            generation,
            controllers: self.active_run_abort_controllers.clone(),
            forward,
        }
    }
}

fn apply_phase_patch(item: &WorkflowPhaseSnapshot, patch: &PhasePatch) -> WorkflowPhaseSnapshot {
    let mut next = item.clone();
    let set = |target: &mut Option<String>, value: &Option<Option<String>>| {
        if let Some(value) = value {
            target.clone_from(value);
        }
    };
    set(&mut next.artifact_path, &patch.artifact_path);
    set(&mut next.activity_id, &patch.activity_id);
    set(&mut next.completed_at, &patch.completed_at);
    set(&mut next.error, &patch.error);
    set(&mut next.session_id, &patch.session_id);
    set(&mut next.started_at, &patch.started_at);
    if let Some(status) = patch.status {
        next.status = status;
    }
    set(&mut next.trace_id, &patch.trace_id);
    set(&mut next.turn_id, &patch.turn_id);
    next
}

pub fn lifecycle_payload(result: &WorkflowSnapshotLifecycleResult) -> Map<String, Value> {
    let mut payload = Map::new();
    payload.insert("activityIds".to_string(), json!(result.activity_ids));
    payload.insert(
        "nodeIds".to_string(),
        json!(
            result
                .node_changes
                .iter()
                .map(|change| change.node_id.clone())
                .collect::<Vec<_>>()
        ),
    );
    payload.insert("phaseIds".to_string(), json!(result.phase_ids));
    payload
}

/// `compactWorkflowPayload(value)`: the entries whose value is not `undefined` (`None`).
pub fn compact_workflow_payload(value: Vec<(&str, Option<Value>)>) -> Map<String, Value> {
    value
        .into_iter()
        .filter_map(|(key, entry)| entry.map(|entry| (key.to_string(), entry)))
        .collect()
}

pub fn dedupe_workflow_node_changes(
    changes: &[WorkflowGraphNodeChange],
) -> Vec<WorkflowGraphNodeChange> {
    let mut by_node_id: Vec<WorkflowGraphNodeChange> = Vec::new();
    for change in changes {
        match by_node_id
            .iter_mut()
            .find(|existing| existing.node_id == change.node_id)
        {
            Some(existing) => *existing = change.clone(),
            None => by_node_id.push(change.clone()),
        }
    }
    by_node_id
}
