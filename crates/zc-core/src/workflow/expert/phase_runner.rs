//! Port of `apps/zcode-cli/packages/core/src/workflow/expert/phase-runner.ts` (200 lines).
//!
//! `runningSnapshot`, which the `onChildSessionStarted` callback reassigns while the agent
//! runs, is shared through a mutex (the runner may call the callback from its own thread). The
//! fields of every literal are written in the original's order, so the clock is read in the
//! same order.

use std::sync::{Arc, Mutex};

use serde_json::{Map, Value, json};
use zc_contracts::tracing::tracer::{CreateChildTraceContextOptions, create_child_trace_context};
use zc_contracts::workflow::index::{
    ExpertWorkflowRunSnapshot, WorkflowActivityKind, WorkflowActivitySnapshot, WorkflowArtifact,
    WorkflowEventType, WorkflowNodeStatus, WorkflowPhaseDefinition,
};
use zc_rt::CancelToken;

use super::ids::phase_node_id;
use super::prompts::build_phase_prompt;
use super::runtime_context::{ExpertWorkflowRuntimeContext, PhasePatch};
use super::types::{
    ExpertPhaseRunResult, ExpertWorkflowAgentRunInput, ExpertWorkflowChildSessionStartedEvent,
    ExpertWorkflowRunOptions,
};
use crate::runtime::types::RuntimeError;
use crate::workflow::scheduler::events::EmitEventOptions;
use crate::workflow::scheduler::types::ChildSessionStartedSink;

fn truthy(value: Option<&String>) -> Option<String> {
    value.filter(|text| !text.is_empty()).cloned()
}

fn read(shared: &Mutex<ExpertWorkflowRunSnapshot>) -> ExpertWorkflowRunSnapshot {
    shared
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
        .clone()
}

fn write(shared: &Mutex<ExpertWorkflowRunSnapshot>, snapshot: ExpertWorkflowRunSnapshot) {
    *shared
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner()) = snapshot;
}

pub fn run_phase(
    ctx: &ExpertWorkflowRuntimeContext,
    snapshot: &ExpertWorkflowRunSnapshot,
    definition: &WorkflowPhaseDefinition,
    options: &ExpertWorkflowRunOptions,
) -> Result<ExpertPhaseRunResult, RuntimeError> {
    let activity_id = (ctx.create_activity_id)();
    let input_artifact_paths: Vec<String> = snapshot
        .artifacts
        .iter()
        .map(|artifact| artifact.path.clone())
        .collect();
    let phase_trace_context = options.trace_context.as_ref().map(|parent| {
        let attributes: Map<String, Value> = [
            ("workflowActivityId", json!(activity_id)),
            ("workflowKind", json!(ctx.definition.kind)),
            ("workflowPhase", json!(definition.phase)),
            ("workflowRunId", json!(snapshot.run_id)),
        ]
        .into_iter()
        .map(|(key, value)| (key.to_string(), value))
        .collect();
        create_child_trace_context(
            parent,
            CreateChildTraceContextOptions {
                attributes: Some(attributes),
                session_id: parent.session_id.clone(),
                ..CreateChildTraceContextOptions::default()
            },
        )
    });
    let phase_trace_id = phase_trace_context
        .as_ref()
        .map(|trace| trace.trace_id.clone());
    let signal = options.abort_signal.as_ref();
    let cancel = signal.cloned().unwrap_or_default();
    let active = ctx.update_phase(
        snapshot,
        &definition.phase,
        &PhasePatch {
            activity_id: Some(Some(activity_id.clone())),
            error: Some(None),
            started_at: Some(Some(ctx.timestamp())),
            status: Some(WorkflowNodeStatus::Active),
            trace_id: Some(phase_trace_id.clone()),
            ..PhasePatch::default()
        },
    );
    let active_with_activity = ctx.upsert_activity(
        &active,
        &WorkflowActivitySnapshot {
            activity_id: activity_id.clone(),
            artifact_path: None,
            completed_at: None,
            error: None,
            input_artifact_paths: input_artifact_paths.clone(),
            kind: WorkflowActivityKind::AgentSession,
            model: None,
            node_id: Some(phase_node_id(&definition.phase)),
            output_artifact_paths: Vec::new(),
            parent_session_id: active.session_id.clone(),
            phase: definition.phase.clone(),
            session_id: None,
            started_at: ctx.timestamp(),
            status: WorkflowNodeStatus::Active,
            trace_id: phase_trace_id.clone(),
            turn_id: None,
        },
    );
    ctx.store.write_snapshot(&active_with_activity, &cancel)?;
    ctx.append_graph_status(
        &active,
        &definition.phase,
        WorkflowNodeStatus::Active,
        signal,
    )?;
    ctx.append_event(
        &active.run_id,
        WorkflowEventType::PhaseStarted,
        EmitEventOptions {
            message: Some(format!("{} started.", definition.title)),
            phase: Some(definition.phase.clone()),
            signal: signal.cloned(),
            ..EmitEventOptions::default()
        },
    )?;
    let running_snapshot = Arc::new(Mutex::new(active_with_activity.clone()));

    let attempt = (|| -> Result<ExpertPhaseRunResult, RuntimeError> {
        let on_child_session_started: ChildSessionStartedSink = {
            let shared = running_snapshot.clone();
            let ctx = ctx.clone();
            let activity_id = activity_id.clone();
            let phase = definition.phase.clone();
            let abort_signal = options.abort_signal.clone();
            Arc::new(
                move |event: &ExpertWorkflowChildSessionStartedEvent| -> Result<(), RuntimeError> {
                    let current = read(&shared);
                    let Some(current_activity) = current
                        .activities
                        .iter()
                        .find(|activity| activity.activity_id == activity_id)
                        .cloned()
                    else {
                        return Ok(());
                    };
                    if current_activity.status != WorkflowNodeStatus::Active {
                        return Ok(());
                    }
                    let trace_id = event.trace_id.clone().or(current_activity.trace_id.clone());
                    let turn_id = event.turn_id.clone().or(current_activity.turn_id.clone());
                    let phased = ctx.update_phase(
                        &current,
                        &phase,
                        &PhasePatch {
                            session_id: Some(Some(event.session_id.clone())),
                            trace_id: Some(trace_id.clone()),
                            turn_id: Some(turn_id.clone()),
                            ..PhasePatch::default()
                        },
                    );
                    let mut linked = current_activity.clone();
                    if let Some(model) = truthy(event.model.as_ref()) {
                        linked.model = Some(model);
                    }
                    linked.session_id = Some(event.session_id.clone());
                    linked.trace_id = trace_id;
                    linked.turn_id = turn_id;
                    let next = ctx.upsert_activity(&phased, &linked);
                    write(&shared, next.clone());
                    let cancel = abort_signal.clone().unwrap_or_default();
                    ctx.store.write_snapshot(&next, &cancel)?;
                    let mut payload = Map::new();
                    payload.insert("activityId".to_string(), json!(activity_id));
                    if let Some(model) = truthy(event.model.as_ref()) {
                        payload.insert("model".to_string(), json!(model));
                    }
                    payload.insert("sessionId".to_string(), json!(event.session_id));
                    if let Some(trace_id) = truthy(event.trace_id.as_ref()) {
                        payload.insert("traceId".to_string(), json!(trace_id));
                    }
                    if let Some(turn_id) = truthy(event.turn_id.as_ref()) {
                        payload.insert("turnId".to_string(), json!(turn_id));
                    }
                    ctx.append_event(
                        &next.run_id,
                        WorkflowEventType::WorkflowSessionLinked,
                        EmitEventOptions {
                            message: Some(format!("Workflow session linked: {}", event.session_id)),
                            node_id: Some(phase_node_id(&phase)),
                            payload: Some(payload),
                            phase: Some(phase.clone()),
                            signal: abort_signal.clone(),
                        },
                    )?;
                    Ok(())
                },
            )
        };
        let result = ctx.agent_runner.run(ExpertWorkflowAgentRunInput {
            abort_signal: options.abort_signal.clone(),
            activity_id: activity_id.clone(),
            cwd: options.cwd.clone(),
            on_child_session_started: Some(on_child_session_started),
            on_event: options.on_event.clone(),
            parent_session_id: active.session_id.clone(),
            phase: definition.phase.clone(),
            prompt: build_phase_prompt(&read(&running_snapshot), definition),
            run_id: active.run_id.clone(),
            task: active.task.clone(),
            trace_context: phase_trace_context.clone(),
            workflow_kind: Some(ctx.definition.kind.clone()),
        })?;
        let artifact_path = definition
            .artifact_path
            .clone()
            .unwrap_or_else(|| format!("artifacts/{}.md", definition.phase));
        let artifact =
            ctx.store
                .write_artifact(&active.run_id, &artifact_path, &result.response, &cancel)?;
        let running = read(&running_snapshot);
        let result_trace_id = result.trace_id.clone().or_else(|| phase_trace_id.clone());
        let completed = ctx.update_phase(
            &running,
            &definition.phase,
            &PhasePatch {
                activity_id: Some(Some(activity_id.clone())),
                artifact_path: Some(Some(artifact.relative_path.clone())),
                completed_at: Some(Some(ctx.timestamp())),
                session_id: Some(Some(result.session_id.clone())),
                status: Some(WorkflowNodeStatus::Completed),
                trace_id: Some(result_trace_id.clone()),
                turn_id: Some(result.turn_id.clone()),
                ..PhasePatch::default()
            },
        );
        let completed_at = ctx.timestamp();
        let started_at = running
            .activities
            .iter()
            .find(|activity| activity.activity_id == activity_id)
            .map(|activity| activity.started_at.clone())
            .unwrap_or_else(|| ctx.timestamp());
        let completed_with_activity = ctx.upsert_activity(
            &completed,
            &WorkflowActivitySnapshot {
                activity_id: activity_id.clone(),
                artifact_path: Some(artifact.relative_path.clone()),
                completed_at: Some(completed_at),
                error: None,
                input_artifact_paths: input_artifact_paths.clone(),
                kind: WorkflowActivityKind::AgentSession,
                model: truthy(result.model.as_ref()),
                node_id: Some(phase_node_id(&definition.phase)),
                output_artifact_paths: vec![artifact.relative_path.clone()],
                parent_session_id: active.session_id.clone(),
                phase: definition.phase.clone(),
                session_id: Some(result.session_id.clone()),
                started_at,
                status: WorkflowNodeStatus::Completed,
                trace_id: result_trace_id,
                turn_id: result.turn_id.clone(),
            },
        );
        let with_artifact = ctx.add_artifact(
            &completed_with_activity,
            &WorkflowArtifact {
                content_type: "text/markdown".to_string(),
                created_at: ctx.timestamp(),
                label: definition.title.clone(),
                path: artifact.relative_path.clone(),
                phase: Some(definition.phase.clone()),
            },
        );
        ctx.store.write_snapshot(&with_artifact, &cancel)?;
        ctx.append_graph_status(
            &with_artifact,
            &definition.phase,
            WorkflowNodeStatus::Completed,
            signal,
        )?;
        ctx.append_event(
            &with_artifact.run_id,
            WorkflowEventType::ArtifactWritten,
            EmitEventOptions {
                message: Some(format!("Artifact written: {}", artifact.relative_path)),
                phase: Some(definition.phase.clone()),
                signal: signal.cloned(),
                ..EmitEventOptions::default()
            },
        )?;
        ctx.append_event(
            &with_artifact.run_id,
            WorkflowEventType::PhaseCompleted,
            EmitEventOptions {
                message: Some(format!("{} completed.", definition.title)),
                phase: Some(definition.phase.clone()),
                signal: signal.cloned(),
                ..EmitEventOptions::default()
            },
        )?;
        Ok(ExpertPhaseRunResult {
            response: result.response,
            snapshot: with_artifact,
        })
    })();

    let error = match attempt {
        Ok(done) => return Ok(done),
        Err(error) => error,
    };
    if signal.is_some_and(CancelToken::is_cancelled) {
        return Err(error);
    }
    let error_message = error.message();
    let running = read(&running_snapshot);
    let current_activity = running
        .activities
        .iter()
        .find(|activity| activity.activity_id == activity_id)
        .cloned();
    let failed = ctx.update_phase(
        &running,
        &definition.phase,
        &PhasePatch {
            activity_id: Some(Some(activity_id.clone())),
            completed_at: Some(Some(ctx.timestamp())),
            error: Some(Some(error_message.clone())),
            status: Some(WorkflowNodeStatus::Failed),
            ..PhasePatch::default()
        },
    );
    let completed_at = ctx.timestamp();
    let started_at = current_activity
        .as_ref()
        .map(|activity| activity.started_at.clone())
        .unwrap_or_else(|| ctx.timestamp());
    let failed_with_activity = ctx.upsert_activity(
        &failed,
        &WorkflowActivitySnapshot {
            activity_id: activity_id.clone(),
            artifact_path: None,
            completed_at: Some(completed_at),
            error: Some(error_message.clone()),
            input_artifact_paths,
            kind: WorkflowActivityKind::AgentSession,
            model: truthy(current_activity.as_ref().and_then(|a| a.model.as_ref())),
            node_id: Some(phase_node_id(&definition.phase)),
            output_artifact_paths: Vec::new(),
            parent_session_id: active.session_id.clone(),
            phase: definition.phase.clone(),
            session_id: truthy(
                current_activity
                    .as_ref()
                    .and_then(|a| a.session_id.as_ref()),
            ),
            started_at,
            status: WorkflowNodeStatus::Failed,
            trace_id: current_activity
                .as_ref()
                .and_then(|a| a.trace_id.clone())
                .or_else(|| phase_trace_id.clone()),
            turn_id: truthy(current_activity.as_ref().and_then(|a| a.turn_id.as_ref())),
        },
    );
    ctx.store.write_snapshot(&failed_with_activity, &cancel)?;
    ctx.append_graph_status(
        &failed_with_activity,
        &definition.phase,
        WorkflowNodeStatus::Failed,
        signal,
    )?;
    ctx.append_event(
        &failed_with_activity.run_id,
        WorkflowEventType::PhaseFailed,
        EmitEventOptions {
            message: Some(error_message),
            phase: Some(definition.phase.clone()),
            signal: signal.cloned(),
            ..EmitEventOptions::default()
        },
    )?;
    Err(error)
}
