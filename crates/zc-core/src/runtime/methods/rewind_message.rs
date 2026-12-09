//! Port of `apps/zcode-cli/packages/core/src/runtime/methods/rewind-message.ts` (740 lines), in
//! the original's order: the message rewind primitive and its cascade wrapper share the
//! conversation and workspace semantics of `/rewind`.
//!
//! The workspace half compiles. The conversation half (`rewindToMessage`,
//! `rewindCascadeToMessage`, the conversation plan and its application) is written whole and
//! stays in `mod unverified` (see its header for what it waits on).

use serde_json::{Map, Value, json};
use zc_contracts::events::session_events::{SessionEvent, SessionEventType};
use zc_contracts::interfaces::session_store_port::{MessageInfo, MessageWithParts};
use zc_contracts::interfaces::shared::{MessageId, create_message_id};
use zc_contracts::interfaces::tool_artifact_store_port::ToolArtifactReadRequest;
use zc_contracts::rewind::index::{
    CheckpointCreatedPayload, EvaluateRewindTargetInput, RewindScope, RewindStrategy,
    WorkspaceCheckpointArtifact, evaluate_rewind_target, parse_workspace_checkpoint_artifact,
};
use zc_contracts::tracing::tracer::TraceContext;
use zc_rt::CancelToken;

use crate::agent::session_history_hydrator::{
    ActiveSessionMessagesOptions, active_session_messages,
};
use crate::runtime::agent_runtime::AgentRuntime;
use crate::runtime::deps::trace_log_context;
use crate::runtime::helpers::rewind::rewind_on_runtime::{
    active_suffix_message_ids_for_rewind, build_message_rewind_evaluation_items, contracts_error,
    format_workspace_rewind_notice_body, select_checkpoint_for_message,
    select_checkpoints_for_messages,
};
use crate::runtime::helpers::turn_errors::{
    create_turn_cancelled_error, is_turn_cancellation_error, throw_if_turn_aborted,
};
use crate::runtime::internal_turn_methods::{
    FinishUnavailableRewindOptions, RewindToMessageOptions, RewindWorkspaceToCheckpointOptions,
};
use crate::runtime::methods::events::{append_event, create_event};
use crate::runtime::methods::message_persistence::persist_synthetic_user_notice;
use crate::runtime::methods::rewind::{finish_unavailable_rewind, rewind_workspace_to_checkpoint};
use crate::runtime::methods::workspace_checkpoints::restore_workspace_checkpoint_artifact;
use crate::runtime::types::{RuntimeError, WorkspaceRewindResult};
use crate::system_reminder::source::SystemReminderSource;

fn aborted(abort_signal: Option<&CancelToken>) -> Result<(), RuntimeError> {
    throw_if_turn_aborted(abort_signal).map_err(|error| RuntimeError::from(*error))
}

fn new_rewind_id() -> String {
    format!("rewind_{}", zc_libs::ids::uuid_v4())
}

/// `rewindWorkspaceToMessage(options)`.
pub fn rewind_workspace_to_message(
    runtime: &AgentRuntime,
    options: RewindToMessageOptions<'_>,
) -> Result<WorkspaceRewindResult, RuntimeError> {
    let RewindToMessageOptions {
        abort_signal,
        events,
        scope,
        target_message_id,
        trace_context,
    } = options;
    let (event_store, session_id) = {
        let internal = runtime.lock();
        (internal.event_store.clone(), internal.session_id.clone())
    };
    let session_events = event_store.get_events(&session_id)?;
    let Some(checkpoint) = select_checkpoint_for_message(&session_events, &target_message_id)?
    else {
        return finish_unavailable_rewind(
            runtime,
            FinishUnavailableRewindOptions {
                checkpoint: None,
                evaluation: None,
                events,
                reason: "target_checkpoint_not_found".to_string(),
                rewind_id: new_rewind_id(),
                scope: Some(scope),
                target_checkpoint_id: None,
                target_message_id: Some(target_message_id),
                trace_context,
            },
        );
    };

    rewind_workspace_to_checkpoint(
        runtime,
        RewindWorkspaceToCheckpointOptions {
            abort_signal,
            events,
            target_checkpoint_id: Some(checkpoint.checkpoint_id),
            trace_context,
        },
    )
}

/// `rewindWorkspaceCascadeToMessage(options)` (module-private in the original; `pub` here
/// while its caller `rewind_cascade_to_message` is wrapped, so that it is not dead code).
pub fn rewind_workspace_cascade_to_message(
    runtime: &AgentRuntime,
    options: RewindToMessageOptions<'_>,
) -> Result<WorkspaceRewindResult, RuntimeError> {
    let RewindToMessageOptions {
        abort_signal,
        events,
        scope,
        target_message_id,
        trace_context,
    } = options;
    let (event_store, session_id) = {
        let internal = runtime.lock();
        (internal.event_store.clone(), internal.session_id.clone())
    };
    let session_events = event_store.get_events(&session_id)?;
    let active_messages = read_active_messages_for_workspace_rewind(runtime)?;
    let suffix_message_ids =
        active_suffix_message_ids_for_rewind(&active_messages, &target_message_id);
    let targets = if suffix_message_ids.is_empty() {
        vec![target_message_id.clone()]
    } else {
        suffix_message_ids
    };
    let mut checkpoints = select_checkpoints_for_messages(&session_events, &targets)?;
    if checkpoints.is_empty() {
        return finish_unavailable_rewind(
            runtime,
            FinishUnavailableRewindOptions {
                checkpoint: None,
                evaluation: None,
                events,
                reason: "target_checkpoint_not_found".to_string(),
                rewind_id: new_rewind_id(),
                scope: Some(scope),
                target_checkpoint_id: None,
                target_message_id: Some(target_message_id),
                trace_context,
            },
        );
    }

    if checkpoints.len() == 1 {
        let checkpoint = checkpoints.remove(0);
        return rewind_workspace_to_checkpoint(
            runtime,
            RewindWorkspaceToCheckpointOptions {
                abort_signal,
                events,
                target_checkpoint_id: Some(checkpoint.checkpoint_id),
                trace_context,
            },
        );
    }

    rewind_workspace_to_checkpoints(
        runtime,
        RewindWorkspaceToCheckpointsOptions {
            abort_signal,
            checkpoints,
            events,
            target_message_id,
            trace_context,
        },
    )
}

/// `readActiveMessagesForWorkspaceRewind()`.
fn read_active_messages_for_workspace_rewind(
    runtime: &AgentRuntime,
) -> Result<Vec<MessageWithParts>, RuntimeError> {
    let (session_store, session_id) = {
        let internal = runtime.lock();
        (internal.session_store.clone(), internal.session_id.clone())
    };
    let Some(session_store) = session_store else {
        return Ok(Vec::new());
    };

    let session = session_store.get_session(&session_id)?;
    let persisted_messages = session_store.messages(&session_id)?;
    let revert = session.and_then(|session| session.revert);
    Ok(active_session_messages(
        &persisted_messages,
        &ActiveSessionMessagesOptions {
            branch_cut_after_message_id: revert
                .as_ref()
                .and_then(|revert| revert.branch_cut_after_message_id.clone()),
            include_compact_preserved_segment: None,
            rewind_created_message_id: revert
                .as_ref()
                .and_then(|revert| revert.created_message_id.clone()),
            rewind_kept_message_ids: revert
                .as_ref()
                .and_then(|revert| revert.kept_message_ids.clone()),
            rewind_target_message_id: revert
                .as_ref()
                .and_then(|revert| revert.target_message_id.clone()),
        },
    ))
}

/// The `options` of [`rewind_workspace_to_checkpoints`].
struct RewindWorkspaceToCheckpointsOptions<'a> {
    abort_signal: Option<&'a CancelToken>,
    checkpoints: Vec<CheckpointCreatedPayload>,
    events: &'a mut Vec<SessionEvent>,
    target_message_id: MessageId,
    trace_context: TraceContext,
}

/// `rewindWorkspaceToCheckpoints(options)`.
fn rewind_workspace_to_checkpoints(
    runtime: &AgentRuntime,
    options: RewindWorkspaceToCheckpointsOptions<'_>,
) -> Result<WorkspaceRewindResult, RuntimeError> {
    let RewindWorkspaceToCheckpointsOptions {
        abort_signal,
        checkpoints,
        events,
        target_message_id,
        trace_context,
    } = options;
    let baseline_checkpoint = checkpoints[0].clone();
    let latest_checkpoint = checkpoints[checkpoints.len() - 1].clone();
    let rewind_id = new_rewind_id();

    let (has_artifact_store, has_file_system_port, logger) = {
        let internal = runtime.lock();
        (
            internal.artifact_store.is_some(),
            internal.file_system_port.is_some(),
            internal.logger.clone(),
        )
    };
    if !has_artifact_store || !has_file_system_port {
        let reason = if !has_artifact_store {
            "artifact_store_not_configured"
        } else {
            "file_system_port_not_configured"
        };
        return finish_unavailable_rewind(
            runtime,
            FinishUnavailableRewindOptions {
                target_checkpoint_id: Some(latest_checkpoint.checkpoint_id.clone()),
                checkpoint: Some(latest_checkpoint),
                evaluation: None,
                events,
                reason: reason.to_string(),
                rewind_id,
                scope: None,
                target_message_id: Some(target_message_id),
                trace_context,
            },
        );
    }

    let items =
        build_message_rewind_evaluation_items(&read_active_messages_for_workspace_rewind(runtime)?);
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
                target_checkpoint_id: Some(latest_checkpoint.checkpoint_id.clone()),
                checkpoint: Some(latest_checkpoint),
                reason: evaluation.reason.clone(),
                evaluation: Some(evaluation),
                events,
                rewind_id,
                scope: None,
                target_message_id: Some(target_message_id),
                trace_context,
            },
        );
    }

    let mut artifacts: Vec<WorkspaceCheckpointArtifact> = Vec::new();
    for checkpoint in checkpoints.iter().rev() {
        aborted(abort_signal)?;
        match read_workspace_checkpoint_artifact(runtime, checkpoint, &trace_context, abort_signal)
        {
            Ok(artifact) => artifacts.push(artifact),
            Err(error) => {
                if is_turn_cancellation_error(&error, abort_signal) {
                    return Err(RuntimeError::from(create_turn_cancelled_error(&error)));
                }
                if let Some(logger) = &logger {
                    logger.warn(
                        "Workspace cascade rewind checkpoint read failed",
                        Some(&trace_log_context(
                            &trace_context,
                            json!({
                                "checkpointId": checkpoint.checkpoint_id,
                                "errorMessage": error.message(),
                                "event": "rewind.cascade.snapshot.read.failed",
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
                        checkpoint: Some(checkpoint.clone()),
                        evaluation: None,
                        events,
                        reason: "checkpoint_snapshot_unavailable".to_string(),
                        rewind_id,
                        scope: None,
                        target_message_id: Some(target_message_id),
                        trace_context,
                    },
                );
            }
        }
    }

    let mut restored_files = Vec::new();
    for artifact in &artifacts {
        aborted(abort_signal)?;
        // The cascade is the outer high-level interface of the screen's message-level undo. One
        // message-level undo may span several file-change checkpoints. Every artifact is read
        // first, then the files are written in reverse creation order, so that a foreseeable
        // failure (a missing or corrupt artifact) never happens after the workspace was half
        // rewound.
        restored_files.extend(restore_workspace_checkpoint_artifact(
            runtime,
            artifact,
            &trace_context,
            abort_signal,
        )?);
    }

    let created_message_id = create_message_id(None);
    let notice_body = format!(
        "{}\nrestoredCheckpoints: {}",
        format_workspace_rewind_notice_body(
            &baseline_checkpoint,
            &evaluation,
            &restored_files,
            &rewind_id
        ),
        checkpoints.len()
    );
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
    payload.insert(
        "targetCheckpointId".into(),
        json!(baseline_checkpoint.checkpoint_id),
    );
    if let Some(compact_boundary_id) = &evaluation.compact_boundary_id {
        payload.insert("compactBoundaryId".into(), json!(compact_boundary_id));
    }
    payload.insert(
        "restoredSnapshotRef".into(),
        json!(baseline_checkpoint.snapshot_ref),
    );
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

    let plural = |count: usize| if count == 1 { "" } else { "s" };
    let file_text = format!(
        "{} file{}",
        restored_files.len(),
        plural(restored_files.len())
    );
    let checkpoint_text = format!(
        "{} checkpoint{}",
        checkpoints.len(),
        plural(checkpoints.len())
    );
    let strategy_text = if evaluation.strategy == RewindStrategy::FileOnly {
        " Workspace files were restored; conversation history stayed at the compacted context."
    } else {
        ""
    };

    Ok(WorkspaceRewindResult {
        response: format!(
            "Rewound workspace through {checkpoint_text} to checkpoint {}: restored {file_text}.{strategy_text}",
            baseline_checkpoint.checkpoint_id
        ),
        strategy: evaluation.strategy,
        checkpoint: Some(baseline_checkpoint),
        evaluation: Some(evaluation),
        restored_files,
        rewind_id,
    })
}

/// `readWorkspaceCheckpointArtifact(options)`.
fn read_workspace_checkpoint_artifact(
    runtime: &AgentRuntime,
    checkpoint: &CheckpointCreatedPayload,
    trace_context: &TraceContext,
    abort_signal: Option<&CancelToken>,
) -> Result<WorkspaceCheckpointArtifact, RuntimeError> {
    let artifact_store = runtime
        .lock()
        .artifact_store
        .clone()
        .expect("the caller checked that the artifact store is configured");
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
}

/// `isRewindableUserPrompt(message)` (`pub` for the same reason).
pub fn is_rewindable_user_prompt(message: &MessageWithParts) -> bool {
    matches!(&message.info, MessageInfo::User(info) if info.summary.is_none())
}

pub use conversation::*;

/// The conversation half of the original file.
mod conversation {
    use super::*;
    use crate::agent::read_file_state_hydrator::HistoricalToolPart;
    use crate::agent::session_history_hydrator::{
        HydrateMessageHistoryFromSessionInput, hydrate_message_history_from_session,
    };
    use crate::runtime::deps::hydrate_read_file_state_from_session;
    use crate::runtime::helpers::conversation::{
        GetLatestActiveSessionMessageIdOptions, get_latest_active_session_message_id,
    };
    use crate::runtime::helpers::rewind::rewind_on_runtime::format_unavailable_rewind_response;
    use crate::runtime::internal_turn_methods::{RewindConversationToMessageOptions, RewindResult};
    use crate::runtime::methods::background::stop_background_task;
    use crate::runtime::methods::background_stop_types::{
        RuntimeBackgroundStopOptions, RuntimeBackgroundStopResult,
    };
    use crate::runtime::methods::context_refresh::{
        RebuildContextPrefixOptions, rebuild_context_prefix,
    };
    use crate::runtime::methods::resume::read_session_target_for_context;
    use crate::runtime::methods::turn_model_step_usage::main_turn_cache_hit_aggregate_from_messages;
    use crate::runtime::types::ConversationRewindResult;
    use zc_contracts::interfaces::session_store_port::{
        ConversationRewindKind, SessionRevert, SessionRevertScope,
    };
    use zc_contracts::interfaces::session_store_port::{MessagePart, ToolState};
    use zc_contracts::interfaces::subagent_port::SubagentTaskStatus;
    use zc_contracts::rewind::index::{
        ActiveConversationBranchOptions, RewindTargetEvaluation, select_active_conversation_branch,
    };

    fn rewind_options<'a>(
        abort_signal: Option<&'a CancelToken>,
        events: &'a mut Vec<SessionEvent>,
        scope: RewindScope,
        target_message_id: &MessageId,
        trace_context: &TraceContext,
    ) -> RewindToMessageOptions<'a> {
        RewindToMessageOptions {
            abort_signal,
            events,
            scope,
            target_message_id: target_message_id.clone(),
            trace_context: trace_context.clone(),
        }
    }

    fn joined(
        workspace: &WorkspaceRewindResult,
        mut conversation: ConversationRewindResult,
    ) -> RewindResult {
        conversation.response = format!("{}\n{}", workspace.response, conversation.response);
        RewindResult::Conversation(Box::new(conversation))
    }

    /// `rewindToMessage(options)`.
    pub fn rewind_to_message(
        runtime: &AgentRuntime,
        options: RewindToMessageOptions<'_>,
    ) -> Result<RewindResult, RuntimeError> {
        let RewindToMessageOptions {
            abort_signal,
            events,
            scope,
            target_message_id,
            trace_context,
        } = options;
        if scope == RewindScope::Workspace {
            return Ok(RewindResult::Workspace(Box::new(
                rewind_workspace_to_message(
                    runtime,
                    rewind_options(
                        abort_signal,
                        events,
                        scope,
                        &target_message_id,
                        &trace_context,
                    ),
                )?,
            )));
        }

        if scope == RewindScope::Both {
            let workspace = rewind_workspace_to_message(
                runtime,
                rewind_options(
                    abort_signal,
                    events,
                    scope,
                    &target_message_id,
                    &trace_context,
                ),
            )?;
            if workspace.strategy != RewindStrategy::ActiveChain {
                return Ok(RewindResult::Workspace(Box::new(workspace)));
            }
            let conversation = rewind_conversation_to_message(
                runtime,
                RewindConversationToMessageOptions {
                    abort_signal,
                    events,
                    target_message_id,
                    trace_context,
                },
                Some(scope),
            )?;
            return Ok(joined(&workspace, conversation));
        }

        Ok(RewindResult::Conversation(Box::new(
            rewind_conversation_to_message(
                runtime,
                RewindConversationToMessageOptions {
                    abort_signal,
                    events,
                    target_message_id,
                    trace_context,
                },
                Some(scope),
            )?,
        )))
    }

    /// `rewindCascadeToMessage(options)`.
    pub fn rewind_cascade_to_message(
        runtime: &AgentRuntime,
        options: RewindToMessageOptions<'_>,
    ) -> Result<RewindResult, RuntimeError> {
        let RewindToMessageOptions {
            abort_signal,
            events,
            scope,
            target_message_id,
            trace_context,
        } = options;
        if scope == RewindScope::Workspace {
            return Ok(RewindResult::Workspace(Box::new(
                rewind_workspace_cascade_to_message(
                    runtime,
                    rewind_options(
                        abort_signal,
                        events,
                        scope,
                        &target_message_id,
                        &trace_context,
                    ),
                )?,
            )));
        }

        if scope == RewindScope::Both {
            let conversation_plan =
                build_conversation_rewind_plan(runtime, &target_message_id, None)?;
            let available = match conversation_plan {
                ConversationRewindPlan::Unavailable {
                    evaluation,
                    reason,
                    rewind_id,
                } => {
                    return Ok(RewindResult::Conversation(Box::new(
                        finish_unavailable_conversation_rewind(
                            evaluation,
                            &reason,
                            rewind_id,
                            &target_message_id,
                        ),
                    )));
                }
                ConversationRewindPlan::Available(plan) => plan,
            };

            let workspace = rewind_workspace_cascade_to_message(
                runtime,
                rewind_options(
                    abort_signal,
                    events,
                    scope,
                    &target_message_id,
                    &trace_context,
                ),
            )?;
            if workspace.strategy != RewindStrategy::ActiveChain {
                return Ok(RewindResult::Workspace(Box::new(workspace)));
            }
            let conversation = apply_conversation_rewind_plan(
                runtime,
                abort_signal,
                events,
                *available,
                &target_message_id,
                &trace_context,
            )?;
            return Ok(joined(&workspace, conversation));
        }

        Ok(RewindResult::Conversation(Box::new(
            rewind_conversation_to_message(
                runtime,
                RewindConversationToMessageOptions {
                    abort_signal,
                    events,
                    target_message_id,
                    trace_context,
                },
                Some(scope),
            )?,
        )))
    }

    /// `ConversationRewindPlan`, `kind: "available"`. The evaluation is optional on the
    /// outer result, but an available plan has passed the active-chain check, so the event it
    /// later writes must carry one.
    struct AvailableConversationRewindPlan {
        evaluation: RewindTargetEvaluation,
        branch_cut_after_message_id: MessageId,
        branch_generation: i64,
        kept_messages: Vec<MessageWithParts>,
        persisted_messages: Vec<MessageWithParts>,
        removed_turn_ids: Vec<String>,
        rewind_id: String,
    }

    /// `ConversationRewindPlan`.
    enum ConversationRewindPlan {
        Available(Box<AvailableConversationRewindPlan>),
        Unavailable {
            evaluation: Option<Box<RewindTargetEvaluation>>,
            reason: String,
            rewind_id: String,
        },
    }

    /// `rewindConversationToMessage(options)`; `scope` is the optional `options.scope` of the
    /// original (the trait's options type has no field for it; `None` from outside).
    pub fn rewind_conversation_to_message(
        runtime: &AgentRuntime,
        options: RewindConversationToMessageOptions<'_>,
        scope: Option<RewindScope>,
    ) -> Result<ConversationRewindResult, RuntimeError> {
        let RewindConversationToMessageOptions {
            abort_signal,
            events,
            target_message_id,
            trace_context,
        } = options;
        // Only the pure conversation scope remaps an assistant anchor (the v4 edit/retry path);
        // the explicit both/cascade flows keep the strict target check.
        let remap_assistant_anchor = matches!(scope, None | Some(RewindScope::Conversation));
        match build_conversation_rewind_plan(
            runtime,
            &target_message_id,
            Some(remap_assistant_anchor),
        )? {
            ConversationRewindPlan::Unavailable {
                evaluation,
                reason,
                rewind_id,
            } => Ok(finish_unavailable_conversation_rewind(
                evaluation,
                &reason,
                rewind_id,
                &target_message_id,
            )),
            ConversationRewindPlan::Available(plan) => apply_conversation_rewind_plan(
                runtime,
                abort_signal,
                events,
                *plan,
                &target_message_id,
                &trace_context,
            ),
        }
    }

    /// `buildConversationRewindPlan(options)`. `remap_assistant_anchor`: only the pure
    /// conversation scope (v4 editUserQuery/retryTurn's `/rewind conversation
    /// <assistantMessageId>`) turns it on; the explicit cascade/both flows of the TUI keep the
    /// strict user prompt check (precheck reject, the rewind range is never widened silently).
    fn build_conversation_rewind_plan(
        runtime: &AgentRuntime,
        target_message_id: &MessageId,
        remap_assistant_anchor: Option<bool>,
    ) -> Result<ConversationRewindPlan, RuntimeError> {
        let rewind_id = new_rewind_id();
        let (session_store, session_id) = {
            let internal = runtime.lock();
            (internal.session_store.clone(), internal.session_id.clone())
        };
        let Some(session_store) = session_store else {
            return Ok(ConversationRewindPlan::Unavailable {
                evaluation: None,
                reason: "conversation_rewind_requires_session_store".to_string(),
                rewind_id,
            });
        };

        let session = session_store.get_session(&session_id)?;
        let persisted_messages = session_store.messages(&session_id)?;
        let revert = session.and_then(|session| session.revert);
        // The rewind target may lie before the current compact boundary. Locating the edit
        // target applies only the append-only branch cut; the compact scope is for provider
        // history and must not hide the target early.
        let active_messages = select_active_conversation_branch(
            &persisted_messages,
            &|message: &MessageWithParts| message.info.id().as_str(),
            &ActiveConversationBranchOptions {
                branch_cut_after_message_id: revert
                    .as_ref()
                    .and_then(|r| r.branch_cut_after_message_id.clone()),
                rewind_created_message_id: revert
                    .as_ref()
                    .and_then(|r| r.created_message_id.clone()),
                rewind_kept_message_ids: revert.as_ref().and_then(|r| r.kept_message_ids.clone()),
                rewind_target_message_id: revert.as_ref().and_then(|r| r.target_message_id.clone()),
            },
        );
        let requested_index = active_messages
            .iter()
            .position(|message| message.info.id() == target_message_id);
        // v4 editUserQuery/retryTurn use the assistant messageId of the same turn as the rewind
        // anchor, because the user row has no stable messageId. The anchor is traced back to the
        // turn's user prompt, so that persisted messages and runtime history are both cut from
        // that prompt and an edit rerun or a cold resume does not bring the old branch back.
        let mut target_index = requested_index;
        if remap_assistant_anchor == Some(true)
            && let Some(requested) = requested_index
            && !is_rewindable_user_prompt(&active_messages[requested])
        {
            target_index = (0..requested)
                .rev()
                .find(|index| is_rewindable_user_prompt(&active_messages[*index]));
        }
        let effective_target_message_id = match target_index {
            Some(index) => active_messages[index].info.id().clone(),
            None => target_message_id.clone(),
        };
        let items = build_message_rewind_evaluation_items(&active_messages);
        let evaluation = evaluate_rewind_target(&EvaluateRewindTargetInput {
            checkpoint_available: None,
            get_id: None,
            is_boundary: None,
            items: &items,
            scope: RewindScope::Conversation,
            target_message_id: effective_target_message_id.as_str(),
        })
        .map_err(contracts_error)?;

        let Some(target_index) =
            target_index.filter(|_| evaluation.strategy == RewindStrategy::ActiveChain)
        else {
            let reason = match (target_index, requested_index) {
                (None, None) => "target_message_not_found".to_string(),
                (None, Some(_)) => "target_message_is_not_user_prompt".to_string(),
                (Some(_), _) => evaluation.reason.clone(),
            };
            return Ok(ConversationRewindPlan::Unavailable {
                evaluation: Some(Box::new(evaluation)),
                reason,
                rewind_id,
            });
        };

        if !is_rewindable_user_prompt(&active_messages[target_index]) {
            // Strict path (remapAssistantAnchor off): a target that is not a user prompt keeps
            // the precheck reject.
            return Ok(ConversationRewindPlan::Unavailable {
                evaluation: Some(Box::new(evaluation)),
                reason: "target_message_is_not_user_prompt".to_string(),
                rewind_id,
            });
        }

        Ok(ConversationRewindPlan::Available(Box::new(
            AvailableConversationRewindPlan {
                evaluation,
                branch_cut_after_message_id: persisted_messages
                    .last()
                    .expect("the target was found, so the transcript is not empty")
                    .info
                    .id()
                    .clone(),
                branch_generation: revert
                    .as_ref()
                    .and_then(|r| r.branch_generation)
                    .unwrap_or(0)
                    + 1,
                kept_messages: active_messages[..target_index].to_vec(),
                removed_turn_ids: active_messages[target_index..]
                    .iter()
                    .filter_map(|message| {
                        match &message.info {
                            MessageInfo::User(info) => info.anchor.as_ref(),
                            MessageInfo::Assistant(info) => info.anchor.as_ref(),
                        }
                        .and_then(|anchor| anchor.turn_id.as_ref())
                        .map(|turn_id| turn_id.to_string())
                    })
                    .collect(),
                persisted_messages,
                rewind_id,
            },
        )))
    }

    /// `applyConversationRewindPlan(options)`.
    fn apply_conversation_rewind_plan(
        runtime: &AgentRuntime,
        abort_signal: Option<&CancelToken>,
        events: &mut Vec<SessionEvent>,
        plan: AvailableConversationRewindPlan,
        target_message_id: &MessageId,
        trace_context: &TraceContext,
    ) -> Result<ConversationRewindResult, RuntimeError> {
        aborted(abort_signal)?;
        let AvailableConversationRewindPlan {
            branch_cut_after_message_id,
            branch_generation,
            evaluation,
            kept_messages,
            persisted_messages,
            removed_turn_ids,
            rewind_id,
        } = plan;
        cancel_removed_branch_background_tasks(runtime, &removed_turn_ids, trace_context)?;
        let kept_message_ids: Vec<MessageId> = kept_messages
            .iter()
            .map(|message| message.info.id().clone())
            .collect();
        let (session_store, session_id, registry, logger) = {
            let internal = runtime.lock();
            (
                internal
                    .session_store
                    .clone()
                    .expect("the plan checked the session store"),
                internal.session_id.clone(),
                internal.runtime_task_registry.clone(),
                internal.logger.clone(),
            )
        };
        session_store.set_revert(
            &session_id,
            &SessionRevert {
                // Saving only target/created cannot restore the old rewind prefix after
                // consecutive edits or a restart. keptMessageIDs holds the prefix the active
                // branch kept before this rewind, so the old branch does not resurface.
                kept_message_ids: Some(kept_message_ids.clone()),
                branch_cut_after_message_id: Some(branch_cut_after_message_id.clone()),
                branch_generation: Some(branch_generation),
                message_id: kept_message_ids
                    .last()
                    .cloned()
                    .unwrap_or_else(|| target_message_id.clone()),
                kind: Some(ConversationRewindKind::Value),
                scope: Some(SessionRevertScope::Conversation),
                target_message_id: Some(target_message_id.clone()),
                part_id: None,
                snapshot: None,
                diff: None,
                created_message_id: None,
            },
            None,
        )?;
        runtime.lock().branch_generation = branch_generation;
        registry.set_active_branch_generation(branch_generation);

        rebuild_conversation_derived_state(
            runtime,
            &branch_cut_after_message_id,
            &kept_message_ids,
            &persisted_messages,
            target_message_id,
            trace_context,
        )?;

        let mut payload = Map::new();
        payload.insert("rewindId".into(), json!(rewind_id));
        payload.insert("scope".into(), json!(RewindScope::Conversation));
        payload.insert("strategy".into(), json!(evaluation.strategy));
        payload.insert("targetMessageId".into(), json!(target_message_id));
        if let Some(compact_boundary_id) = &evaluation.compact_boundary_id {
            payload.insert("compactBoundaryId".into(), json!(compact_boundary_id));
        }
        payload.insert(
            "branchCutAfterMessageId".into(),
            json!(branch_cut_after_message_id),
        );
        payload.insert("branchGeneration".into(), json!(branch_generation));
        payload.insert("reason".into(), json!(evaluation.reason));
        let event = create_event(
            runtime,
            SessionEventType::RewindTriggered,
            Value::Object(payload),
            trace_context,
        );
        append_event(runtime, event.clone(), trace_context)?;
        events.push(event);

        if let Some(logger) = &logger {
            logger.info(
                "Conversation rewind applied",
                Some(&trace_log_context(
                    trace_context,
                    json!({
                        "event": "rewind.conversation.completed",
                        "keptMessageCount": kept_messages.len(),
                        "branchGeneration": branch_generation,
                        "module": "core.runtime",
                        "status": "completed",
                        "targetMessageId": target_message_id,
                    }),
                )),
            );
        }

        Ok(ConversationRewindResult {
            branch_generation: None,
            strategy: evaluation.strategy,
            evaluation: Some(evaluation),
            kept_message_count: kept_messages.len() as u64,
            response: format!("Rewound conversation to before message {target_message_id}."),
            rewind_id,
            target_message_id: target_message_id.clone(),
        })
    }

    /// `cancelRemovedBranchBackgroundTasks(options)`.
    fn cancel_removed_branch_background_tasks(
        runtime: &AgentRuntime,
        removed_turn_ids: &[String],
        trace_context: &TraceContext,
    ) -> Result<(), RuntimeError> {
        if removed_turn_ids.is_empty() {
            return Ok(());
        }
        let (registry, branch_generation) = {
            let internal = runtime.lock();
            (
                internal.runtime_task_registry.clone(),
                internal.branch_generation,
            )
        };
        let tasks: Vec<_> = registry
            .all()
            .into_iter()
            .map(|(_, task)| task)
            .filter(|task| {
                task.branch_generation == Some(branch_generation)
                    && task
                        .turn_id
                        .as_ref()
                        .is_some_and(|turn_id| removed_turn_ids.contains(turn_id))
                    && task.status == SubagentTaskStatus::Running
            })
            .collect();
        for task in tasks {
            let result = stop_background_task(
                runtime,
                &task.task_id,
                RuntimeBackgroundStopOptions {
                    trace_context: Some(trace_context.clone()),
                    ..Default::default()
                },
            )?;
            if !matches!(result, RuntimeBackgroundStopResult::Ok { .. }) {
                // Fail closed: when the old branch's background work cannot be confirmed
                // stopped, neither the branch cut is committed nor the workspace touched.
                return Err(RuntimeError::new(format!(
                    "rewind background task cancellation failed: {}",
                    task.task_id
                )));
            }
        }
        Ok(())
    }

    /// `finishUnavailableConversationRewind(options)`: a failure or conflict is not a committed
    /// branch cut, so no RewindTriggered is faked (the live projection would cut the screen
    /// while the store and the provider history keep the old branch).
    fn finish_unavailable_conversation_rewind(
        evaluation: Option<Box<RewindTargetEvaluation>>,
        reason: &str,
        rewind_id: String,
        target_message_id: &MessageId,
    ) -> ConversationRewindResult {
        let evaluation = evaluation.map(|evaluation| *evaluation);
        ConversationRewindResult {
            branch_generation: None,
            strategy: evaluation
                .as_ref()
                .map(|e| e.strategy)
                .unwrap_or(RewindStrategy::Unavailable),
            evaluation,
            kept_message_count: 0,
            response: format_unavailable_rewind_response(reason, None, Some(target_message_id)),
            rewind_id,
            target_message_id: target_message_id.clone(),
        }
    }

    /// `rebuildConversationDerivedState(options)`: the branch is rebuilt so that compact,
    /// microcompact, the read cache and provider usage of the old branch do not leak.
    fn rebuild_conversation_derived_state(
        runtime: &AgentRuntime,
        branch_cut_after_message_id: &MessageId,
        kept_message_ids: &[MessageId],
        persisted_messages: &[MessageWithParts],
        target_message_id: &MessageId,
        trace_context: &TraceContext,
    ) -> Result<(), RuntimeError> {
        let branch_options = ActiveSessionMessagesOptions {
            branch_cut_after_message_id: Some(branch_cut_after_message_id.clone()),
            include_compact_preserved_segment: None,
            rewind_created_message_id: None,
            rewind_kept_message_ids: Some(kept_message_ids.to_vec()),
            rewind_target_message_id: Some(target_message_id.clone()),
        };

        {
            let mut internal = runtime.lock();
            let internal = &mut *internal;
            internal.message_history.reset();
            hydrate_message_history_from_session(HydrateMessageHistoryFromSessionInput {
                logger: internal.logger.as_ref(),
                artifact_store: internal.artifact_store.as_deref(),
                branch_cut_after_message_id: branch_options.branch_cut_after_message_id.clone(),
                history: internal.message_history.as_mut(),
                messages: persisted_messages,
                rewind_created_message_id: None,
                rewind_kept_message_ids: branch_options.rewind_kept_message_ids.clone(),
                rewind_target_message_id: branch_options.rewind_target_message_id.clone(),
            });
        }
        // `hydrateReadFileStateFromSession`: the port's hydrator takes the tool parts of the
        // active assistant messages (compact-preserved segment excluded), oldest first.
        let read_state_messages = active_session_messages(
            persisted_messages,
            &ActiveSessionMessagesOptions {
                include_compact_preserved_segment: Some(false),
                ..branch_options.clone()
            },
        );
        type OwnedToolPart = (String, String, bool, Value, Option<Value>);
        let owned_parts: Vec<Vec<OwnedToolPart>> = read_state_messages
            .iter()
            .filter(|message| matches!(message.info, MessageInfo::Assistant(_)))
            .map(|message| {
                message
                    .parts
                    .iter()
                    .filter_map(|part| match part {
                        MessagePart::Tool(tool) => Some(match &tool.state {
                            ToolState::Completed(state) => (
                                tool.id.to_string(),
                                tool.tool.clone(),
                                true,
                                Value::Object(state.input.clone()),
                                Some(Value::Object(state.metadata.clone())),
                            ),
                            _ => (
                                tool.id.to_string(),
                                tool.tool.clone(),
                                false,
                                Value::Null,
                                None,
                            ),
                        }),
                        _ => None,
                    })
                    .collect()
            })
            .collect();
        let historical: Vec<Vec<HistoricalToolPart<'_>>> = owned_parts
            .iter()
            .map(|parts| {
                parts
                    .iter()
                    .map(
                        |(id, tool, completed, input, metadata)| HistoricalToolPart {
                            id,
                            tool,
                            completed: *completed,
                            input,
                            metadata: metadata.as_ref(),
                        },
                    )
                    .collect()
            })
            .collect();
        let read_file_state = runtime.lock().read_file_state.clone();
        hydrate_read_file_state_from_session(
            &historical,
            &mut read_file_state
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner),
        );
        rebuild_context_prefix(runtime, RebuildContextPrefixOptions::default())?;
        let target = read_session_target_for_context(runtime, trace_context)?;
        // WAITS ON: a free function
        // `crate::runtime::methods::resume::inject_target_state_into_message_history(runtime,
        // Option<&SessionGoal>)` (lane t5, R-T13-3). While absent the rebuilt history carries no
        // injected target-state reminder; the target is still read (and its read failure logged).
        #[cfg(any())]
        crate::runtime::methods::resume::inject_target_state_into_message_history(
            runtime,
            target.as_ref(),
        );
        let _ = &target;

        let active_messages = active_session_messages(persisted_messages, &branch_options);
        let timeline_active_messages = active_session_messages(
            persisted_messages,
            &ActiveSessionMessagesOptions {
                include_compact_preserved_segment: Some(false),
                ..branch_options.clone()
            },
        );
        let latest_assistant =
            timeline_active_messages
                .iter()
                .rev()
                .find_map(|message| match &message.info {
                    MessageInfo::Assistant(info) => Some(info),
                    MessageInfo::User(_) => None,
                });
        let latest_conversation_message_id = get_latest_active_session_message_id(
            &timeline_active_messages,
            &GetLatestActiveSessionMessageIdOptions::default(),
        );
        let aggregate =
            main_turn_cache_hit_aggregate_from_messages(&active_messages, persisted_messages);
        let turn_number = active_messages
            .iter()
            .filter(|message| is_rewindable_user_prompt(message))
            .count() as i64;
        let mut internal = runtime.lock();
        internal.latest_conversation_message_id = latest_conversation_message_id;
        internal.latest_assistant_message_id = latest_assistant.map(|info| info.id.clone());
        internal.latest_assistant_turn_id = latest_assistant.and_then(|info| {
            info.anchor
                .as_ref()
                .and_then(|anchor| anchor.turn_id.clone())
        });
        internal.last_assistant_completed_at_ms =
            latest_assistant.and_then(|info| info.time.completed);
        internal.message_history.set_cache_miss();
        internal.main_turn_cache_hit_aggregate = aggregate;
        internal.turn_number = turn_number;
        internal.current_turn_file_changes = Default::default();
        internal.auto_compact_consecutive_failures = 0;
        Ok(())
    }
}
