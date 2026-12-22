//! Port of `apps/zcode-cli/packages/core/src/runtime/methods/workspace-checkpoints.ts` (357 lines),
//! whole, in the original's order.
//!
//! The screen's forms of `listWorkspaceCheckpoints`, `copySessionMessagesForFork` and
//! `forkWorkspaceFromCheckpoint` are built in polybius `chat_store.rs`
//! (`ScreenStore::list_checkpoints`, `ScreenStore::fork_from_checkpoint`). The original's
//! runtime methods follow here as free functions over `&AgentRuntime` (lane t13).
//! `getCurrentTraceContext()` (ambient context) has no Rust form: an absent trace context falls
//! back to the runtime's root context (PORTING section 5).

use std::collections::HashMap;

use serde_json::{Map, Value, json};
use zc_contracts::errors::index::{CoreErrorType, CreateCoreErrorOptions, create_core_error};
use zc_contracts::events::session_events::SessionEventType;
use zc_contracts::interfaces::session_store_port::{CopyFrom, MessageInfo};
use zc_contracts::interfaces::shared::{MessageId, create_message_id};
use zc_contracts::interfaces::tool_artifact_store_port::ToolArtifactReadRequest;
use zc_contracts::rewind::index::{
    RewindScope, RewindStrategy, WorkspaceCheckpointArtifact, parse_checkpoint_created_payload,
    parse_workspace_checkpoint_artifact,
};
use zc_contracts::tracing::tracer::TraceContext;
use zc_rt::CancelToken;

use crate::runtime::agent_runtime::AgentRuntime;
use crate::runtime::helpers::rewind::rewind_on_runtime::{
    contracts_error, format_workspace_fork_notice_body, preview_text_from_message,
    select_checkpoint_for_rewind,
};
use crate::runtime::helpers::steering::{
    CloneMessageForForkOptions, ClonePartForForkOptions, clone_message_for_fork,
    clone_part_for_fork,
};
use crate::runtime::internal_turn_methods::{
    CopiedSessionMessages, CopySessionMessagesForForkOptions, ForkWorkspaceFromCheckpointOptions,
    ListWorkspaceCheckpointsOptions,
};
use crate::runtime::methods::events::{append_event, create_event};
use crate::runtime::methods::message_persistence::{persist_message, persist_part};
use crate::runtime::methods::session_fork::{
    ForkBoundary, build_fork_history_messages, copy_goal_state_for_fork, create_forked_session,
    fork_source_messages_for_session, persist_fork_boundary, resolve_fork_history_end_index,
};
use crate::runtime::methods::workspace_fork::on_runtime::{
    fork_workspace_at_message, restore_workspace_checkpoint_files,
};
use crate::runtime::types::{
    RuntimeError, WorkspaceCheckpointSummary, WorkspaceForkResult, WorkspaceRewindRestoredFile,
};

fn core_error(type_: CoreErrorType, message: &str, context: Value) -> RuntimeError {
    RuntimeError::from(create_core_error(
        type_,
        message,
        Some(CreateCoreErrorOptions {
            context: match context {
                Value::Object(map) => Some(map),
                _ => None,
            },
            recoverable: Some(true),
            ..Default::default()
        }),
    ))
}

/// `restoreWorkspaceCheckpointArtifact(artifact, traceContext, abortSignal?)`.
pub fn restore_workspace_checkpoint_artifact(
    runtime: &AgentRuntime,
    artifact: &WorkspaceCheckpointArtifact,
    trace_context: &TraceContext,
    abort_signal: Option<&CancelToken>,
) -> Result<Vec<WorkspaceRewindRestoredFile>, RuntimeError> {
    restore_workspace_checkpoint_files(runtime, &artifact.files, trace_context, abort_signal)
}

/// `copySessionMessagesForFork({ forkedSessionId, messages, traceContext })`. The returned map
/// keeps insertion order (the original's `Map`).
pub fn copy_session_messages_for_fork(
    runtime: &AgentRuntime,
    options: CopySessionMessagesForForkOptions,
) -> Result<CopiedSessionMessages, RuntimeError> {
    if runtime.lock().session_store.is_none() {
        return Ok(CopiedSessionMessages {
            copied_message_count: 0,
            message_id_map: Vec::new(),
        });
    }

    let forked_session_id = options.forked_session_id.as_str().to_string();
    let mut message_id_map: HashMap<MessageId, MessageId> = HashMap::new();
    let mut ordered: Vec<(MessageId, MessageId)> = Vec::new();
    let mut copied = 0;
    for message in &options.messages {
        let next_message_id = create_message_id(None);
        message_id_map.insert(message.info.id().clone(), next_message_id.clone());
        ordered.push((message.info.id().clone(), next_message_id.clone()));
        persist_message(
            runtime,
            &clone_message_for_fork(
                &message.info,
                &CloneMessageForForkOptions {
                    forked_session_id: &forked_session_id,
                    message_id_map: &message_id_map,
                    next_message_id: next_message_id.as_str(),
                    turn_id_map: None,
                    product_turn_id_map: None,
                    target_id_map: None,
                    verification_entry_id_map: None,
                    strict_local_references: false,
                },
            )?,
            &options.trace_context,
            Some(&CopyFrom {
                session_id: message.info.session_id().clone(),
                id: message.info.id().to_string(),
            }),
        )?;

        for part in &message.parts {
            let (part_id, part_session_id, _) = part.ids();
            persist_part(
                runtime,
                &clone_part_for_fork(
                    part,
                    &ClonePartForForkOptions {
                        forked_session_id: &forked_session_id,
                        next_message_id: next_message_id.as_str(),
                        next_part_id: None,
                        part_id_map: None,
                        message_id_map: Some(&message_id_map),
                        turn_id_map: None,
                        target_id_map: None,
                        verification_id_map: None,
                        tool_call_id_map: None,
                        strict_local_references: false,
                    },
                )?,
                &options.trace_context,
                Some(&CopyFrom {
                    session_id: part_session_id.clone(),
                    id: part_id.to_string(),
                }),
            )?;
        }
        copied += 1;
    }

    Ok(CopiedSessionMessages {
        copied_message_count: copied,
        message_id_map: ordered,
    })
}

/// `listWorkspaceCheckpoints({ limit? } = {})`.
pub fn list_workspace_checkpoints(
    runtime: &AgentRuntime,
    options: Option<ListWorkspaceCheckpointsOptions>,
) -> Result<Vec<WorkspaceCheckpointSummary>, RuntimeError> {
    let limit = options.unwrap_or_default().limit;
    let (event_store, session_id) = {
        let internal = runtime.lock();
        (internal.event_store.clone(), internal.session_id.clone())
    };
    let session_events = event_store.get_events(&session_id)?;
    let previews = load_checkpoint_message_previews(runtime)?;
    let mut summaries = Vec::new();
    for event in session_events
        .iter()
        .filter(|event| event.type_ == SessionEventType::CheckpointCreated)
    {
        let checkpoint =
            parse_checkpoint_created_payload(&event.payload).map_err(contracts_error)?;
        if !matches!(checkpoint.scope, RewindScope::Workspace | RewindScope::Both) {
            continue;
        }
        let preview_key = checkpoint
            .target_message_id
            .clone()
            .unwrap_or_else(|| checkpoint.message_id.clone());
        summaries.push(WorkspaceCheckpointSummary {
            checkpoint_id: checkpoint.checkpoint_id.clone(),
            compact_boundary_id: checkpoint.compact_boundary_id.clone(),
            covered_by_compact: checkpoint.covered_by_compact,
            created_at: event.timestamp,
            diff_ref: checkpoint.diff_ref.clone(),
            file_count: checkpoint
                .file_count
                .and_then(|count| u64::try_from(count).ok()),
            message_id: checkpoint.message_id.clone(),
            target_message_id: checkpoint.target_message_id.clone(),
            tool_message_id: checkpoint.tool_message_id.clone(),
            preview: previews
                .iter()
                .find(|(id, _)| *id == preview_key)
                .map(|(_, preview)| preview.clone()),
            scope: checkpoint.scope,
            snapshot_ref: checkpoint.snapshot_ref.clone(),
        });
    }
    summaries.reverse();

    // `options.limit && options.limit > 0 ? summaries.slice(0, limit) : summaries`.
    Ok(match limit {
        Some(limit) if limit > 0 => summaries.into_iter().take(limit).collect(),
        _ => summaries,
    })
}

/// `forkWorkspaceFromCheckpoint(options = {})`.
pub fn fork_workspace_from_checkpoint(
    runtime: &AgentRuntime,
    options: Option<ForkWorkspaceFromCheckpointOptions>,
) -> Result<WorkspaceForkResult, RuntimeError> {
    let options = options.unwrap_or_default();
    let (event_store, session_id, root_trace_context) = {
        let internal = runtime.lock();
        (
            internal.event_store.clone(),
            internal.session_id.clone(),
            internal.root_trace_context.clone(),
        )
    };
    let trace_context = options.trace_context.clone().unwrap_or(root_trace_context);
    let abort_signal = options.abort_signal.as_ref();

    // A message target forks with "history includes the target turn, the workspace stays at the
    // fork point": restoring the target turn's own checkpoint would roll back the files that
    // turn just produced in the workspace the parent shares. A message fork undoes only the
    // checkpoints after the fork point; an explicit checkpoint target keeps the rewind-like
    // "back to before that checkpoint" semantics.
    if let Some(target_message_id) = &options.target_message_id
        && options.target_checkpoint_id.is_none()
    {
        return fork_workspace_at_message(
            runtime,
            abort_signal,
            options.forked_session_id.clone(),
            target_message_id,
            &trace_context,
        );
    }

    let session_events = event_store.get_events(&session_id)?;
    let Some(checkpoint) =
        select_checkpoint_for_rewind(&session_events, options.target_checkpoint_id.as_deref())?
    else {
        return Err(core_error(
            CoreErrorType::InvalidStateTransition,
            &match &options.target_checkpoint_id {
                Some(id) if !id.is_empty() => format!("Checkpoint not found: {id}"),
                _ => "No workspace checkpoint is available yet.".to_string(),
            },
            json!({
                "targetCheckpointId": options.target_checkpoint_id,
                "targetMessageId": options.target_message_id,
            }),
        ));
    };

    let (session_store, artifact_store, has_file_system_port) = {
        let internal = runtime.lock();
        (
            internal.session_store.clone(),
            internal.artifact_store.clone(),
            internal.file_system_port.is_some(),
        )
    };
    let (Some(session_store), Some(artifact_store), true) = (
        session_store.clone(),
        artifact_store.clone(),
        has_file_system_port,
    ) else {
        return Err(core_error(
            CoreErrorType::ConfigurationError,
            "Fork requires session, artifact, and file-system adapters.",
            json!({
                "hasArtifactStore": artifact_store.is_some(),
                "hasFileSystemPort": has_file_system_port,
                "hasSessionStore": session_store.is_some(),
            }),
        ));
    };

    let Some(parent_session) = session_store.get_session(&session_id)? else {
        return Err(core_error(
            CoreErrorType::SessionNotFound,
            &format!("Session not found: {session_id}"),
            json!({ "sessionId": session_id }),
        ));
    };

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
    let artifact = parse_workspace_checkpoint_artifact(&value).map_err(contracts_error)?;
    let parent_messages = session_store.messages(&session_id)?;
    // After an edit-and-resend the session store keeps the rewound old branch; the fork copy
    // must start from the active branch, or the child brings back the old prompt and the
    // cancelled assistant.
    let fork_source_messages = fork_source_messages_for_session(&parent_messages, &parent_session);
    let target_message_id_resolved = checkpoint
        .target_message_id
        .clone()
        .unwrap_or_else(|| checkpoint.message_id.clone());
    let Some(target_index) = fork_source_messages
        .iter()
        .position(|message| message.info.id() == &target_message_id_resolved)
    else {
        return Err(core_error(
            CoreErrorType::InvalidStateTransition,
            &format!("Checkpoint message not found in session store: {target_message_id_resolved}"),
            json!({
                "checkpointId": checkpoint.checkpoint_id,
                "messageId": target_message_id_resolved,
            }),
        ));
    };

    let forked_session_id = create_forked_session(
        runtime,
        &parent_session,
        options.forked_session_id.clone(),
        None,
    )?;

    let fork_history_end_index =
        resolve_fork_history_end_index(&fork_source_messages, target_index, false);
    let fork_history_messages = build_fork_history_messages(
        &parent_messages,
        &fork_source_messages,
        target_index,
        fork_history_end_index,
    );
    let copied = copy_session_messages_for_fork(
        runtime,
        CopySessionMessagesForForkOptions {
            forked_session_id: forked_session_id.clone(),
            messages: fork_history_messages,
            trace_context: trace_context.clone(),
        },
    )?;
    copy_goal_state_for_fork(
        runtime,
        &forked_session_id,
        None,
        &copied.message_id_map,
        &trace_context,
    )?;
    let restored_files =
        restore_workspace_checkpoint_artifact(runtime, &artifact, &trace_context, abort_signal)?;
    let copied_target_message_id = copied
        .message_id_map
        .iter()
        .find(|(from, _)| from == &target_message_id_resolved)
        .map(|(_, to)| to.clone());
    persist_fork_boundary(
        runtime,
        ForkBoundary {
            forked_session_id: &forked_session_id,
            part_id: format!(
                "fork_{session_id}_{target_message_id_resolved}_{}_timeline",
                checkpoint.checkpoint_id
            ),
            copied_target_message_id,
            target_message_id: &target_message_id_resolved,
            target_checkpoint_id: Some(checkpoint.checkpoint_id.clone()),
            restored_file_count: restored_files.len(),
            notice_text: format_workspace_fork_notice_body(
                &checkpoint,
                &session_id,
                &restored_files,
            ),
            trace_context: &trace_context,
        },
    )?;

    let mut payload = Map::new();
    payload.insert("originalSessionId".into(), json!(session_id));
    payload.insert("forkedSessionId".into(), json!(forked_session_id));
    payload.insert("forkPoint".into(), json!(fork_history_end_index));
    payload.insert("targetMessageId".into(), json!(target_message_id_resolved));
    payload.insert("targetCheckpointId".into(), json!(checkpoint.checkpoint_id));
    payload.insert("restoredSnapshotRef".into(), json!(checkpoint.snapshot_ref));
    payload.insert("restoredFileCount".into(), json!(restored_files.len()));
    payload.insert("strategy".into(), json!(RewindStrategy::ForkRequired));
    let forked_event = create_event(
        runtime,
        SessionEventType::SessionForked,
        Value::Object(payload),
        &trace_context,
    );
    append_event(runtime, forked_event, &trace_context)?;

    let response = format!(
        "Forked session {forked_session_id} from checkpoint {}: copied {} messages and restored {} file{}.",
        checkpoint.checkpoint_id,
        copied.copied_message_count,
        restored_files.len(),
        if restored_files.len() == 1 { "" } else { "s" }
    );
    Ok(WorkspaceForkResult {
        copied_message_count: copied.copied_message_count as u64,
        forked_session_id,
        parent_session_id: session_id,
        target_message_id: target_message_id_resolved,
        target_checkpoint_id: Some(checkpoint.checkpoint_id.clone()),
        checkpoint: Some(checkpoint),
        restored_files,
        response,
    })
}

/// `loadCheckpointMessagePreviews()`: the original's `Map` as its entries in insertion order
/// (a `set` of a key already present replaces the value in place, as `Map.set` does).
pub fn load_checkpoint_message_previews(
    runtime: &AgentRuntime,
) -> Result<Vec<(MessageId, String)>, RuntimeError> {
    let (session_store, session_id) = {
        let internal = runtime.lock();
        (internal.session_store.clone(), internal.session_id.clone())
    };
    let Some(session_store) = session_store else {
        return Ok(Vec::new());
    };

    let messages = session_store.messages(&session_id)?;
    let mut previews: Vec<(MessageId, String)> = Vec::new();
    for message in &messages {
        let source = match &message.info {
            MessageInfo::Assistant(info) => messages
                .iter()
                .rev()
                .find(|candidate| candidate.info.id() == &info.parent_id),
            MessageInfo::User(_) => Some(message),
        };
        if let Some(preview) = source.and_then(preview_text_from_message)
            && !preview.is_empty()
        {
            let id = message.info.id().clone();
            match previews.iter_mut().find(|(existing, _)| *existing == id) {
                Some(entry) => entry.1 = preview,
                None => previews.push((id, preview)),
            }
        }
    }

    Ok(previews)
}
