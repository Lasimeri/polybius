//! Port of `apps/zcode-cli/packages/core/src/runtime/methods/session-fork.ts` (1,498 lines), in
//! the original's order.
//!
//! The screen's `/fork <checkpoint>` is built in polybius `chat_store.rs`
//! (`ScreenStore::fork_from_checkpoint`). This file holds the original's runtime functions as
//! free functions over `&AgentRuntime`. Written so far: the legacy workspace fork's part
//! (`stableForkError`, `buildForkedSessionInput`, `createForkedSession`, `copyGoalStateForFork`
//! and its verifier copies, `deriveForkedGoalStatusFromCopiedVerifications`, the fork transcript
//! selection, `resolveForkHistoryEndIndex`, `buildForkHistoryMessages`). Not written yet: the
//! model selection helpers, the fork identity map, the atomic conversation fork, the selection
//! side chat, `forkConversationFromMessage`, `forkStableConversationAtMessage`,
//! `forkConversationBeforeMessage`, `conversationHistoryBeforeInput`,
//! `stableForkHistoryMessages` (original lines 68 to 135, 137 to 156, 187 to 861, 905 to 1188).

use serde_json::{Map, Value, json};
use zc_contracts::errors::index::{CoreErrorType, CreateCoreErrorOptions, create_core_error};
use zc_contracts::events::session_events::{
    TargetCompletionVerificationPayload, TargetCompletionVerificationStatus,
};
use zc_contracts::interfaces::session_store_port::{
    CreateSessionInput, CreateSessionTime, ForkChildSessionMetadata, MessageInfo, MessagePart,
    MessageVisibility, MessageWithParts, SESSION_ENTRY_TARGET_COMPLETION_VERIFICATION,
    SessionEntryInfo, SessionInfo, SessionStoreOptionalMethod, SessionStorePort, SessionTaskType,
    SessionTitleSource, StableForkGoalBoundaryMetadata,
};
use zc_contracts::interfaces::shared::{MessageId, SessionId, create_session_id};
use zc_contracts::rewind::index::{
    ActiveConversationBranchOptions, select_active_conversation_branch,
};
use zc_contracts::tools::target::GoalStatus;
use zc_contracts::tracing::tracer::TraceContext;
use zc_rt::{Clock, SystemClock};

use crate::runtime::agent_runtime::AgentRuntime;
use crate::runtime::deps::trace_log_context;
use crate::runtime::execution_state::{build_execution_state_entry, read_runtime_execution_state};
use crate::runtime::helpers::project::slugify;
use crate::runtime::helpers::rewind::rewind_on_runtime::format_conversation_fork_notice_body;
use crate::runtime::internal_turn_methods::{
    CopySessionMessagesForForkOptions, PersistAssistantTimelinePartOptions,
    PersistSyntheticUserNoticeForSessionOptions,
};
use crate::runtime::methods::events::{append_event, create_event};
use crate::runtime::methods::message_persistence::persist_synthetic_user_notice_for_session;
use crate::runtime::methods::timeline_persistence::persist_assistant_timeline_part_for_session;
use crate::runtime::methods::workspace_checkpoints::copy_session_messages_for_fork;
use crate::runtime::types::{RuntimeError, WorkspaceForkResult};
use zc_contracts::events::session_events::SessionEventType;
use zc_contracts::interfaces::session_store_port::{
    OptionalStartEndTime, SessionForkTimelineFields, SessionForkTimelineType,
    SyntheticUserMessageSource, TimelinePartCommon, TimelinePartDisplay, TimelinePartDraft,
    TimelinePartDraftOf,
};
use zc_contracts::interfaces::shared::{create_message_id, create_part_id};
use zc_contracts::rewind::index::RewindStrategy;

fn now_ms() -> i64 {
    SystemClock::new().wall_ms()
}

fn context_of(value: Value) -> Option<Map<String, Value>> {
    match value {
        Value::Object(map) => Some(map),
        _ => None,
    }
}

/// `stableForkError(message, context = {})`.
fn stable_fork_error(message: &str, context: Value) -> RuntimeError {
    RuntimeError::from(create_core_error(
        CoreErrorType::InvalidStateTransition,
        message,
        Some(CreateCoreErrorOptions {
            context: context_of(context),
            recoverable: Some(true),
            ..Default::default()
        }),
    ))
}

/// The `kind` of `buildForkedSessionInput`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ForkedSessionKind {
    /// `"fork"`.
    Fork,
    /// `"selection_side_chat"`.
    SelectionSideChat,
}

/// `buildForkedSessionInput(runtime, parentSession, forkedSessionId, kind = "fork")`.
fn build_forked_session_input(
    runtime: &AgentRuntime,
    parent_session: &SessionInfo,
    forked_session_id: &SessionId,
    kind: ForkedSessionKind,
) -> CreateSessionInput {
    let now = now_ms();
    let (session_id, trace_id) = {
        let internal = runtime.lock();
        (
            internal.session_id.clone(),
            internal.root_trace_context.trace_id.clone(),
        )
    };
    let (task_type, kind_text) = match kind {
        ForkedSessionKind::Fork => (SessionTaskType::Fork, "fork"),
        ForkedSessionKind::SelectionSideChat => {
            (SessionTaskType::SelectionSideChat, "selection_side_chat")
        }
    };
    let slug: String = format!(
        "{}-{kind_text}-{}",
        slugify(&parent_session.slug),
        to_base36(now)
    )
    .chars()
    .take(120)
    .collect();
    CreateSessionInput {
        id: forked_session_id.clone(),
        project_id: parent_session.project_id.clone(),
        workspace_id: parent_session.workspace_id.clone(),
        parent_id: Some(session_id),
        trace_id: Some(trace_id),
        task_type: Some(task_type),
        slug,
        directory: parent_session.directory.clone(),
        path: parent_session.path.clone(),
        title: match kind {
            ForkedSessionKind::SelectionSideChat => "Selection side chat".to_string(),
            ForkedSessionKind::Fork => format!("Fork of {}", parent_session.title),
        },
        title_source: Some(SessionTitleSource::Generated),
        title_message_id: None,
        version: parent_session.version.clone(),
        share_url: None,
        permission: parent_session.permission.clone(),
        time: Some(CreateSessionTime {
            created: Some(now),
            updated: Some(now),
        }),
    }
}

/// `Number.prototype.toString(36)` of a non-negative integer.
fn to_base36(mut value: i64) -> String {
    const DIGITS: &[u8; 36] = b"0123456789abcdefghijklmnopqrstuvwxyz";
    if value <= 0 {
        return "0".to_string();
    }
    let mut out = Vec::new();
    while value > 0 {
        out.push(DIGITS[(value % 36) as usize]);
        value /= 36;
    }
    out.reverse();
    String::from_utf8(out).unwrap_or_default()
}

/// `createForkedSession(runtime, { parentSession, forkedSessionId?, stableForkMetadata? })`.
pub fn create_forked_session(
    runtime: &AgentRuntime,
    parent_session: &SessionInfo,
    forked_session_id: Option<SessionId>,
    stable_fork_metadata: Option<&ForkChildSessionMetadata>,
) -> Result<SessionId, RuntimeError> {
    let session_store = runtime.lock().session_store.clone();
    let Some(session_store) = session_store else {
        return Err(RuntimeError::from(create_core_error(
            CoreErrorType::ConfigurationError,
            "Fork requires a session adapter.",
            Some(CreateCoreErrorOptions {
                context: context_of(json!({ "hasSessionStore": false })),
                recoverable: Some(true),
                ..Default::default()
            }),
        )));
    };

    let forked_session_id = forked_session_id.unwrap_or_else(|| create_session_id(None));
    let input = build_forked_session_input(
        runtime,
        parent_session,
        &forked_session_id,
        ForkedSessionKind::Fork,
    );
    // Legacy workspace fork compatibility branch. The V4 stable/compact-edit entries build the
    // whole bundle directly and must not pass through this child-only metadata primitive.
    if let Some(metadata) = stable_fork_metadata {
        if !session_store.implements(SessionStoreOptionalMethod::CreateForkedSessionWithMetadata) {
            return Err(stable_fork_error(
                "Stable fork requires atomic child metadata persistence",
                json!({
                    "forkedSessionId": forked_session_id,
                    "sourceCommandId": metadata.source_command_id,
                }),
            ));
        }
        let persisted = session_store.create_forked_session_with_metadata(&input, metadata)?;
        return Ok(persisted.id);
    }
    session_store.create_session(&input)?;

    if session_store.implements(SessionStoreOptionalMethod::SaveSessionEntry) {
        session_store.save_session_entry(&build_execution_state_entry(
            &forked_session_id,
            &read_runtime_execution_state(runtime),
            now_ms(),
        ))?;
    }
    Ok(forked_session_id)
}

/// The fork boundary the three legacy fork paths write into the child the same way: the
/// `session_fork` timeline separator, then the synthetic `fork` notice (the original repeats
/// these two calls in `forkConversationFromMessage`, `forkWorkspaceAtMessage` and
/// `forkWorkspaceFromCheckpoint`).
pub(crate) struct ForkBoundary<'a> {
    pub forked_session_id: &'a SessionId,
    pub part_id: String,
    pub copied_target_message_id: Option<MessageId>,
    pub target_message_id: &'a MessageId,
    pub target_checkpoint_id: Option<String>,
    pub restored_file_count: usize,
    pub notice_text: String,
    pub trace_context: &'a TraceContext,
}

/// Writes a [`ForkBoundary`].
pub(crate) fn persist_fork_boundary(
    runtime: &AgentRuntime,
    boundary: ForkBoundary<'_>,
) -> Result<(), RuntimeError> {
    let session_id = runtime.lock().session_id.clone();
    let created = now_ms();
    persist_assistant_timeline_part_for_session(
        runtime,
        PersistAssistantTimelinePartOptions {
            session_id: boundary.forked_session_id.clone(),
            message_id: Some(create_message_id(None)),
            part_id: Some(create_part_id(Some(&boundary.part_id))),
            parent_id: boundary.copied_target_message_id.clone(),
            created: Some(created),
            completed: Some(created),
            finish: Some("completed".to_string()),
            timeline: TimelinePartDraft::SessionFork(TimelinePartDraftOf {
                common: TimelinePartCommon {
                    display: TimelinePartDisplay::Separator,
                    status: Some("completed".to_string()),
                    anchor_message_id: boundary.copied_target_message_id.clone(),
                    anchor_turn_id: None,
                    source_command_id: None,
                    origin_anchor_message_id: None,
                    origin_anchor_turn_id: None,
                    time: Some(OptionalStartEndTime {
                        start: Some(created),
                        end: Some(created),
                    }),
                },
                timeline_type: SessionForkTimelineType::Value,
                fields: SessionForkTimelineFields {
                    parent_session_id: session_id.clone(),
                    target_message_id: boundary.target_message_id.clone(),
                    target_checkpoint_id: boundary.target_checkpoint_id.clone(),
                    restored_file_count: Some(boundary.restored_file_count as i64),
                },
            }),
            trace_context: boundary.trace_context.clone(),
        },
    )?;
    let mut fork_context = Map::new();
    fork_context.insert("kind".into(), json!("session_fork"));
    fork_context.insert("parentSessionId".into(), json!(session_id));
    fork_context.insert("targetMessageId".into(), json!(boundary.target_message_id));
    if let Some(checkpoint_id) = &boundary.target_checkpoint_id {
        fork_context.insert("targetCheckpointId".into(), json!(checkpoint_id));
    }
    fork_context.insert(
        "restoredFileCount".into(),
        json!(boundary.restored_file_count),
    );
    let mut metadata = Map::new();
    metadata.insert("forkContext".into(), Value::Object(fork_context));
    persist_synthetic_user_notice_for_session(
        runtime,
        PersistSyntheticUserNoticeForSessionOptions {
            message_id: create_message_id(None),
            session_id: boundary.forked_session_id.clone(),
            source: SyntheticUserMessageSource::Fork,
            text: boundary.notice_text,
            trace_context: boundary.trace_context.clone(),
            metadata: Some(metadata),
            visibility: None,
        },
    )
}

/// `forkConversationFromMessage({ forkedSessionId?, targetMessageId, traceContext,
/// beforeTarget? })`: the legacy workspace/checkpoint fork; V4 stable and compact-edit must not
/// call it.
pub fn fork_conversation_from_message(
    runtime: &AgentRuntime,
    forked_session_id: Option<SessionId>,
    target_message_id: &MessageId,
    trace_context: &TraceContext,
    before_target: bool,
) -> Result<WorkspaceForkResult, RuntimeError> {
    let (session_store, session_id, logger) = {
        let internal = runtime.lock();
        (
            internal.session_store.clone(),
            internal.session_id.clone(),
            internal.logger.clone(),
        )
    };
    let Some(session_store) = session_store else {
        return Err(RuntimeError::from(create_core_error(
            CoreErrorType::ConfigurationError,
            "Fork requires a session adapter.",
            Some(CreateCoreErrorOptions {
                context: context_of(json!({ "hasSessionStore": false })),
                recoverable: Some(true),
                ..Default::default()
            }),
        )));
    };

    let Some(parent_session) = session_store.get_session(&session_id)? else {
        return Err(RuntimeError::from(create_core_error(
            CoreErrorType::SessionNotFound,
            &format!("Session not found: {session_id}"),
            Some(CreateCoreErrorOptions {
                context: context_of(json!({ "sessionId": session_id })),
                recoverable: Some(true),
                ..Default::default()
            }),
        )));
    };

    let parent_messages = session_store.messages(&session_id)?;
    // The copy source has UI transcript semantics: activeSessionMessages is the model resume
    // semantics and cuts the old worklog at the compact boundary; the fork child keeps the
    // visible history before the fork point but still excludes the old rewind/edit branch.
    let fork_source_messages = fork_source_messages_for_session(&parent_messages, &parent_session);
    let Some(target_index) = fork_source_messages
        .iter()
        .position(|message| message.info.id() == target_message_id)
    else {
        return Err(stable_fork_error(
            &format!("Fork target message not found in session store: {target_message_id}"),
            json!({ "messageId": target_message_id }),
        ));
    };

    let legacy_fork_history_end_index =
        resolve_fork_history_end_index(&fork_source_messages, target_index, true);
    let fork_history_messages = if before_target {
        conversation_history_before_input(&fork_source_messages, target_message_id)?
    } else {
        build_fork_history_messages(
            &parent_messages,
            &fork_source_messages,
            target_index,
            legacy_fork_history_end_index,
        )
    };

    let forked_session_id =
        create_forked_session(runtime, &parent_session, forked_session_id, None)?;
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
        trace_context,
    )?;
    // A pure conversation fork has no workspace checkpoint, but the UI still needs a structured
    // fork notice to draw the separator.
    persist_fork_boundary(
        runtime,
        ForkBoundary {
            forked_session_id: &forked_session_id,
            part_id: format!("fork_{session_id}_{target_message_id}_timeline"),
            copied_target_message_id: mapped_message_id(
                &copied.message_id_map,
                target_message_id.as_str(),
            ),
            target_message_id,
            target_checkpoint_id: None,
            restored_file_count: 0,
            notice_text: format_conversation_fork_notice_body(&session_id, target_message_id),
            trace_context,
        },
    )?;
    if let Some(logger) = &logger {
        logger.debug(
            "Conversation fork notice persisted",
            Some(&trace_log_context(
                trace_context,
                json!({
                    "event": "session.fork.notice.persisted",
                    "forkedSessionId": forked_session_id,
                    "module": "core.runtime",
                    "parentSessionId": session_id,
                    "status": "completed",
                    "targetMessageId": target_message_id,
                }),
            )),
        );
    }

    let forked_event = create_event(
        runtime,
        SessionEventType::SessionForked,
        json!({
            "originalSessionId": session_id,
            "forkedSessionId": forked_session_id,
            "forkPoint": legacy_fork_history_end_index,
            "targetMessageId": target_message_id,
            "restoredFileCount": 0,
            "strategy": RewindStrategy::ForkRequired,
        }),
        trace_context,
    );
    append_event(runtime, forked_event, trace_context)?;

    Ok(WorkspaceForkResult {
        checkpoint: None,
        copied_message_count: copied.copied_message_count as u64,
        response: format!(
            "Forked session {forked_session_id} from message {target_message_id}: copied {} messages.",
            copied.copied_message_count
        ),
        forked_session_id,
        parent_session_id: session_id,
        target_message_id: target_message_id.clone(),
        target_checkpoint_id: None,
        restored_files: Vec::new(),
    })
}

/// `conversationHistoryBeforeInput(activeMessages, targetMessageId)`.
pub fn conversation_history_before_input(
    active_messages: &[MessageWithParts],
    target_message_id: &MessageId,
) -> Result<Vec<MessageWithParts>, RuntimeError> {
    let Some(target_index) = active_messages
        .iter()
        .position(|message| message.info.id() == target_message_id)
    else {
        return Err(stable_fork_error(
            &format!("Fork target input not found: {target_message_id}"),
            json!({ "targetMessageId": target_message_id }),
        ));
    };
    if !matches!(active_messages[target_index].info, MessageInfo::User(_)) {
        return Err(stable_fork_error(
            "Fork-before-input target is not a user message",
            json!({ "targetMessageId": target_message_id }),
        ));
    }
    Ok(active_messages[..target_index].to_vec())
}

/// `copyGoalStateForFork({ forkedSessionId, goalBoundary?, messageIdMap, traceContext })`.
pub fn copy_goal_state_for_fork(
    runtime: &AgentRuntime,
    forked_session_id: &SessionId,
    goal_boundary: Option<&StableForkGoalBoundaryMetadata>,
    message_id_map: &[(MessageId, MessageId)],
    trace_context: &TraceContext,
) -> Result<(), RuntimeError> {
    let (session_store, session_id, logger) = {
        let internal = runtime.lock();
        (
            internal.session_store.clone(),
            internal.session_id.clone(),
            internal.logger.clone(),
        )
    };
    let Some(session_store) = session_store
        .filter(|store| store.implements(SessionStoreOptionalMethod::CloneTargetForFork))
    else {
        return Ok(());
    };

    if matches!(goal_boundary, Some(StableForkGoalBoundaryMetadata::None)) {
        return Ok(());
    }

    let (parent_target, verification_entry_ids) = match goal_boundary {
        Some(StableForkGoalBoundaryMetadata::Snapshot {
            target,
            verification_entry_ids,
        }) => (
            Some((**target).clone()),
            Some(verification_entry_ids.clone()),
        ),
        _ => (session_store.read_target(&session_id)?, None),
    };
    let Some(parent_target) = parent_target else {
        return Ok(());
    };
    if verification_entry_ids.is_some() && parent_target.session_id != session_id {
        return Err(stable_fork_error(
            "Stable fork goal snapshot belongs to another session",
            json!({
                "goalSessionId": parent_target.session_id,
                "parentSessionId": session_id,
            }),
        ));
    }

    let snapshot = verification_entry_ids.is_some();
    let copied_verification_payloads = copy_goal_verification_entries_for_fork(
        session_store.as_ref(),
        forked_session_id,
        message_id_map,
        &session_id,
        &parent_target.target_id,
        verification_entry_ids.as_deref(),
    )?;
    let forked_status = if snapshot {
        parent_target.status
    } else {
        derive_forked_goal_status_from_copied_verifications(
            parent_target.status,
            &copied_verification_payloads,
        )
    };
    session_store.clone_target_for_fork(&parent_target, forked_session_id, Some(forked_status))?;

    if let Some(logger) = &logger {
        logger.debug(
            "Forked session goal state copied",
            Some(&trace_log_context(
                trace_context,
                json!({
                    "copiedGoalVerificationCount": copied_verification_payloads.len(),
                    "event": "session.fork.goal_state.copied",
                    "forkedSessionId": forked_session_id,
                    "module": "core.runtime",
                    "parentSessionId": session_id,
                    "targetId": parent_target.target_id,
                }),
            )),
        );
    }
    Ok(())
}

/// `copyGoalVerificationEntriesForFork(sessionStore, options)`.
fn copy_goal_verification_entries_for_fork(
    session_store: &dyn SessionStorePort,
    forked_session_id: &SessionId,
    message_id_map: &[(MessageId, MessageId)],
    parent_session_id: &SessionId,
    parent_target_id: &str,
    verification_entry_ids: Option<&[String]>,
) -> Result<Vec<TargetCompletionVerificationPayload>, RuntimeError> {
    if !session_store.implements(SessionStoreOptionalMethod::SessionEntries)
        || !session_store.implements(SessionStoreOptionalMethod::SaveSessionEntry)
    {
        if let Some(ids) = verification_entry_ids
            && !ids.is_empty()
        {
            return Err(stable_fork_error(
                "Stable fork verifier boundary cannot be loaded",
                json!({ "verificationEntryIds": unique(ids) }),
            ));
        }
        return Ok(Vec::new());
    }

    let parent_entries = session_store.session_entries(
        parent_session_id,
        Some(SESSION_ENTRY_TARGET_COMPLETION_VERIFICATION),
    )?;
    let mut copied_payloads = Vec::new();
    let mut remaining_entry_ids: Option<Vec<String>> = verification_entry_ids.map(unique);
    for parent_entry in &parent_entries {
        if let Some(ids) = verification_entry_ids
            && !ids.contains(&parent_entry.id)
        {
            continue;
        }
        if let Some(remaining) = remaining_entry_ids.as_mut() {
            remaining.retain(|id| id != &parent_entry.id);
        }
        let Some((entry, payload)) = clone_goal_verification_entry_for_fork(
            parent_entry,
            forked_session_id,
            message_id_map,
            parent_target_id,
        ) else {
            if verification_entry_ids.is_some() {
                return Err(stable_fork_error(
                    "Stable fork verifier is outside the fixed transcript cut",
                    json!({ "verificationEntryId": parent_entry.id }),
                ));
            }
            continue;
        };
        session_store.save_session_entry(&entry)?;
        copied_payloads.push(payload);
    }
    if let Some(remaining) = remaining_entry_ids
        && !remaining.is_empty()
    {
        return Err(stable_fork_error(
            "Stable fork verifier boundary references missing entries",
            json!({ "verificationEntryIds": remaining }),
        ));
    }
    Ok(copied_payloads)
}

/// `new Set(ids)` in insertion order.
fn unique(ids: &[String]) -> Vec<String> {
    let mut out: Vec<String> = Vec::with_capacity(ids.len());
    for id in ids {
        if !out.contains(id) {
            out.push(id.clone());
        }
    }
    out
}

fn mapped_message_id(map: &[(MessageId, MessageId)], id: &str) -> Option<MessageId> {
    map.iter()
        .find(|(from, _)| from.as_str() == id)
        .map(|(_, to)| to.clone())
}

/// `cloneGoalVerificationEntryForFork(entry, options)`.
fn clone_goal_verification_entry_for_fork(
    entry: &SessionEntryInfo,
    forked_session_id: &SessionId,
    message_id_map: &[(MessageId, MessageId)],
    parent_target_id: &str,
) -> Option<(SessionEntryInfo, TargetCompletionVerificationPayload)> {
    let data = as_record(&entry.data);
    let payload = data.get("payload").map(as_record).unwrap_or_default();
    if payload.get("targetId").and_then(Value::as_str) != Some(parent_target_id) {
        return None;
    }
    let anchor_assistant_message_id = payload
        .get("anchorAssistantMessageId")
        .and_then(Value::as_str)
        .map(str::to_string);
    // An anchor present but absent from the map = the verified assistant lies after the fork
    // point (not copied): the fork history boundary filter skips it correctly.
    let child_anchor_assistant_message_id = match &anchor_assistant_message_id {
        Some(anchor) => Some(mapped_message_id(message_id_map, anchor)?),
        None => None,
    };

    // A legacy entry without an anchor is still copied (kept for provenance); `anchorTurnId`
    // points at a parent runtime turn and is always demoted to `originAnchorTurnId`.
    let mut cloned_payload_record = payload.clone();
    if let Some(child) = &child_anchor_assistant_message_id {
        cloned_payload_record.insert("anchorAssistantMessageId".into(), json!(child));
    }
    if let Some(anchor_turn_id) = payload
        .get("anchorTurnId")
        .filter(|value| value.is_string())
    {
        cloned_payload_record.remove("anchorTurnId");
        cloned_payload_record.insert("originAnchorTurnId".into(), anchor_turn_id.clone());
    }
    let cloned_payload_value = Value::Object(cloned_payload_record);
    let cloned_payload: TargetCompletionVerificationPayload =
        serde_json::from_value(cloned_payload_value.clone()).ok()?;
    let event_id = zc_libs::ids::uuid_v4();
    let mut cloned_data = data.clone();
    cloned_data.insert("eventId".into(), json!(event_id));
    cloned_data.insert("payload".into(), cloned_payload_value);
    Some((
        SessionEntryInfo {
            id: format!("fork_goal_verify_{event_id}"),
            session_id: forked_session_id.clone(),
            data: Value::Object(cloned_data),
            ..entry.clone()
        },
        cloned_payload,
    ))
}

/// `deriveForkedGoalStatusFromCopiedVerifications(parentStatus, copiedVerificationPayloads)`.
pub fn derive_forked_goal_status_from_copied_verifications(
    parent_status: GoalStatus,
    copied_verification_payloads: &[TargetCompletionVerificationPayload],
) -> GoalStatus {
    let latest_completed = copied_verification_payloads.iter().rev().find(|payload| {
        payload.status == TargetCompletionVerificationStatus::Completed
            && payload.verification.is_some()
    });
    if latest_completed
        .and_then(|payload| payload.verification.as_ref())
        .is_some_and(|verification| verification.passed)
    {
        return GoalStatus::Complete;
    }
    if parent_status == GoalStatus::Complete {
        return GoalStatus::Active;
    }
    parent_status
}

/// `forkSourceMessagesForSession(parentMessages, parentSession)`.
pub fn fork_source_messages_for_session(
    parent_messages: &[MessageWithParts],
    parent_session: &SessionInfo,
) -> Vec<MessageWithParts> {
    let revert = parent_session.revert.as_ref();
    active_fork_transcript_messages(
        parent_messages,
        &ActiveConversationBranchOptions {
            branch_cut_after_message_id: revert
                .and_then(|revert| revert.branch_cut_after_message_id.clone()),
            rewind_created_message_id: revert.and_then(|revert| revert.created_message_id.clone()),
            rewind_kept_message_ids: revert.and_then(|revert| revert.kept_message_ids.clone()),
            rewind_target_message_id: revert.and_then(|revert| revert.target_message_id.clone()),
        },
    )
}

/// `asRecord(value)`.
fn as_record(value: &Value) -> Map<String, Value> {
    match value {
        Value::Object(map) => map.clone(),
        _ => Map::new(),
    }
}

/// `activeForkTranscriptMessages(messages, options = {})`: the fork keeps the whole visible
/// transcript (no compact provider scope cut), but the rewind branch uses the same pure
/// selector as runtime resume and the cold projection.
pub fn active_fork_transcript_messages(
    messages: &[MessageWithParts],
    options: &ActiveConversationBranchOptions,
) -> Vec<MessageWithParts> {
    select_active_conversation_branch(
        messages,
        &|message: &MessageWithParts| message.info.id().as_str(),
        options,
    )
}

/// `resolveForkHistoryEndIndex(messages, targetIndex, expandAssistantTurn)`.
pub fn resolve_fork_history_end_index(
    messages: &[MessageWithParts],
    target_index: usize,
    expand_assistant_turn: bool,
) -> usize {
    let target = messages.get(target_index);
    let Some(MessageInfo::Assistant(target_info)) = target.map(|message| &message.info) else {
        return target_index + 1;
    };
    if !expand_assistant_turn {
        return target_index + 1;
    }

    let parent_id = &target_info.parent_id;
    let mut end_index = target_index + 1;
    for (index, message) in messages.iter().enumerate().skip(target_index + 1) {
        match &message.info {
            MessageInfo::Assistant(info) if &info.parent_id == parent_id => {
                end_index = index + 1;
            }
            _ => break,
        }
    }
    end_index
}

/// `isActiveCompactionBoundaryMessage(message)`.
fn is_active_compaction_boundary_message(message: &MessageWithParts) -> bool {
    message.parts.iter().any(|part| match part {
        MessagePart::Compaction(part) => {
            part.compact_boundary.is_some() || part.timeline_status.is_none()
        }
        _ => false,
    })
}

/// `isRealVisibleUserMessage(message)`.
fn is_real_visible_user_message(message: &MessageWithParts) -> bool {
    match &message.info {
        MessageInfo::User(info) => {
            info.synthetic != Some(true)
                && info.visibility != Some(MessageVisibility::ModelOnly)
                && info.source.is_none()
                && info.summary.is_none()
                && !is_active_compaction_boundary_message(message)
        }
        MessageInfo::Assistant(_) => false,
    }
}

/// `findCompactedForkParentUserMessage(parentMessages, forkHistoryMessages, target)`.
fn find_compacted_fork_parent_user_message<'a>(
    parent_messages: &'a [MessageWithParts],
    fork_history_messages: &[MessageWithParts],
    target: Option<&MessageWithParts>,
) -> Option<&'a MessageWithParts> {
    let Some(MessageInfo::Assistant(target_info)) = target.map(|message| &message.info) else {
        return None;
    };
    let parent_message_id = &target_info.parent_id;
    if parent_message_id.as_str().is_empty()
        || fork_history_messages
            .iter()
            .any(|message| message.info.id() == parent_message_id)
    {
        return None;
    }
    if !fork_history_messages
        .iter()
        .any(is_active_compaction_boundary_message)
    {
        return None;
    }

    parent_messages
        .iter()
        .find(|message| message.info.id() == parent_message_id)
        .filter(|message| is_real_visible_user_message(message))
}

/// `buildForkHistoryMessages(parentMessages, forkSourceMessages, targetIndex,
/// forkHistoryEndIndex)`.
pub fn build_fork_history_messages(
    parent_messages: &[MessageWithParts],
    fork_source_messages: &[MessageWithParts],
    target_index: usize,
    fork_history_end_index: usize,
) -> Vec<MessageWithParts> {
    let end = fork_history_end_index.min(fork_source_messages.len());
    let fork_history_messages = fork_source_messages[..end].to_vec();
    let Some(compacted_parent_user_message) = find_compacted_fork_parent_user_message(
        parent_messages,
        &fork_history_messages,
        fork_source_messages.get(target_index),
    ) else {
        return fork_history_messages;
    };

    // After a compaction the active branch keeps only the summary user + assistant, and the UI
    // filters the summary. A fork at that assistant puts the real user input its parentID names
    // back before the compact boundary, so the visible bubble is kept while resume still starts
    // from the last compact boundary (the model context does not change).
    let mut out = Vec::with_capacity(fork_history_messages.len() + 1);
    out.push(compacted_parent_user_message.clone());
    out.extend(fork_history_messages);
    out
}
