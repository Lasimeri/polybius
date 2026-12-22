//! Port of `apps/zcode-cli/packages/core/src/workflow/expert/run-loop.ts` (186 lines).
//!
//! The caught `unknown` is the [`RuntimeError`] the phase code returned. A store call made
//! "without a signal" (`ctx.store.writeSnapshot(cancelled)`, or `readRun` after an abort) takes a
//! token that never fires.

use serde_json::Value;
use zc_contracts::workflow::index::{
    ExpertWorkflowRunSnapshot, WorkflowArtifact, WorkflowEventType, WorkflowNodeStatus,
    WorkflowPhaseBehavior, WorkflowPhaseDefinition, WorkflowRunStatus,
};
use zc_rt::CancelToken;

use super::critic_loop::run_final_critic_loop;
use super::failures::{
    latest_workflow_activity, workflow_failure_from_error, workflow_recovery_actions,
};
use super::formatters::{format_expert_workflow_completion, format_expert_workflow_status};
use super::graph_artifacts::{
    seed_graph_from_phase_artifact, update_node_prompts_from_phase_artifact,
};
use super::phase_runner::run_phase;
use super::prompts::build_report;
use super::runtime_context::{
    ExpertWorkflowRuntimeContext, PhasePatch, SnapshotPatch, compact_workflow_payload,
    lifecycle_payload,
};
use super::scheduled_phase::run_scheduled_phase;
use super::types::{ExpertWorkflowCommandResult, ExpertWorkflowRunOptions};
use crate::runtime::types::RuntimeError;
use crate::workflow::lifecycle::{CancelWorkflowSnapshotOptions, cancel_workflow_snapshot};
use crate::workflow::scheduler::events::EmitEventOptions;

fn run_phases(
    ctx: &ExpertWorkflowRuntimeContext,
    snapshot: &mut ExpertWorkflowRunSnapshot,
    options: &ExpertWorkflowRunOptions,
) -> Result<(), RuntimeError> {
    for phase_id in &ctx.definition.phase_order {
        let phase_definition = ctx.get_phase_definition(phase_id)?;
        if phase_definition.behavior == WorkflowPhaseBehavior::Complete {
            *snapshot = complete_run(
                ctx,
                snapshot,
                &phase_definition,
                options.abort_signal.as_ref(),
            )?;
            break;
        }

        let phase = snapshot
            .phases
            .iter()
            .find(|item| item.phase == phase_definition.phase);
        if phase.is_some_and(|phase| phase.status == WorkflowNodeStatus::Completed) {
            continue;
        }
        match phase_definition.behavior {
            WorkflowPhaseBehavior::ScheduledGraph => {
                *snapshot = run_scheduled_phase(ctx, snapshot, &phase_definition, options)?;
            }
            WorkflowPhaseBehavior::Critic => {
                *snapshot = run_final_critic_loop(ctx, snapshot, &phase_definition, options)?;
            }
            WorkflowPhaseBehavior::Agent => {
                let phase_run = run_phase(ctx, snapshot, &phase_definition, options)?;
                *snapshot = phase_run.snapshot;
                *snapshot = seed_graph_from_phase_artifact(
                    ctx,
                    snapshot,
                    &phase_definition,
                    &phase_run.response,
                    options.abort_signal.as_ref(),
                )?;
                *snapshot = update_node_prompts_from_phase_artifact(
                    ctx,
                    snapshot,
                    &phase_definition,
                    &phase_run.response,
                    options.abort_signal.as_ref(),
                )?;
            }
            WorkflowPhaseBehavior::Complete => {}
        }
    }
    Ok(())
}

pub fn continue_run(
    ctx: &ExpertWorkflowRuntimeContext,
    initial_snapshot: &ExpertWorkflowRunSnapshot,
    options: &ExpertWorkflowRunOptions,
) -> Result<ExpertWorkflowCommandResult, RuntimeError> {
    let started_at = match &initial_snapshot.started_at {
        Some(started_at) => started_at.clone(),
        None => ctx.timestamp(),
    };
    let mut snapshot = ctx.update_snapshot(
        initial_snapshot,
        &SnapshotPatch {
            started_at: Some(Some(started_at)),
            status: Some(WorkflowRunStatus::Running),
            ..SnapshotPatch::default()
        },
    );

    let error = match run_phases(ctx, &mut snapshot, options) {
        Ok(()) => {
            return Ok(ExpertWorkflowCommandResult {
                report_path: snapshot.report_path.clone(),
                response: format_expert_workflow_completion(&snapshot),
                run_id: Some(snapshot.run_id.clone()),
                status: Some(snapshot.status),
                trace_id: snapshot.trace_id.clone(),
                snapshot: Some(snapshot),
            });
        }
        Err(error) => error,
    };

    let aborted = options
        .abort_signal
        .as_ref()
        .is_some_and(CancelToken::is_cancelled);
    let read_cancel = if aborted {
        CancelToken::new()
    } else {
        options.abort_signal.clone().unwrap_or_default()
    };
    let latest = ctx
        .store
        .read_run(&snapshot.run_id, &read_cancel)?
        .unwrap_or_else(|| snapshot.clone());
    let error_message = error.message();
    if aborted {
        if latest.status == WorkflowRunStatus::Cancelled {
            return Ok(ExpertWorkflowCommandResult {
                report_path: None,
                response: format_expert_workflow_status(&latest),
                run_id: Some(latest.run_id.clone()),
                status: Some(latest.status),
                trace_id: latest.trace_id.clone(),
                snapshot: Some(latest),
            });
        }
        let cancel_repair = cancel_workflow_snapshot(
            &latest,
            &CancelWorkflowSnapshotOptions {
                reason: Some(error_message.clone()),
                timestamp: ctx.timestamp(),
            },
        );
        let cancelled = cancel_repair.snapshot.clone();
        ctx.store.write_snapshot(&cancelled, &CancelToken::new())?;
        ctx.append_lifecycle_graph_changes(&cancelled, &cancel_repair.node_changes, None)?;
        ctx.append_event(
            &cancelled.run_id,
            WorkflowEventType::RunCancelled,
            EmitEventOptions {
                message: Some(error_message),
                payload: Some(lifecycle_payload(&cancel_repair)),
                ..EmitEventOptions::default()
            },
        )?;
        return Ok(ExpertWorkflowCommandResult {
            report_path: None,
            response: format_expert_workflow_status(&cancelled),
            run_id: Some(cancelled.run_id.clone()),
            status: Some(cancelled.status),
            trace_id: cancelled.trace_id.clone(),
            snapshot: Some(cancelled),
        });
    }

    let paused = pause_run_for_failure(ctx, &latest, &error, &error_message);
    let cancel = options.abort_signal.clone().unwrap_or_default();
    ctx.store.write_snapshot(&paused, &cancel)?;
    ctx.append_event(
        &paused.run_id,
        WorkflowEventType::WorkflowPaused,
        EmitEventOptions {
            message: Some(error_message.clone()),
            payload: Some(compact_workflow_payload(vec![
                (
                    "failureKind",
                    paused
                        .failure
                        .as_ref()
                        .and_then(|failure| serde_json::to_value(failure.kind).ok()),
                ),
                (
                    "retryable",
                    paused
                        .failure
                        .as_ref()
                        .map(|failure| Value::Bool(failure.retryable)),
                ),
            ])),
            phase: paused.current_phase.clone(),
            signal: options.abort_signal.clone(),
            ..EmitEventOptions::default()
        },
    )?;
    Ok(ExpertWorkflowCommandResult {
        report_path: None,
        response: format!(
            "{}\n\nPaused: {}",
            format_expert_workflow_status(&paused),
            error_message
        ),
        run_id: Some(paused.run_id.clone()),
        status: Some(paused.status),
        trace_id: paused.trace_id.clone(),
        snapshot: Some(paused),
    })
}

fn complete_run(
    ctx: &ExpertWorkflowRuntimeContext,
    snapshot: &ExpertWorkflowRunSnapshot,
    definition: &WorkflowPhaseDefinition,
    signal: Option<&CancelToken>,
) -> Result<ExpertWorkflowRunSnapshot, RuntimeError> {
    let cancel = signal.cloned().unwrap_or_default();
    let report = build_report(snapshot);
    let written = ctx.store.write_report(&snapshot.run_id, &report, &cancel)?;
    let completed_phase = ctx.update_phase(
        snapshot,
        &definition.phase,
        &PhasePatch {
            artifact_path: Some(Some(written.relative_path.clone())),
            completed_at: Some(Some(ctx.timestamp())),
            started_at: Some(Some(ctx.timestamp())),
            status: Some(WorkflowNodeStatus::Completed),
            ..PhasePatch::default()
        },
    );
    let updated = ctx.update_snapshot(
        &completed_phase,
        &SnapshotPatch {
            completed_at: Some(Some(ctx.timestamp())),
            report_path: Some(Some(written.relative_path.clone())),
            status: Some(WorkflowRunStatus::Completed),
            ..SnapshotPatch::default()
        },
    );
    let completed = ctx.add_artifact(
        &updated,
        &WorkflowArtifact {
            content_type: "text/markdown".to_string(),
            created_at: ctx.timestamp(),
            label: "Report".to_string(),
            path: written.relative_path.clone(),
            phase: Some(definition.phase.clone()),
        },
    );
    ctx.store.write_snapshot(&completed, &cancel)?;
    ctx.append_graph_status(
        &completed,
        &definition.phase,
        WorkflowNodeStatus::Completed,
        signal,
    )?;
    ctx.append_event(
        &completed.run_id,
        WorkflowEventType::RunCompleted,
        EmitEventOptions {
            message: Some(format!("{} completed.", ctx.definition.title)),
            signal: signal.cloned(),
            ..EmitEventOptions::default()
        },
    )?;
    Ok(completed)
}

fn pause_run_for_failure(
    ctx: &ExpertWorkflowRuntimeContext,
    snapshot: &ExpertWorkflowRunSnapshot,
    error: &RuntimeError,
    message: &str,
) -> ExpertWorkflowRunSnapshot {
    let activity = latest_workflow_activity(snapshot);
    let failure = workflow_failure_from_error(error, message, activity);
    let recovery_actions = workflow_recovery_actions(&failure);
    ctx.update_snapshot(
        snapshot,
        &SnapshotPatch {
            pause_reason: Some(Some(failure.message.clone())),
            recovery_actions: Some(recovery_actions),
            status: Some(WorkflowRunStatus::Paused),
            failure: Some(Some(failure)),
            ..SnapshotPatch::default()
        },
    )
}
