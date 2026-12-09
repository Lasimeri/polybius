//! Port of `apps/zcode-cli/packages/core/src/runtime/methods/rewind.ts` (391 lines), whole:
//! `executeRewindCommand`, `formatRewindStatus`, `rewindWorkspaceToCheckpoint`,
//! `finishUnavailableRewind`, each a free function over `&AgentRuntime` (ruling R-T5-15).
//!
//! The installed program's screen keeps its own `/rewind` (polybius `chat_store.rs`); this file
//! is the original's runtime method. `runWithContextAsync` (ambient trace context) is the
//! explicit `turn_trace_context` parameter (PORTING section 5).

use serde_json::{Map, Value, json};
use zc_contracts::errors::index::CoreErrorType;
use zc_contracts::events::session_events::{
    SessionEvent, SessionEventType, create_model_usage_summary_from_events,
};
use zc_contracts::interfaces::shared::{TurnId, create_message_id};
use zc_contracts::interfaces::tool_artifact_store_port::ToolArtifactReadRequest;
use zc_contracts::rewind::index::{
    EvaluateRewindTargetInput, RewindScope, RewindStrategy, WorkspaceCheckpointArtifact,
    evaluate_rewind_target, parse_workspace_checkpoint_artifact,
};
use zc_contracts::tracing::tracer::TraceContext;
use zc_rt::{CancelToken, Clock, SystemClock};

use crate::runtime::agent_runtime::AgentRuntime;
use crate::runtime::deps::trace_log_context;
use crate::runtime::helpers::rewind::rewind_on_runtime::{
    build_rewind_evaluation_items, contracts_error, format_unavailable_rewind_response,
    format_workspace_rewind_notice_body, select_checkpoint_for_rewind,
};
use crate::runtime::helpers::turn_errors::{
    AppendTurnOutcomeEventParams, append_turn_outcome_event, create_turn_cancelled_error,
    create_turn_failure_error, is_turn_cancellation_error, throw_if_turn_aborted,
};
use crate::runtime::internal_turn_methods::{
    FinishUnavailableRewindOptions, RewindWorkspaceToCheckpointOptions,
};
use crate::runtime::methods::events::{append_event, create_event, ensure_session_persisted};
use crate::runtime::methods::message_persistence::{
    persist_synthetic_user_notice, rebuild_projection,
};
use crate::runtime::methods::steering::{begin_active_turn, finish_active_turn};
use crate::runtime::methods::usage_observability::{
    RecordTurnUsageFactInput, TurnUsageFactStatus, record_turn_usage_fact,
};
use crate::runtime::methods::workspace_checkpoints::restore_workspace_checkpoint_artifact;
use crate::runtime::types::{
    ActiveTurnKind, ParsedRewindCommand, RuntimeError, TurnResult, WorkspaceRewindResult,
};
use crate::system_reminder::source::SystemReminderSource;

fn now_ms() -> i64 {
    SystemClock::new().wall_ms()
}

fn aborted(abort_signal: Option<&CancelToken>) -> Result<(), RuntimeError> {
    throw_if_turn_aborted(abort_signal).map_err(|error| RuntimeError::from(*error))
}

/// The answer of the rewind command's action (the original's nested conditional).
fn rewind_command_response(
    runtime: &AgentRuntime,
    command: &ParsedRewindCommand,
    turn_trace_context: &TraceContext,
    abort_signal: Option<&CancelToken>,
    events: &mut Vec<SessionEvent>,
) -> Result<String, RuntimeError> {
    match command {
        ParsedRewindCommand::Status => format_rewind_status(runtime),
        ParsedRewindCommand::Fork {
            target_checkpoint_id,
        } => Ok(
            crate::runtime::methods::workspace_checkpoints::fork_workspace_from_checkpoint(
                runtime,
                Some(
                    crate::runtime::internal_turn_methods::ForkWorkspaceFromCheckpointOptions {
                        abort_signal: abort_signal.cloned(),
                        target_checkpoint_id: target_checkpoint_id.clone(),
                        trace_context: Some(turn_trace_context.clone()),
                        ..Default::default()
                    },
                ),
            )?
            .response,
        ),
        ParsedRewindCommand::Message {
            scope,
            target_message_id,
        }
        | ParsedRewindCommand::CascadeMessage {
            scope,
            target_message_id,
        } => {
            let options = crate::runtime::internal_turn_methods::RewindToMessageOptions {
                abort_signal,
                events,
                scope: *scope,
                target_message_id: target_message_id.clone(),
                trace_context: turn_trace_context.clone(),
            };
            let result = if matches!(command, ParsedRewindCommand::Message { .. }) {
                crate::runtime::methods::rewind_message::rewind_to_message(runtime, options)?
            } else {
                crate::runtime::methods::rewind_message::rewind_cascade_to_message(
                    runtime, options,
                )?
            };
            Ok(match result {
                crate::runtime::internal_turn_methods::RewindResult::Conversation(result) => {
                    result.response
                }
                crate::runtime::internal_turn_methods::RewindResult::Workspace(result) => {
                    result.response
                }
            })
        }
        ParsedRewindCommand::Apply {
            target_checkpoint_id,
        } => Ok(rewind_workspace_to_checkpoint(
            runtime,
            RewindWorkspaceToCheckpointOptions {
                abort_signal,
                events,
                target_checkpoint_id: target_checkpoint_id.clone(),
                trace_context: turn_trace_context.clone(),
            },
        )?
        .response),
    }
}

/// `executeRewindCommand(input, command, turnId, turnTraceContext, abortSignal?, inputId?)`.
pub fn execute_rewind_command(
    runtime: &AgentRuntime,
    input: &str,
    command: &ParsedRewindCommand,
    turn_id: &TurnId,
    turn_trace_context: &TraceContext,
    abort_signal: Option<&CancelToken>,
    input_id: Option<&str>,
) -> Result<TurnResult, RuntimeError> {
    let mut events: Vec<SessionEvent> = Vec::new();
    let started_at = now_ms();
    let active_turn = begin_active_turn(
        runtime,
        turn_id,
        turn_trace_context,
        ActiveTurnKind::Rewind,
        false,
        None,
    )?;

    let result = (|| -> Result<TurnResult, RuntimeError> {
        let logger = runtime.lock().logger.clone();
        if let Some(logger) = &logger {
            logger.info(
                "Rewind command started",
                Some(&trace_log_context(
                    turn_trace_context,
                    json!({
                        "event": "rewind.started",
                        "inputLength": input.encode_utf16().count(),
                        "module": "core.runtime",
                        "status": "started",
                    }),
                )),
            );
        }

        ensure_session_persisted(runtime, input, turn_trace_context)?;

        let turn_number = runtime.lock().turn_number;
        let mut started_payload = Map::new();
        started_payload.insert("turnNumber".into(), json!(turn_number));
        started_payload.insert("input".into(), json!(input));
        if let Some(input_id) = input_id {
            started_payload.insert("inputId".into(), json!(input_id));
        }
        let turn_started_event = create_event(
            runtime,
            SessionEventType::TurnStarted,
            Value::Object(started_payload),
            turn_trace_context,
        );
        append_event(runtime, turn_started_event.clone(), turn_trace_context)?;
        events.push(turn_started_event);

        let body = (|| -> Result<TurnResult, RuntimeError> {
            aborted(abort_signal)?;
            let response = rewind_command_response(
                runtime,
                command,
                turn_trace_context,
                abort_signal,
                &mut events,
            )?;
            aborted(abort_signal)?;

            let turn_usage = create_model_usage_summary_from_events(&events);
            let cache_stats = runtime.lock().message_history.get_cache_stats();
            let mut complete_payload = Map::new();
            complete_payload.insert("response".into(), json!(response));
            complete_payload.insert("tokenCount".into(), json!(0));
            if let Some(turn_usage) = &turn_usage {
                complete_payload.insert("usage".into(), json!(turn_usage));
            }
            complete_payload.insert("toolCallCount".into(), json!(0));
            complete_payload.insert("duration".into(), json!(now_ms() - started_at));
            complete_payload.insert("resultType".into(), json!("success"));
            complete_payload.insert("cacheStats".into(), json!(cache_stats));
            if let Some(input_id) = input_id {
                complete_payload.insert("inputId".into(), json!(input_id));
            }
            let complete_event = create_event(
                runtime,
                SessionEventType::TurnComplete,
                Value::Object(complete_payload),
                turn_trace_context,
            );
            append_event(runtime, complete_event.clone(), turn_trace_context)?;
            events.push(complete_event);
            record_turn_usage_fact(
                runtime,
                RecordTurnUsageFactInput {
                    completed_at: now_ms(),
                    error: None,
                    events: &events,
                    started_at,
                    status: TurnUsageFactStatus::Completed,
                    trace_context: turn_trace_context.clone(),
                    turn_id: turn_id.clone(),
                    user_message_id: None,
                },
            )?;

            runtime.lock().turn_number += 1;
            let projection = rebuild_projection(runtime)?;
            if let Some(logger) = &logger {
                logger.info(
                    "Rewind command completed",
                    Some(&trace_log_context(
                        turn_trace_context,
                        json!({
                            "durationMs": now_ms() - started_at,
                            "event": "rewind.completed",
                            "module": "core.runtime",
                            "status": "completed",
                        }),
                    )),
                );
            }

            Ok(TurnResult {
                response,
                turn_id: turn_id.clone(),
                trace_id: turn_trace_context.trace_id.clone(),
                usage: turn_usage,
                events: events.clone(),
                projection,
            })
        })();

        match body {
            Ok(result) => Ok(result),
            Err(error) => {
                let core_error = create_turn_failure_error(&error, abort_signal, "Rewind failed");
                append_turn_outcome_event(
                    runtime,
                    AppendTurnOutcomeEventParams {
                        core_error: &core_error,
                        events: &mut events,
                        duration_ms: now_ms() - started_at,
                        turn_phase: "rewind",
                        input_id,
                        highspeed_card_id: None,
                        highspeed_fallback_unavailable: None,
                        trace_context: turn_trace_context,
                        fallback_message: "Rewind failed",
                        log_event: "rewind.failed",
                        log_label: "Rewind",
                        preserve_queue_auto_drain_on_cancel: None,
                        background_subagent_result_consumed: None,
                        workflow_result_consumed: None,
                        history_round_count: None,
                    },
                )?;
                let status = if core_error.type_ == CoreErrorType::TurnCancelled {
                    TurnUsageFactStatus::Cancelled
                } else {
                    TurnUsageFactStatus::Error
                };
                let thrown = RuntimeError::from(core_error);
                record_turn_usage_fact(
                    runtime,
                    RecordTurnUsageFactInput {
                        completed_at: now_ms(),
                        error: Some(thrown.clone()),
                        events: &events,
                        started_at,
                        status,
                        trace_context: turn_trace_context.clone(),
                        turn_id: turn_id.clone(),
                        user_message_id: None,
                    },
                )?;

                Err(thrown)
            }
        }
    })();
    finish_active_turn(runtime, Some(&active_turn));
    result
}

/// `formatRewindStatus()`.
pub fn format_rewind_status(runtime: &AgentRuntime) -> Result<String, RuntimeError> {
    let projection = rebuild_projection(runtime)?;
    let Some(checkpoint) = projection.last_checkpoint else {
        return Ok("No workspace checkpoint is available yet.".to_string());
    };

    let file_text = match checkpoint.file_count {
        None => "unknown files".to_string(),
        Some(count) => format!("{count} file{}", if count == 1 { "" } else { "s" }),
    };
    let compact_text = if checkpoint.covered_by_compact == Some(true) {
        format!(
            ", covered by compact {}",
            checkpoint
                .compact_boundary_id
                .as_deref()
                .unwrap_or("boundary")
        )
    } else {
        String::new()
    };
    Ok(format!(
        "Latest checkpoint: {} ({file_text}{compact_text}). Run /rewind latest to restore workspace files from it.",
        checkpoint.checkpoint_id
    ))
}

/// `rewindWorkspaceToCheckpoint(options)`.
pub fn rewind_workspace_to_checkpoint(
    runtime: &AgentRuntime,
    options: RewindWorkspaceToCheckpointOptions<'_>,
) -> Result<WorkspaceRewindResult, RuntimeError> {
    let RewindWorkspaceToCheckpointOptions {
        abort_signal,
        events,
        target_checkpoint_id,
        trace_context,
    } = options;
    let rewind_id = format!("rewind_{}", zc_libs::ids::uuid_v4());
    let (event_store, session_id) = {
        let internal = runtime.lock();
        (internal.event_store.clone(), internal.session_id.clone())
    };
    let session_events = event_store.get_events(&session_id)?;
    let Some(checkpoint) =
        select_checkpoint_for_rewind(&session_events, target_checkpoint_id.as_deref())?
    else {
        let reason = if target_checkpoint_id
            .as_deref()
            .is_some_and(|id| !id.is_empty())
        {
            "target_checkpoint_not_found"
        } else {
            "no_checkpoint_available"
        };
        return finish_unavailable_rewind(
            runtime,
            FinishUnavailableRewindOptions {
                checkpoint: None,
                evaluation: None,
                events,
                reason: reason.to_string(),
                rewind_id,
                scope: None,
                target_checkpoint_id,
                target_message_id: None,
                trace_context,
            },
        );
    };

    let (artifact_store, file_system_port, logger) = {
        let internal = runtime.lock();
        (
            internal.artifact_store.clone(),
            internal.file_system_port.clone(),
            internal.logger.clone(),
        )
    };
    let Some(artifact_store) = artifact_store.filter(|_| file_system_port.is_some()) else {
        let reason = if runtime.lock().artifact_store.is_none() {
            "artifact_store_not_configured"
        } else {
            "file_system_port_not_configured"
        };
        return finish_unavailable_rewind(
            runtime,
            FinishUnavailableRewindOptions {
                target_checkpoint_id: Some(checkpoint.checkpoint_id.clone()),
                checkpoint: Some(checkpoint),
                evaluation: None,
                events,
                reason: reason.to_string(),
                rewind_id,
                scope: None,
                target_message_id: None,
                trace_context,
            },
        );
    };

    let items = build_rewind_evaluation_items(&session_events)?;
    let target_message_id = checkpoint
        .target_message_id
        .clone()
        .unwrap_or_else(|| checkpoint.message_id.clone());
    let evaluation = evaluate_rewind_target(&EvaluateRewindTargetInput {
        checkpoint_available: Some(true),
        get_id: None,
        is_boundary: None,
        items: &items,
        scope: RewindScope::Workspace,
        target_message_id: target_message_id.as_str(),
    })
    .map_err(contracts_error)?;

    if evaluation.strategy != RewindStrategy::ActiveChain
        && evaluation.strategy != RewindStrategy::FileOnly
    {
        return finish_unavailable_rewind(
            runtime,
            FinishUnavailableRewindOptions {
                target_checkpoint_id: Some(checkpoint.checkpoint_id.clone()),
                checkpoint: Some(checkpoint),
                reason: evaluation.reason.clone(),
                evaluation: Some(evaluation),
                events,
                rewind_id,
                scope: None,
                target_message_id: None,
                trace_context,
            },
        );
    }

    let read = (|| -> Result<WorkspaceCheckpointArtifact, RuntimeError> {
        aborted(abort_signal)?;
        let never = CancelToken::new();
        let read = artifact_store.read_tool_result_artifact(
            &ToolArtifactReadRequest {
                uri: checkpoint.snapshot_ref.clone(),
                trace: Some(trace_context.clone()),
            },
            abort_signal.unwrap_or(&never),
        )?;
        let value: Value = serde_json::from_str(&read.content)
            .map_err(|error| RuntimeError::named("SyntaxError", error.to_string()))?;
        parse_workspace_checkpoint_artifact(&value).map_err(contracts_error)
    })();
    let artifact = match read {
        Ok(artifact) => artifact,
        Err(error) => {
            if is_turn_cancellation_error(&error, abort_signal) {
                return Err(RuntimeError::from(create_turn_cancelled_error(&error)));
            }
            if let Some(logger) = &logger {
                logger.warn(
                    "Workspace rewind checkpoint read failed",
                    Some(&trace_log_context(
                        &trace_context,
                        json!({
                            "errorMessage": error.message(),
                            "event": "rewind.snapshot.read.failed",
                            "module": "core.runtime",
                            "snapshotRef": checkpoint.snapshot_ref,
                            "status": "failed",
                        }),
                    )),
                );
            }
            return finish_unavailable_rewind(
                runtime,
                FinishUnavailableRewindOptions {
                    target_checkpoint_id: Some(checkpoint.checkpoint_id.clone()),
                    checkpoint: Some(checkpoint),
                    evaluation: Some(evaluation),
                    events,
                    reason: "checkpoint_snapshot_unavailable".to_string(),
                    rewind_id,
                    scope: None,
                    target_message_id: None,
                    trace_context,
                },
            );
        }
    };

    let restored_files =
        restore_workspace_checkpoint_artifact(runtime, &artifact, &trace_context, abort_signal)?;
    let created_message_id = create_message_id(None);
    let notice_body =
        format_workspace_rewind_notice_body(&checkpoint, &evaluation, &restored_files, &rewind_id);
    persist_synthetic_user_notice(runtime, &created_message_id, &notice_body, &trace_context)?;
    runtime
        .lock()
        .message_history
        .add_attachment(SystemReminderSource::RewindNotice, notice_body);

    let mut payload = Map::new();
    payload.insert("rewindId".into(), json!(rewind_id));
    payload.insert("scope".into(), json!(RewindScope::Workspace));
    payload.insert("strategy".into(), json!(evaluation.strategy));
    payload.insert("targetMessageId".into(), json!(target_message_id));
    payload.insert("targetCheckpointId".into(), json!(checkpoint.checkpoint_id));
    if let Some(compact_boundary_id) = &evaluation.compact_boundary_id {
        payload.insert("compactBoundaryId".into(), json!(compact_boundary_id));
    }
    payload.insert("restoredSnapshotRef".into(), json!(checkpoint.snapshot_ref));
    payload.insert("createdMessageId".into(), json!(created_message_id));
    payload.insert("reason".into(), json!(evaluation.reason));
    let event = create_event(
        runtime,
        SessionEventType::RewindTriggered,
        Value::Object(payload),
        &trace_context,
    );
    append_event(runtime, event.clone(), &trace_context)?;
    events.push(event);

    let file_text = format!(
        "{} file{}",
        restored_files.len(),
        if restored_files.len() == 1 { "" } else { "s" }
    );
    let strategy_text = if evaluation.strategy == RewindStrategy::FileOnly {
        " Workspace files were restored; conversation history stayed at the compacted context."
    } else {
        ""
    };

    Ok(WorkspaceRewindResult {
        response: format!(
            "Rewound workspace to checkpoint {}: restored {file_text}.{strategy_text}",
            checkpoint.checkpoint_id
        ),
        strategy: evaluation.strategy,
        checkpoint: Some(checkpoint),
        evaluation: Some(evaluation),
        restored_files,
        rewind_id,
    })
}

/// `finishUnavailableRewind(options)`.
pub fn finish_unavailable_rewind(
    runtime: &AgentRuntime,
    options: FinishUnavailableRewindOptions<'_>,
) -> Result<WorkspaceRewindResult, RuntimeError> {
    let FinishUnavailableRewindOptions {
        checkpoint,
        evaluation,
        events,
        reason,
        rewind_id,
        scope,
        target_checkpoint_id,
        target_message_id,
        trace_context,
    } = options;
    let strategy = evaluation
        .as_ref()
        .map(|evaluation| evaluation.strategy)
        .unwrap_or(RewindStrategy::Unavailable);
    let event_target_message_id = target_message_id.clone().or_else(|| {
        checkpoint.as_ref().map(|checkpoint| {
            checkpoint
                .target_message_id
                .clone()
                .unwrap_or_else(|| checkpoint.message_id.clone())
        })
    });

    let mut payload = Map::new();
    payload.insert("rewindId".into(), json!(rewind_id));
    payload.insert(
        "scope".into(),
        json!(scope.unwrap_or(RewindScope::Workspace)),
    );
    payload.insert("strategy".into(), json!(strategy));
    if let Some(target_message_id) = &event_target_message_id {
        payload.insert("targetMessageId".into(), json!(target_message_id));
    }
    if let Some(target_checkpoint_id) = &target_checkpoint_id {
        payload.insert("targetCheckpointId".into(), json!(target_checkpoint_id));
    }
    if let Some(compact_boundary_id) = evaluation
        .as_ref()
        .and_then(|evaluation| evaluation.compact_boundary_id.as_ref())
    {
        payload.insert("compactBoundaryId".into(), json!(compact_boundary_id));
    }
    payload.insert("reason".into(), json!(reason));
    let event = create_event(
        runtime,
        SessionEventType::RewindTriggered,
        Value::Object(payload),
        &trace_context,
    );
    append_event(runtime, event.clone(), &trace_context)?;
    events.push(event);

    Ok(WorkspaceRewindResult {
        checkpoint,
        evaluation,
        restored_files: Vec::new(),
        response: format_unavailable_rewind_response(
            &reason,
            target_checkpoint_id.as_deref(),
            target_message_id.as_deref(),
        ),
        rewind_id,
        strategy,
    })
}
