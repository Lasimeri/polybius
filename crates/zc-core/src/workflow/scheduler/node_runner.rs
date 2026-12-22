//! Port of `apps/zcode-cli/packages/core/src/workflow/scheduler/node-runner.ts` (259 lines).
//!
//! The async body of `runWorkflowNode` is cut at its one await that is not a store write, the
//! `runner.run` call:
//! - [`run_workflow_node`] runs the start section (up to `resolveStarted`) on the caller's
//!   thread, builds the runner input and starts `runner.run` on a `zc_rt::registry` thread. That
//!   thread posts into the scheduler's mailbox: `onChildSessionStarted` posts
//!   [`WorkflowSchedulerNodeMessage::ChildSessionStarted`] and waits for the reply, the end of
//!   `runner.run` posts [`WorkflowSchedulerNodeMessage::Settled`].
//! - [`WorkflowSchedulerNodePromise::child_session_started`] is the callback's body and
//!   [`WorkflowSchedulerNodePromise::settle`] the `try` rest and the `catch`; the scheduler runs
//!   both on its own thread when it takes the message, so the snapshot has one owner.
//!
//! Deviation: a store failure in the start section returns `Err` from [`run_workflow_node`]; in
//! the original the promise rejects while `started` never settles, so the scheduler waits on it
//! forever.

use serde_json::{Value, json};
use zc_contracts::tracing::tracer::{CreateChildTraceContextOptions, create_child_trace_context};
use zc_contracts::workflow::index::{
    WorkflowActivityKind, WorkflowActivitySnapshot, WorkflowArtifact, WorkflowEventType,
    WorkflowGraphNode, WorkflowNodeStatus,
};
use zc_rt::CancelToken;

use super::events::{EmitEventOptions, WorkflowSchedulerEventLog};
use super::graph::{
    GraphNodePatch, add_artifact, compact_workflow_payload, update_graph_node, upsert_activity,
};
use super::prompts::{build_default_node_prompt, safe_artifact_name};
use super::types::{
    BuildPromptInput, ChildSessionStartedSink, NodeRunOutcome, NodeRunStarted,
    WorkflowGraphSchedulerActivityInput, WorkflowGraphSchedulerActivityResult,
    WorkflowGraphSchedulerChildSessionStartedEvent, WorkflowGraphSchedulerRunOptions,
    WorkflowGraphSchedulerRunner, WorkflowGraphSchedulerSnapshotAccess,
    WorkflowSchedulerNodeMessage, WorkflowSchedulerNodePromise, WriteArtifactFn, WriteSnapshotFn,
};
use crate::runtime::types::RuntimeError;
use std::sync::Arc;

#[derive(Clone)]
pub struct WorkflowNodeRunnerRuntime {
    pub create_activity_id: Arc<dyn Fn() -> String + Send + Sync>,
    pub event_log: WorkflowSchedulerEventLog,
    pub runner: Arc<dyn WorkflowGraphSchedulerRunner>,
    pub write_artifact: WriteArtifactFn,
    pub write_snapshot: WriteSnapshotFn,
}

fn object(entries: Vec<(&str, Value)>) -> serde_json::Map<String, Value> {
    entries
        .into_iter()
        .map(|(key, value)| (key.to_string(), value))
        .collect()
}

fn truthy(value: Option<&String>) -> Option<String> {
    value.filter(|text| !text.is_empty()).cloned()
}

/// `runWorkflowNode(snapshotAccess, node, options, maxAttempts, runtime)`. `mailbox` is where
/// the runner thread posts (the scheduler's `Promise.race` over its active nodes).
pub fn run_workflow_node(
    snapshot_access: &dyn WorkflowGraphSchedulerSnapshotAccess,
    node: &WorkflowGraphNode,
    options: &WorkflowGraphSchedulerRunOptions,
    max_attempts: i64,
    runtime: &WorkflowNodeRunnerRuntime,
    mailbox: &zc_rt::Sender<WorkflowSchedulerNodeMessage>,
) -> Result<WorkflowSchedulerNodePromise, RuntimeError> {
    let initial_snapshot = snapshot_access.get_snapshot();
    let activity_id = (runtime.create_activity_id)();
    let started_at = runtime.event_log.timestamp();
    let input_artifact_paths: Vec<String> = initial_snapshot
        .artifacts
        .iter()
        .map(|artifact| artifact.path.clone())
        .collect();
    let trace_context = options.trace_context.as_ref().map(|parent| {
        create_child_trace_context(
            parent,
            CreateChildTraceContextOptions {
                attributes: Some(object(vec![
                    ("workflowActivityId", json!(activity_id)),
                    ("workflowKind", json!(initial_snapshot.kind)),
                    ("workflowNodeId", json!(node.id)),
                    ("workflowPhase", json!(options.phase)),
                    ("workflowRunId", json!(initial_snapshot.run_id)),
                ])),
                session_id: parent.session_id.clone(),
                ..CreateChildTraceContextOptions::default()
            },
        )
    });
    let active_snapshot = upsert_activity(
        &update_graph_node(
            &initial_snapshot,
            &node.id,
            &GraphNodePatch {
                attempts: None,
                error: Some(None),
                status: Some(WorkflowNodeStatus::Active),
            },
        ),
        &WorkflowActivitySnapshot {
            activity_id: activity_id.clone(),
            artifact_path: None,
            completed_at: None,
            error: None,
            input_artifact_paths: input_artifact_paths.clone(),
            kind: WorkflowActivityKind::AgentSession,
            model: None,
            node_id: Some(node.id.clone()),
            output_artifact_paths: Vec::new(),
            parent_session_id: options.parent_session_id.clone(),
            phase: options.phase.clone(),
            session_id: None,
            started_at: started_at.clone(),
            status: WorkflowNodeStatus::Active,
            trace_id: trace_context.as_ref().map(|trace| trace.trace_id.clone()),
            turn_id: None,
        },
        &runtime.event_log.timestamp(),
    );
    let signal = options.abort_signal.as_ref();
    (runtime.write_snapshot)(&active_snapshot, signal)?;
    snapshot_access.set_snapshot(active_snapshot.clone());
    runtime.event_log.append_graph_status(
        &active_snapshot,
        &node.id,
        &options.phase,
        WorkflowNodeStatus::Active,
        signal,
    )?;
    runtime.event_log.emit_event(
        &active_snapshot,
        WorkflowEventType::NodeStarted,
        EmitEventOptions {
            message: Some(format!("Node started: {}", node.title)),
            node_id: Some(node.id.clone()),
            phase: Some(options.phase.clone()),
            signal: options.abort_signal.clone(),
            ..EmitEventOptions::default()
        },
    )?;

    let on_child_session_started: ChildSessionStartedSink = {
        let mailbox = mailbox.clone();
        let node_id = node.id.clone();
        Arc::new(
            move |event: &WorkflowGraphSchedulerChildSessionStartedEvent| -> Result<(), RuntimeError> {
                let (reply, replies) = zc_rt::mailbox::<Result<(), RuntimeError>>();
                let message = WorkflowSchedulerNodeMessage::ChildSessionStarted {
                    node_id: node_id.clone(),
                    event: event.clone(),
                    reply,
                };
                if mailbox.send(message).is_err() {
                    return Err(RuntimeError::new("Workflow scheduler stopped"));
                }
                match replies.recv(&CancelToken::new()) {
                    Ok(result) => result,
                    Err(_) => Err(RuntimeError::new("Workflow scheduler stopped")),
                }
            },
        )
    };
    let prompt = match &options.build_prompt {
        Some(build_prompt) => build_prompt(BuildPromptInput {
            node,
            phase: &options.phase,
            snapshot: &active_snapshot,
        }),
        None => build_default_node_prompt(&active_snapshot, node, &options.phase),
    };
    let input = WorkflowGraphSchedulerActivityInput {
        abort_signal: options.abort_signal.clone(),
        activity_id: activity_id.clone(),
        cwd: options.cwd.clone(),
        node: node.clone(),
        on_child_session_started: Some(on_child_session_started),
        on_event: options.on_event.clone(),
        parent_session_id: options.parent_session_id.clone(),
        phase: options.phase.clone(),
        prompt,
        run_id: active_snapshot.run_id.clone(),
        task: active_snapshot.task.clone(),
        trace_context: trace_context.clone(),
    };
    let runner = runtime.runner.clone();
    let sender = mailbox.clone();
    let node_id = node.id.clone();
    let thread = zc_rt::registry::spawn(&format!("workflow-node-{}", node.id), move || {
        let result = runner.run(input);
        // A closed mailbox means the scheduler has already rejected; the result has no reader,
        // as a promise nobody awaits any more.
        drop(sender.send(WorkflowSchedulerNodeMessage::Settled { node_id, result }));
    });

    Ok(WorkflowSchedulerNodePromise {
        node_id: node.id.clone(),
        started: NodeRunStarted {
            snapshot: active_snapshot,
        },
        activity_id,
        input_artifact_paths,
        max_attempts,
        node: node.clone(),
        started_at,
        trace_context,
        thread: Some(thread),
    })
}

impl WorkflowSchedulerNodePromise {
    /// The body of the `onChildSessionStarted` callback.
    pub fn child_session_started(
        &self,
        snapshot_access: &dyn WorkflowGraphSchedulerSnapshotAccess,
        event: &WorkflowGraphSchedulerChildSessionStartedEvent,
        options: &WorkflowGraphSchedulerRunOptions,
        runtime: &WorkflowNodeRunnerRuntime,
    ) -> Result<(), RuntimeError> {
        let latest_snapshot = snapshot_access.get_snapshot();
        let Some(current_activity) = latest_snapshot
            .activities
            .iter()
            .find(|activity| activity.activity_id == self.activity_id)
            .cloned()
        else {
            return Ok(());
        };
        if current_activity.status != WorkflowNodeStatus::Active {
            return Ok(());
        }
        let mut linked = current_activity.clone();
        if let Some(model) = truthy(event.model.as_ref()) {
            linked.model = Some(model);
        }
        linked.session_id = Some(event.session_id.clone());
        linked.trace_id = event.trace_id.clone().or(current_activity.trace_id.clone());
        linked.turn_id = event.turn_id.clone().or(current_activity.turn_id.clone());
        let child_started_snapshot =
            upsert_activity(&latest_snapshot, &linked, &runtime.event_log.timestamp());
        (runtime.write_snapshot)(&child_started_snapshot, options.abort_signal.as_ref())?;
        snapshot_access.set_snapshot(child_started_snapshot.clone());
        runtime.event_log.emit_event(
            &child_started_snapshot,
            WorkflowEventType::WorkflowSessionLinked,
            EmitEventOptions {
                message: Some(format!("Workflow session linked: {}", event.session_id)),
                node_id: Some(self.node.id.clone()),
                payload: Some(compact_workflow_payload(vec![
                    ("activityId", Some(json!(self.activity_id))),
                    ("model", event.model.clone().map(Value::String)),
                    ("sessionId", Some(json!(event.session_id))),
                    ("traceId", event.trace_id.clone().map(Value::String)),
                    ("turnId", event.turn_id.clone().map(Value::String)),
                ])),
                phase: Some(options.phase.clone()),
                signal: options.abort_signal.clone(),
            },
        )?;
        Ok(())
    }

    /// The promise's end: the rest of the `try` after `runner.run`, or the `catch`.
    pub fn settle(
        mut self,
        snapshot_access: &dyn WorkflowGraphSchedulerSnapshotAccess,
        result: Result<WorkflowGraphSchedulerActivityResult, RuntimeError>,
        options: &WorkflowGraphSchedulerRunOptions,
        runtime: &WorkflowNodeRunnerRuntime,
    ) -> Result<NodeRunOutcome, RuntimeError> {
        if let Some(thread) = self.thread.take() {
            // The thread posted its result as its last step; joining waits only for its exit.
            drop(thread.join());
        }
        let error = match result
            .and_then(|result| self.complete(snapshot_access, &result, options, runtime))
        {
            Ok(outcome) => return Ok(outcome),
            Err(error) => error,
        };
        if options
            .abort_signal
            .as_ref()
            .is_some_and(CancelToken::is_cancelled)
        {
            return Err(error);
        }
        let node = &self.node;
        let attempts = node.attempts.unwrap_or(0) + 1;
        let error_message = error.message();
        let next_status = if attempts >= self.max_attempts {
            WorkflowNodeStatus::Failed
        } else {
            WorkflowNodeStatus::Pending
        };
        let latest_snapshot = snapshot_access.get_snapshot();
        let current_activity = latest_snapshot
            .activities
            .iter()
            .find(|activity| activity.activity_id == self.activity_id)
            .cloned();
        let failed_snapshot = upsert_activity(
            &update_graph_node(
                &latest_snapshot,
                &node.id,
                &GraphNodePatch {
                    attempts: Some(Some(attempts)),
                    error: Some(Some(error_message.clone())),
                    status: Some(next_status),
                },
            ),
            &WorkflowActivitySnapshot {
                activity_id: self.activity_id.clone(),
                artifact_path: None,
                completed_at: Some(runtime.event_log.timestamp()),
                error: Some(error_message.clone()),
                input_artifact_paths: self.input_artifact_paths.clone(),
                kind: WorkflowActivityKind::AgentSession,
                model: truthy(current_activity.as_ref().and_then(|a| a.model.as_ref())),
                node_id: Some(node.id.clone()),
                output_artifact_paths: Vec::new(),
                parent_session_id: options.parent_session_id.clone(),
                phase: options.phase.clone(),
                session_id: truthy(
                    current_activity
                        .as_ref()
                        .and_then(|a| a.session_id.as_ref()),
                ),
                started_at: self.started_at.clone(),
                status: next_status,
                trace_id: current_activity
                    .as_ref()
                    .and_then(|a| a.trace_id.clone())
                    .or_else(|| {
                        self.trace_context
                            .as_ref()
                            .map(|trace| trace.trace_id.clone())
                    }),
                turn_id: truthy(current_activity.as_ref().and_then(|a| a.turn_id.as_ref())),
            },
            &runtime.event_log.timestamp(),
        );
        let signal = options.abort_signal.as_ref();
        (runtime.write_snapshot)(&failed_snapshot, signal)?;
        snapshot_access.set_snapshot(failed_snapshot.clone());
        runtime.event_log.append_graph_status(
            &failed_snapshot,
            &node.id,
            &options.phase,
            next_status,
            signal,
        )?;
        runtime.event_log.emit_event(
            &failed_snapshot,
            WorkflowEventType::NodeFailed,
            EmitEventOptions {
                message: Some(error_message),
                node_id: Some(node.id.clone()),
                payload: Some(object(vec![
                    ("attempts", json!(attempts)),
                    ("retry", json!(next_status == WorkflowNodeStatus::Pending)),
                ])),
                phase: Some(options.phase.clone()),
                signal: options.abort_signal.clone(),
            },
        )?;
        Ok(NodeRunOutcome {
            node_id: node.id.clone(),
            ok: false,
            snapshot: failed_snapshot,
        })
    }

    fn complete(
        &self,
        snapshot_access: &dyn WorkflowGraphSchedulerSnapshotAccess,
        result: &WorkflowGraphSchedulerActivityResult,
        options: &WorkflowGraphSchedulerRunOptions,
        runtime: &WorkflowNodeRunnerRuntime,
    ) -> Result<NodeRunOutcome, RuntimeError> {
        let node = &self.node;
        let signal = options.abort_signal.as_ref();
        let artifact = (runtime.write_artifact)(
            &self.started.snapshot.run_id,
            &format!(
                "{}/{}.md",
                options
                    .artifact_directory
                    .as_deref()
                    .unwrap_or("artifacts/exec"),
                safe_artifact_name(&node.id)
            ),
            &result.response,
            signal,
        )?;
        let latest_snapshot = snapshot_access.get_snapshot();
        let completed_snapshot = add_artifact(
            &upsert_activity(
                &update_graph_node(
                    &latest_snapshot,
                    &node.id,
                    &GraphNodePatch {
                        attempts: Some(node.attempts),
                        error: Some(None),
                        status: Some(WorkflowNodeStatus::Completed),
                    },
                ),
                &WorkflowActivitySnapshot {
                    activity_id: self.activity_id.clone(),
                    artifact_path: Some(artifact.relative_path.clone()),
                    completed_at: Some(runtime.event_log.timestamp()),
                    error: None,
                    input_artifact_paths: self.input_artifact_paths.clone(),
                    kind: WorkflowActivityKind::AgentSession,
                    model: truthy(result.model.as_ref()),
                    node_id: Some(node.id.clone()),
                    output_artifact_paths: vec![artifact.relative_path.clone()],
                    parent_session_id: options.parent_session_id.clone(),
                    phase: options.phase.clone(),
                    session_id: Some(result.session_id.clone()),
                    started_at: self.started_at.clone(),
                    status: WorkflowNodeStatus::Completed,
                    trace_id: result.trace_id.clone().or_else(|| {
                        self.trace_context
                            .as_ref()
                            .map(|trace| trace.trace_id.clone())
                    }),
                    turn_id: result.turn_id.clone(),
                },
                &runtime.event_log.timestamp(),
            ),
            &WorkflowArtifact {
                content_type: "text/markdown".to_string(),
                created_at: runtime.event_log.timestamp(),
                label: node.title.clone(),
                path: artifact.relative_path.clone(),
                phase: Some(options.phase.clone()),
            },
            &runtime.event_log.timestamp(),
        );
        (runtime.write_snapshot)(&completed_snapshot, signal)?;
        snapshot_access.set_snapshot(completed_snapshot.clone());
        runtime.event_log.append_graph_status(
            &completed_snapshot,
            &node.id,
            &options.phase,
            WorkflowNodeStatus::Completed,
            signal,
        )?;
        runtime.event_log.emit_event(
            &completed_snapshot,
            WorkflowEventType::ArtifactWritten,
            EmitEventOptions {
                message: Some(format!("Artifact written: {}", artifact.relative_path)),
                node_id: Some(node.id.clone()),
                phase: Some(options.phase.clone()),
                signal: options.abort_signal.clone(),
                ..EmitEventOptions::default()
            },
        )?;
        runtime.event_log.emit_event(
            &completed_snapshot,
            WorkflowEventType::NodeCompleted,
            EmitEventOptions {
                message: Some(format!("Node completed: {}", node.title)),
                node_id: Some(node.id.clone()),
                phase: Some(options.phase.clone()),
                signal: options.abort_signal.clone(),
                ..EmitEventOptions::default()
            },
        )?;
        Ok(NodeRunOutcome {
            node_id: node.id.clone(),
            ok: true,
            snapshot: completed_snapshot,
        })
    }
}
