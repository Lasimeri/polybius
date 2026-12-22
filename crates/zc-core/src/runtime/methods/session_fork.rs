//! Port of `apps/zcode-cli/packages/core/src/runtime/methods/session-fork.ts` (1,498 lines), in
//! the original's order.
//!
//! The screen's `/fork <checkpoint>` is built in polybius `chat_store.rs`
//! (`ScreenStore::fork_from_checkpoint`). This file holds the original's runtime functions as
//! free functions over `&AgentRuntime`, the whole file: the model selection helpers, the fork
//! identity map, the atomic conversation fork (`commitAtomicConversationFork`) with its notice
//! builders, the selection side chat, the legacy workspace fork's part, the two V4 stable
//! entries and their history selectors. Object literals the original builds as messages go
//! through their JSON form into the typed contract (`message_from_json`); parts are read
//! through their JSON form where the original reads them structurally.

use serde_json::{Map, Value, json};
use std::collections::{HashMap, HashSet};
use zc_contracts::errors::index::{CoreErrorType, CreateCoreErrorOptions, create_core_error};
use zc_contracts::events::session_events::{
    TargetCompletionVerificationPayload, TargetCompletionVerificationStatus,
};
use zc_contracts::interfaces::session_store_port::{
    AcceptedStatus, ForkCommandAck, ForkCommandFact, ForkCommandResult, ForkCommitBundle,
    ForkCopySources, ForkGoal, ForkInitialInput, MessageAnchorOrigin, StableForkTargetMetadata,
};
use zc_contracts::interfaces::session_store_port::{
    CreateSessionInput, CreateSessionTime, ForkChildSessionMetadata, MessageInfo, MessagePart,
    MessageVisibility, MessageWithParts, SESSION_ENTRY_TARGET_COMPLETION_VERIFICATION,
    SessionEntryInfo, SessionInfo, SessionStoreOptionalMethod, SessionStorePort, SessionTaskType,
    SessionTitleSource, StableForkGoalBoundaryMetadata,
};
use zc_contracts::interfaces::session_store_port::{EntryTime, SESSION_ENTRY_MODEL_SELECTION};
use zc_contracts::interfaces::shared::{MessageId, SessionId, create_session_id};
use zc_contracts::rewind::index::{
    ActiveConversationBranchOptions, select_active_conversation_branch,
};
use zc_contracts::tools::target::GoalStatus;
use zc_contracts::tracing::tracer::TraceContext;
use zc_shared::execution_state::{ExecutionState, ExecutionStateInput, resolve_execution_state};

use crate::agent::message_history::system_reminder_runtime_metadata;
use crate::runtime::helpers::steering::{
    CloneMessageForForkOptions, ClonePartForForkOptions, clone_message_for_fork,
    clone_part_for_fork,
};
use crate::runtime::helpers::tool_result::empty_token_usage_info;
use crate::runtime::methods::synthetic_notice_metadata::build_synthetic_user_notice_part_metadata;
use crate::runtime::types::{
    ConversationBeforeInputForkOptions, SelectionSideChatCreateOptions,
    StableConversationForkOptions,
};
use crate::system_reminder::source::SystemReminderSource;
use zc_contracts::interfaces::session_store_port::MessageProjectionAnchor;
use zc_contracts::interfaces::shared::{create_tool_call_id, create_turn_id};
use zc_contracts::tools::target::SessionGoal;
use zc_json::Maybe;
use zc_rt::{Clock, SystemClock};
use zc_shared::model_selection::{ModelSelection, ModelSelectionOptions};

use crate::runtime::model_selection::clone_model_selection;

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

/// `MODEL_SELECTION_ENTRY_SUFFIX`.
const MODEL_SELECTION_ENTRY_SUFFIX: &str = ":runtime-model-selection";

/// `isHighspeedProviderId(providerId)` of `@zcode/shared` (not ported in zc-shared): true for
/// one of the `HIGHSPEED_PROVIDER_IDS` values.
fn is_highspeed_provider_id(provider_id: &str) -> bool {
    let ids = zc_shared::highspeed::HIGHSPEED_PROVIDER_IDS;
    provider_id == ids.zai || provider_id == ids.bigmodel
}

/// `modelSelectionFromMessage(message)`: a highspeed card selection is a one-turn execution
/// fact (paired with that turn's request auth), so it is skipped and the search goes on.
fn model_selection_from_message(message: &MessageWithParts) -> Option<ModelSelection> {
    persisted_model_selection_of_message(message)
        .filter(|selection| !is_highspeed_provider_id(&selection.provider_id))
}

/// `persistedModelSelectionOfMessage(message)`.
fn persisted_model_selection_of_message(message: &MessageWithParts) -> Option<ModelSelection> {
    match &message.info {
        MessageInfo::User(info) => info.model_selection.as_ref().map(clone_model_selection),
        MessageInfo::Assistant(info) => {
            let model_id = info.model_id.as_deref().filter(|id| !id.is_empty())?;
            let provider_id = info.provider_id.as_deref().filter(|id| !id.is_empty())?;
            Some(ModelSelection {
                model_id: model_id.to_string(),
                provider_id: provider_id.to_string(),
                options: info
                    .reasoning_level
                    .as_ref()
                    .filter(|level| !level.is_empty())
                    .map(|level| ModelSelectionOptions {
                        reasoning_level: Some(level.clone()),
                    }),
            })
        }
    }
}

/// `resolveForkModelSelection(runtime, messages, explicit?)`.
pub fn resolve_fork_model_selection(
    runtime: &AgentRuntime,
    messages: &[MessageWithParts],
    explicit: Option<&ModelSelection>,
) -> Option<ModelSelection> {
    if let Some(explicit) = explicit
        && !is_highspeed_provider_id(&explicit.provider_id)
    {
        return Some(clone_model_selection(explicit));
    }
    let historical = messages.iter().rev().find_map(model_selection_from_message);
    let runtime_selection =
        crate::runtime::methods::config::on_runtime::get_session_model_selection(runtime);
    let identity = historical.as_ref().or(runtime_selection.as_ref())?;
    let reasoning_level = historical
        .as_ref()
        .and_then(|selection| selection.options.as_ref())
        .and_then(|options| options.reasoning_level.clone())
        .or_else(|| {
            runtime_selection
                .as_ref()
                .and_then(|selection| selection.options.as_ref())
                .and_then(|options| options.reasoning_level.clone())
        });
    Some(ModelSelection {
        model_id: identity.model_id.clone(),
        provider_id: identity.provider_id.clone(),
        options: reasoning_level.map(|level| ModelSelectionOptions {
            reasoning_level: Some(level),
        }),
    })
}

/// `buildModelSelectionEntry(childSessionId, modelSelection)`.
pub fn build_model_selection_entry(
    child_session_id: &SessionId,
    model_selection: Option<&ModelSelection>,
) -> SessionEntryInfo {
    let timestamp = now_ms();
    SessionEntryInfo {
        id: format!("{child_session_id}{MODEL_SELECTION_ENTRY_SUFFIX}"),
        session_id: child_session_id.clone(),
        type_: SESSION_ENTRY_MODEL_SELECTION.to_string(),
        touch_session: Some(false),
        time: EntryTime {
            created: timestamp,
            updated: timestamp,
        },
        data: model_selection
            .map(|selection| {
                serde_json::to_value(clone_model_selection(selection)).unwrap_or(Value::Null)
            })
            .unwrap_or(Value::Null),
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

/// The `notice` identities of `ForkIdentityMap`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ForkNoticeIdentities {
    /// `hiddenMessageId`.
    pub hidden_message_id: MessageId,
    /// `hiddenPartId`.
    pub hidden_part_id: String,
    /// `messageId`.
    pub message_id: MessageId,
    /// `partId`.
    pub part_id: String,
    /// `turnId`.
    pub turn_id: String,
    /// `productTurnId`.
    pub product_turn_id: String,
}

/// `ForkIdentityMap`: the complete child-local identity a stable or compact-edit fork
/// allocates in one step. The original's `Map`s keep insertion order; lookups are all these
/// maps serve, so a `HashMap` keeps the behaviour.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ForkIdentityMap {
    /// `parentSessionId`.
    pub parent_session_id: SessionId,
    /// `childSessionId`.
    pub child_session_id: SessionId,
    /// `messageIds`.
    pub message_ids: HashMap<String, String>,
    /// `partIds`.
    pub part_ids: HashMap<String, String>,
    /// `turnIds`.
    pub turn_ids: HashMap<String, String>,
    /// `productTurnIds`.
    pub product_turn_ids: HashMap<String, String>,
    /// `targetIds`.
    pub target_ids: HashMap<String, String>,
    /// `verifierEntryIds`.
    pub verifier_entry_ids: HashMap<String, String>,
    /// `verificationIds`.
    pub verification_ids: HashMap<String, String>,
    /// `toolCallIds`.
    pub tool_call_ids: HashMap<String, String>,
    /// `notice`.
    pub notice: ForkNoticeIdentities,
}

fn random_uuid() -> String {
    zc_libs::ids::uuid_v4()
}

fn message_anchor(message: &MessageWithParts) -> Option<&MessageProjectionAnchor> {
    match &message.info {
        MessageInfo::User(info) => info.anchor.as_ref(),
        MessageInfo::Assistant(info) => info.anchor.as_ref(),
    }
}

/// `collectForkGoalSnapshots(messages, boundary)`: the latest snapshot per target id, in first
/// insertion order (a `Map` overwrite keeps the key's place).
pub fn collect_fork_goal_snapshots(
    messages: &[MessageWithParts],
    boundary: &StableForkGoalBoundaryMetadata,
) -> Vec<SessionGoal> {
    let mut order: Vec<String> = Vec::new();
    let mut by_id: HashMap<String, SessionGoal> = HashMap::new();
    let mut put = |goal: &SessionGoal| {
        if by_id.insert(goal.target_id.clone(), goal.clone()).is_none() {
            order.push(goal.target_id.clone());
        }
    };
    for message in messages {
        if let Some(StableForkGoalBoundaryMetadata::Snapshot { target, .. }) =
            message_anchor(message).and_then(|anchor| anchor.goal_boundary.as_ref())
        {
            put(target);
        }
    }
    if let StableForkGoalBoundaryMetadata::Snapshot { target, .. } = boundary {
        put(target);
    }
    order.iter().filter_map(|id| by_id.remove(id)).collect()
}

/// `collectVerifierEntryIds(messages, boundary)`.
pub fn collect_verifier_entry_ids(
    messages: &[MessageWithParts],
    boundary: &StableForkGoalBoundaryMetadata,
) -> HashSet<String> {
    let mut ids = HashSet::new();
    for message in messages {
        if let Some(StableForkGoalBoundaryMetadata::Snapshot {
            verification_entry_ids,
            ..
        }) = message_anchor(message).and_then(|anchor| anchor.goal_boundary.as_ref())
        {
            ids.extend(verification_entry_ids.iter().cloned());
        }
    }
    if let StableForkGoalBoundaryMetadata::Snapshot {
        verification_entry_ids,
        ..
    } = boundary
    {
        ids.extend(verification_entry_ids.iter().cloned());
    }
    ids
}

/// The options of `createForkIdentityMap`.
pub struct CreateForkIdentityMapOptions<'a> {
    /// `childSessionId`.
    pub child_session_id: SessionId,
    /// `entries`.
    pub entries: &'a [SessionEntryInfo],
    /// `goalSnapshots`.
    pub goal_snapshots: &'a [SessionGoal],
    /// `messages`.
    pub messages: &'a [MessageWithParts],
    /// `parentSessionId`.
    pub parent_session_id: SessionId,
}

fn non_empty_str(value: Option<&Value>) -> Option<&str> {
    value
        .and_then(Value::as_str)
        .filter(|text| !text.is_empty())
}

/// `createForkIdentityMap(options)`. Parts are read through their JSON form, as the
/// original reads them structurally (`part.type`, `part.state.status`, ...).
pub fn create_fork_identity_map(options: CreateForkIdentityMapOptions<'_>) -> ForkIdentityMap {
    let mut message_ids = HashMap::new();
    let mut part_ids = HashMap::new();
    let mut turn_ids: HashMap<String, String> = HashMap::new();
    let mut product_turn_ids: HashMap<String, String> = HashMap::new();
    let mut target_ids: HashMap<String, String> = HashMap::new();
    let mut verifier_entry_ids = HashMap::new();
    let mut verification_ids: HashMap<String, String> = HashMap::new();
    let mut tool_call_ids = HashMap::new();
    let notice_hidden_message_id = create_message_id(None);
    let notice = ForkNoticeIdentities {
        hidden_message_id: notice_hidden_message_id.clone(),
        hidden_part_id: create_part_id(None),
        message_id: create_message_id(None),
        part_id: create_part_id(None),
        turn_id: create_turn_id(None),
        product_turn_id: notice_hidden_message_id,
    };
    fn add_turn(turn_ids: &mut HashMap<String, String>, id: Option<&str>) {
        if let Some(id) = id.filter(|id| !id.is_empty())
            && !turn_ids.contains_key(id)
        {
            turn_ids.insert(id.to_string(), create_turn_id(None));
        }
    }

    let part_values: Vec<Vec<Value>> = options
        .messages
        .iter()
        .map(|message| {
            message
                .parts
                .iter()
                .map(|part| serde_json::to_value(part).unwrap_or(Value::Null))
                .collect()
        })
        .collect();

    for (message, parts) in options.messages.iter().zip(&part_values) {
        message_ids.insert(message.info.id().clone(), create_message_id(None));
        for part in parts {
            if let Some(id) = part.get("id").and_then(Value::as_str) {
                part_ids.insert(id.to_string(), create_part_id(None));
            }
            if part.get("type").and_then(Value::as_str) == Some("tool") {
                if let Some(call_id) = part.get("callID").and_then(Value::as_str) {
                    tool_call_ids.insert(call_id.to_string(), create_tool_call_id(None));
                }
                let state = part.get("state");
                if state
                    .and_then(|state| state.get("status"))
                    .and_then(Value::as_str)
                    == Some("completed")
                {
                    for attachment in state
                        .and_then(|state| state.get("attachments"))
                        .and_then(Value::as_array)
                        .into_iter()
                        .flatten()
                    {
                        if let Some(id) = attachment.get("id").and_then(Value::as_str) {
                            part_ids.insert(id.to_string(), create_part_id(None));
                        }
                    }
                }
            }
        }
    }
    for (message, parts) in options.messages.iter().zip(&part_values) {
        let anchor = message_anchor(message);
        add_turn(
            &mut turn_ids,
            anchor.and_then(|anchor| anchor.turn_id.as_deref()),
        );
        if let Some(id) = anchor
            .and_then(|anchor| anchor.product_turn_id.as_deref())
            .filter(|id| !id.is_empty())
            && !product_turn_ids.contains_key(id)
        {
            let mapped = message_ids
                .get(id)
                .cloned()
                .unwrap_or_else(|| create_turn_id(None));
            product_turn_ids.insert(id.to_string(), mapped);
        }
        for part in parts {
            let part_type = part.get("type").and_then(Value::as_str);
            if part_type == Some("timeline") {
                add_turn(&mut turn_ids, non_empty_str(part.get("anchorTurnId")));
                if part.get("timelineType").and_then(Value::as_str) == Some("goal_verification") {
                    let target_id = part.get("targetId").and_then(Value::as_str).unwrap_or("");
                    if !target_ids.contains_key(target_id) {
                        target_ids.insert(
                            target_id.to_string(),
                            format!("fork_target_{}", random_uuid()),
                        );
                    }
                    let verification_id = part
                        .get("verificationId")
                        .and_then(Value::as_str)
                        .unwrap_or("");
                    if !verification_ids.contains_key(verification_id) {
                        verification_ids.insert(
                            verification_id.to_string(),
                            format!("fork_verify_{}", random_uuid()),
                        );
                    }
                }
            }
            if part_type == Some("compaction") {
                add_turn(
                    &mut turn_ids,
                    non_empty_str(
                        part.get("compactBoundary")
                            .and_then(|boundary| boundary.get("turnId")),
                    ),
                );
            }
        }
    }
    for goal in options.goal_snapshots {
        if !target_ids.contains_key(&goal.target_id) {
            target_ids.insert(
                goal.target_id.clone(),
                format!("fork_target_{}", random_uuid()),
            );
        }
    }
    for entry in options.entries {
        verifier_entry_ids.insert(
            entry.id.clone(),
            format!("fork_goal_verify_{}", random_uuid()),
        );
        let payload = as_record(
            as_record(&entry.data)
                .get("payload")
                .unwrap_or(&Value::Null),
        );
        if let Some(verification_id) = payload.get("verificationId").and_then(Value::as_str)
            && !verification_ids.contains_key(verification_id)
        {
            verification_ids.insert(
                verification_id.to_string(),
                format!("fork_verify_{}", random_uuid()),
            );
        }
        add_turn(&mut turn_ids, non_empty_str(payload.get("anchorTurnId")));
    }
    ForkIdentityMap {
        parent_session_id: options.parent_session_id,
        child_session_id: options.child_session_id,
        message_ids,
        part_ids,
        turn_ids,
        product_turn_ids,
        target_ids,
        verifier_entry_ids,
        verification_ids,
        tool_call_ids,
        notice,
    }
}

/// `mapForkIdentity(map, id, field)`: the empty string counts as unmapped, as in the
/// original's `!mapped`.
fn map_fork_identity(
    map: &HashMap<String, String>,
    id: &str,
    field: &str,
) -> Result<String, RuntimeError> {
    match map.get(id).filter(|mapped| !mapped.is_empty()) {
        Some(mapped) => Ok(mapped.clone()),
        None => Err(stable_fork_error(
            &format!("Stable fork cannot remap {field}"),
            json!({ "id": id }),
        )),
    }
}

/// `remapGoalForFork(goal, identities)`.
pub fn remap_goal_for_fork(
    goal: &SessionGoal,
    identities: &ForkIdentityMap,
) -> Result<SessionGoal, RuntimeError> {
    Ok(SessionGoal {
        session_id: identities.child_session_id.clone(),
        target_id: map_fork_identity(&identities.target_ids, &goal.target_id, "goal target")?,
        active_input_id: Maybe::Null,
        active_run_started_at_ms: Maybe::Null,
        active_run_last_seen_at_ms: Maybe::Null,
        ..goal.clone()
    })
}

/// `cloneVerifierEntryForAtomicFork(entry, identities)`: the cloned entry and its payload (the
/// payload as the JSON object the original casts).
pub fn clone_verifier_entry_for_atomic_fork(
    entry: &SessionEntryInfo,
    identities: &ForkIdentityMap,
) -> Result<(SessionEntryInfo, Value), RuntimeError> {
    let data = as_record(&entry.data);
    let payload = as_record(data.get("payload").unwrap_or(&Value::Null));
    let (Some(target_id), Some(verification_id)) = (
        payload.get("targetId").and_then(Value::as_str),
        payload.get("verificationId").and_then(Value::as_str),
    ) else {
        return Err(stable_fork_error(
            "Stable fork verifier entry has invalid identity",
            json!({ "entryId": entry.id }),
        ));
    };
    let mut cloned_payload = payload.clone();
    cloned_payload.insert(
        "targetId".into(),
        Value::String(map_fork_identity(
            &identities.target_ids,
            target_id,
            "verifier target",
        )?),
    );
    cloned_payload.insert(
        "verificationId".into(),
        Value::String(map_fork_identity(
            &identities.verification_ids,
            verification_id,
            "verification id",
        )?),
    );
    if let Some(anchor) = payload
        .get("anchorAssistantMessageId")
        .and_then(Value::as_str)
    {
        cloned_payload.insert(
            "anchorAssistantMessageId".into(),
            Value::String(map_fork_identity(
                &identities.message_ids,
                anchor,
                "verifier assistant anchor",
            )?),
        );
    }
    if let Some(anchor) = payload.get("anchorTurnId").and_then(Value::as_str) {
        cloned_payload.insert(
            "anchorTurnId".into(),
            Value::String(map_fork_identity(
                &identities.turn_ids,
                anchor,
                "verifier turn anchor",
            )?),
        );
    }
    let next_entry_id =
        map_fork_identity(&identities.verifier_entry_ids, &entry.id, "verifier entry")?;
    let next_payload = Value::Object(cloned_payload);
    let mut next_data = data.clone();
    next_data.insert("eventId".into(), Value::String(random_uuid()));
    next_data.insert("payload".into(), next_payload.clone());
    let mut fork_origin = Map::new();
    fork_origin.insert("entryId".into(), Value::String(entry.id.clone()));
    // `eventId: data.eventId`: an absent value drops out of the JSON, as `undefined` does.
    if let Some(event_id) = data.get("eventId") {
        fork_origin.insert("eventId".into(), event_id.clone());
    }
    fork_origin.insert(
        "verificationId".into(),
        Value::String(verification_id.to_string()),
    );
    next_data.insert("forkOrigin".into(), Value::Object(fork_origin));
    Ok((
        SessionEntryInfo {
            id: next_entry_id,
            session_id: identities.child_session_id.clone(),
            data: Value::Object(next_data),
            ..entry.clone()
        },
        next_payload,
    ))
}

/// A message built from the original's object literal: the JSON form goes through the same
/// serde contract the store reads.
fn message_from_json(value: Value) -> Result<MessageWithParts, RuntimeError> {
    serde_json::from_value(value).map_err(|error| {
        stable_fork_error(
            &format!("Fork message does not match the message contract: {error}"),
            json!({}),
        )
    })
}

/// The options of `buildAtomicForkNotice`.
pub struct BuildAtomicForkNoticeOptions<'a> {
    /// `identities`.
    pub identities: &'a ForkIdentityMap,
    /// `modelSelection`.
    pub model_selection: Option<&'a ModelSelection>,
    /// `executionState`.
    pub execution_state: Option<ExecutionState>,
    /// `sourceCommandId`.
    pub source_command_id: &'a str,
    /// `targetMessageId`.
    pub target_message_id: &'a MessageId,
}

/// `buildAtomicForkNotice(runtime, options)`: the hidden model-only fork notice and the
/// visible `session_fork` separator of the child.
pub fn build_atomic_fork_notice(
    runtime: &AgentRuntime,
    options: BuildAtomicForkNoticeOptions<'_>,
) -> Result<Vec<MessageWithParts>, RuntimeError> {
    let created = now_ms();
    let notice = &options.identities.notice;
    let hidden_id = &notice.hidden_message_id;
    let anchor_message_id = options
        .identities
        .message_ids
        .get(options.target_message_id.as_str())
        .unwrap_or(hidden_id)
        .clone();
    let anchor = json!({
        "turnId": notice.turn_id,
        "productTurnId": notice.product_turn_id,
        "orderedMessageIds": [hidden_id, notice.message_id],
        "boundaryMessageId": notice.message_id,
    });
    let (session_id, agent, working_directory, workspace_root) = {
        let internal = runtime.lock();
        (
            internal.session_id.clone(),
            internal
                .config
                .agent_name
                .clone()
                .unwrap_or_else(|| "zcode-agent".to_string()),
            internal.working_directory.clone(),
            internal.workspace_root.clone(),
        )
    };
    let fork_origin = json!({
        "parentSessionId": session_id,
        "targetMessageId": options.target_message_id,
    });
    let runtime_selection =
        crate::runtime::methods::config::on_runtime::get_session_model_selection(runtime);
    let model_selection = options
        .model_selection
        .cloned()
        .or(runtime_selection)
        .map(|selection| clone_model_selection(&selection));
    let child = &options.identities.child_session_id;
    let mut part_metadata_input = Map::new();
    part_metadata_input.insert("forkOrigin".into(), fork_origin.clone());
    part_metadata_input.insert(
        "runtimeMessage".into(),
        serde_json::to_value(system_reminder_runtime_metadata(
            SystemReminderSource::ConversationFork,
        ))
        .unwrap_or(Value::Null),
    );
    let part_metadata = build_synthetic_user_notice_part_metadata(
        SyntheticUserMessageSource::Fork,
        MessageVisibility::ModelOnly,
        Some(&part_metadata_input),
    );

    let mut hidden_info = json!({
        "id": hidden_id,
        "sessionID": child,
        "role": "user",
        "time": { "created": created },
        "agent": agent,
        "synthetic": true,
        "source": "fork",
        "visibility": "model-only",
        "semantics": {
            "origin": "system",
            "kind": "fork_notice",
            "uiVisibility": "hidden",
            "providerVisibility": "visible",
            "transcriptVisibility": "hidden",
        },
        "anchor": anchor,
        "metadata": { "forkOrigin": fork_origin },
    });
    if let Some(selection) = &model_selection {
        hidden_info["modelSelection"] = serde_json::to_value(selection).unwrap_or(Value::Null);
    }
    let hidden = json!({
        "info": hidden_info,
        "parts": [{
            "id": notice.hidden_part_id,
            "sessionID": child,
            "messageID": hidden_id,
            "type": "text",
            "text": format_conversation_fork_notice_body(&session_id, options.target_message_id),
            "synthetic": true,
            "time": { "start": created, "end": created },
            "metadata": Value::Object(part_metadata),
        }],
    });

    let mut notice_info = json!({
        "id": notice.message_id,
        "sessionID": child,
        "role": "assistant",
        "time": { "created": created, "completed": created },
        "parentID": hidden_id,
    });
    if let Some(selection) = &model_selection {
        notice_info["modelId"] = Value::String(selection.model_id.clone());
        notice_info["providerId"] = Value::String(selection.provider_id.clone());
        if let Some(level) = selection
            .options
            .as_ref()
            .and_then(|options| options.reasoning_level.as_ref())
            .filter(|level| !level.is_empty())
        {
            notice_info["reasoningLevel"] = Value::String(level.clone());
        }
    }
    // The fork notice belongs to the new branch's history, so it carries the branch's persisted
    // execution state.
    let execution_state = options
        .execution_state
        .unwrap_or_else(|| read_runtime_execution_state(runtime));
    if let Value::Object(state) = serde_json::to_value(execution_state).unwrap_or(Value::Null) {
        for (key, value) in state {
            notice_info[key] = value;
        }
    }
    notice_info["agent"] = Value::String(agent);
    notice_info["path"] = json!({ "cwd": working_directory, "root": workspace_root });
    notice_info["cost"] = json!(0);
    notice_info["tokens"] = serde_json::to_value(empty_token_usage_info()).unwrap_or(Value::Null);
    notice_info["finish"] = json!("completed");
    notice_info["semantics"] = json!({
        "origin": "system",
        "kind": "timeline_event",
        "uiVisibility": "visible",
        "providerVisibility": "hidden",
        "transcriptVisibility": "visible",
    });
    notice_info["anchor"] = anchor;
    notice_info["metadata"] = json!({ "forkOrigin": fork_origin });
    let separator = json!({
        "info": notice_info,
        "parts": [{
            "id": notice.part_id,
            "sessionID": child,
            "messageID": notice.message_id,
            "type": "timeline",
            "timelineType": "session_fork",
            "display": "separator",
            "status": "completed",
            "anchorMessageId": anchor_message_id,
            "anchorTurnId": notice.turn_id,
            "sourceCommandId": options.source_command_id,
            "parentSessionId": session_id,
            "targetMessageId": options.target_message_id,
            "restoredFileCount": 0,
            "time": { "start": created, "end": created },
        }],
    });
    Ok(vec![
        message_from_json(hidden)?,
        message_from_json(separator)?,
    ])
}

/// `SELECTION_SIDE_CHAT_BOUNDARY`.
pub const SELECTION_SIDE_CHAT_BOUNDARY: &str = "The preceding conversation was inherited from the parent task for reference only. Do not continue the parent's active work automatically; answer only new questions sent in this side chat. Modify the workspace only when the user explicitly asks you to do so in this side chat.";

/// `buildSelectionSideChatBoundary(runtime, childSessionId, modelSelection)`.
fn build_selection_side_chat_boundary(
    runtime: &AgentRuntime,
    child_session_id: &SessionId,
    model_selection: Option<&ModelSelection>,
) -> Result<MessageWithParts, RuntimeError> {
    let created = now_ms();
    let message_id = create_message_id(None);
    let turn_id = create_turn_id(None);
    let agent = runtime
        .lock()
        .config
        .agent_name
        .clone()
        .unwrap_or_else(|| "zcode-agent".to_string());
    let mut info = json!({
        "id": message_id,
        "sessionID": child_session_id,
        "role": "user",
        "time": { "created": created },
        "agent": agent,
        "synthetic": true,
        "source": "selection_side_chat",
        "visibility": "model-only",
        "semantics": {
            "origin": "system",
            "kind": "system_reminder",
            "source": "selection_side_chat",
            "uiVisibility": "hidden",
            "providerVisibility": "visible",
            "transcriptVisibility": "hidden",
        },
        "anchor": {
            "turnId": turn_id,
            "productTurnId": message_id,
            "orderedMessageIds": [message_id],
            "boundaryMessageId": message_id,
            "origin": "synthetic",
        },
    });
    if let Some(selection) = model_selection {
        info["modelSelection"] =
            serde_json::to_value(clone_model_selection(selection)).unwrap_or(Value::Null);
    }
    message_from_json(json!({
        "info": info,
        "parts": [{
            "id": create_part_id(None),
            "sessionID": child_session_id,
            "messageID": message_id,
            "type": "text",
            "text": SELECTION_SIDE_CHAT_BOUNDARY,
            "synthetic": true,
            "time": { "start": created, "end": created },
            "metadata": Value::Object(build_synthetic_user_notice_part_metadata(
                SyntheticUserMessageSource::SelectionSideChat,
                MessageVisibility::ModelOnly,
                None,
            )),
        }],
    }))
}

/// `withoutSelectionSideChatGoalBoundary(message)`.
fn without_selection_side_chat_goal_boundary(message: &MessageWithParts) -> MessageWithParts {
    let mut next = message.clone();
    let anchor = match &mut next.info {
        MessageInfo::User(info) => info.anchor.as_mut(),
        MessageInfo::Assistant(info) => info.anchor.as_mut(),
    };
    if let Some(anchor) = anchor {
        anchor.goal_boundary = None;
    }
    next
}

/// The options of `commitAtomicConversationFork`.
pub struct CommitAtomicConversationForkOptions<'a> {
    /// `commandFact`.
    pub command_fact: Option<ForkCommandFact>,
    /// `modelSelection`.
    pub model_selection: Option<&'a ModelSelection>,
    /// `forkedSessionId`.
    pub forked_session_id: Option<SessionId>,
    /// `goalBoundary`.
    pub goal_boundary: StableForkGoalBoundaryMetadata,
    /// `initialInput`.
    pub initial_input: Option<ForkInitialInput>,
    /// `messages`.
    pub messages: &'a [MessageWithParts],
    /// `parentSession`.
    pub parent_session: &'a SessionInfo,
    /// `revisionAtDecision`.
    pub revision_at_decision: Option<u64>,
    /// `sourceCommandId`.
    pub source_command_id: &'a str,
    /// `targetMessageId`.
    pub target_message_id: MessageId,
    /// `target`.
    pub target: Option<&'a StableForkTargetMetadata>,
    /// `traceContext`.
    pub trace_context: TraceContext,
    /// `kind` (default `"fork"`).
    pub kind: ForkedSessionKind,
}

/// `commitAtomicConversationFork(runtime, options)`: the whole child (messages, verifier
/// entries, selection and execution state entries, goal, first input, parent command fact) in
/// one `commitForkBundle`.
pub fn commit_atomic_conversation_fork(
    runtime: &AgentRuntime,
    options: CommitAtomicConversationForkOptions<'_>,
) -> Result<WorkspaceForkResult, RuntimeError> {
    let (store, session_id, logger) = {
        let internal = runtime.lock();
        (
            internal.session_store.clone(),
            internal.session_id.clone(),
            internal.logger.clone(),
        )
    };
    let Some(store) =
        store.filter(|store| store.implements(SessionStoreOptionalMethod::CommitForkBundle))
    else {
        return Err(stable_fork_error(
            "Stable fork requires commitForkBundle",
            json!({}),
        ));
    };
    let child_session_id = options
        .forked_session_id
        .clone()
        .unwrap_or_else(|| create_session_id(None));
    let side_chat = options.kind == ForkedSessionKind::SelectionSideChat;
    let current_execution_state = read_runtime_execution_state(runtime);
    let historical_info = options
        .messages
        .iter()
        .rev()
        .find_map(|message| match &message.info {
            MessageInfo::Assistant(info) => Some(info),
            MessageInfo::User(_) => None,
        });
    // The stable fork keeps the historical permission choice; the new entry must not overwrite
    // it with the parent's current permission.
    let execution_state = match historical_info {
        Some(info) if !side_chat => resolve_execution_state(
            &ExecutionStateInput {
                mode: Some(info.mode.clone()),
                plan_enabled: info.plan_enabled,
            },
            None,
        ),
        _ => current_execution_state,
    };
    // The side chat copies no goal target or verifier entries, so the parent messages' goal
    // boundary is dropped before the strict clone; the conversation text stays as model context.
    let source_messages: Vec<MessageWithParts> = if side_chat {
        options
            .messages
            .iter()
            .map(without_selection_side_chat_goal_boundary)
            .collect()
    } else {
        options.messages.to_vec()
    };
    let model_selection =
        resolve_fork_model_selection(runtime, &source_messages, options.model_selection);
    let referenced_entry_ids: Vec<String> = if side_chat {
        Vec::new()
    } else {
        // A `Set` iterates in insertion order: messages first, then the boundary.
        let set = collect_verifier_entry_ids(&source_messages, &options.goal_boundary);
        let mut ordered = Vec::new();
        let mut push = |id: &String| {
            if set.contains(id) && !ordered.contains(id) {
                ordered.push(id.clone());
            }
        };
        for message in &source_messages {
            if let Some(StableForkGoalBoundaryMetadata::Snapshot {
                verification_entry_ids,
                ..
            }) = message_anchor(message).and_then(|anchor| anchor.goal_boundary.as_ref())
            {
                verification_entry_ids.iter().for_each(&mut push);
            }
        }
        if let StableForkGoalBoundaryMetadata::Snapshot {
            verification_entry_ids,
            ..
        } = &options.goal_boundary
        {
            verification_entry_ids.iter().for_each(&mut push);
        }
        ordered
    };
    let all_entries = if referenced_entry_ids.is_empty() {
        Some(Vec::new())
    } else if store.implements(SessionStoreOptionalMethod::SessionEntries) {
        Some(store.session_entries(
            &session_id,
            Some(SESSION_ENTRY_TARGET_COMPLETION_VERIFICATION),
        )?)
    } else {
        None
    };
    let Some(all_entries) = all_entries else {
        return Err(stable_fork_error(
            "Stable fork verifier boundary cannot be loaded",
            json!({}),
        ));
    };
    let entry_by_id: HashMap<&str, &SessionEntryInfo> = all_entries
        .iter()
        .map(|entry| (entry.id.as_str(), entry))
        .collect();
    let mut entries = Vec::with_capacity(referenced_entry_ids.len());
    for id in &referenced_entry_ids {
        let Some(entry) = entry_by_id.get(id.as_str()) else {
            return Err(stable_fork_error(
                "Stable fork verifier boundary references missing entries",
                json!({ "verificationEntryId": id }),
            ));
        };
        entries.push((*entry).clone());
    }
    let goal_snapshots = if side_chat {
        Vec::new()
    } else {
        collect_fork_goal_snapshots(&source_messages, &options.goal_boundary)
    };
    let identities = create_fork_identity_map(CreateForkIdentityMapOptions {
        child_session_id: child_session_id.clone(),
        entries: &entries,
        goal_snapshots: &goal_snapshots,
        messages: &source_messages,
        parent_session_id: session_id.clone(),
    });
    let mut copied_messages = Vec::with_capacity(source_messages.len() + 2);
    for message in &source_messages {
        let next_message_id = identities
            .message_ids
            .get(message.info.id().as_str())
            .cloned()
            .unwrap_or_default();
        let mut info = clone_message_for_fork(
            &message.info,
            &CloneMessageForForkOptions {
                forked_session_id: &child_session_id,
                message_id_map: &identities.message_ids,
                next_message_id: &next_message_id,
                turn_id_map: Some(&identities.turn_ids),
                product_turn_id_map: Some(&identities.product_turn_ids),
                target_id_map: Some(&identities.target_ids),
                verification_entry_id_map: Some(&identities.verifier_entry_ids),
                strict_local_references: true,
            },
        )?;
        let mut parts = Vec::with_capacity(message.parts.len());
        for part in &message.parts {
            let part_id = serde_json::to_value(part)
                .ok()
                .and_then(|value| value.get("id").and_then(Value::as_str).map(str::to_string))
                .unwrap_or_default();
            parts.push(clone_part_for_fork(
                part,
                &ClonePartForForkOptions {
                    forked_session_id: &child_session_id,
                    next_message_id: &next_message_id,
                    next_part_id: identities.part_ids.get(&part_id).map(String::as_str),
                    part_id_map: Some(&identities.part_ids),
                    message_id_map: Some(&identities.message_ids),
                    turn_id_map: Some(&identities.turn_ids),
                    target_id_map: Some(&identities.target_ids),
                    verification_id_map: Some(&identities.verification_ids),
                    tool_call_id_map: Some(&identities.tool_call_ids),
                    strict_local_references: true,
                },
            )?);
        }
        if side_chat {
            // The side screen's inherited history is model reference only; the UI starts blank
            // so it is never mistaken for an ordinary fork.
            let mut value = serde_json::to_value(&info).unwrap_or(Value::Null);
            let semantics = value.get("semantics").cloned().unwrap_or(Value::Null);
            let mut next_semantics = json!({
                "origin": semantics.get("origin").cloned().unwrap_or(json!("migration")),
                "kind": semantics.get("kind").cloned().unwrap_or(json!("system_reminder")),
            });
            if let Some(source) = semantics
                .get("source")
                .filter(|source| source.as_str().is_some_and(|text| !text.is_empty()))
            {
                next_semantics["source"] = source.clone();
            }
            next_semantics["uiVisibility"] = json!("hidden");
            next_semantics["providerVisibility"] = json!("visible");
            next_semantics["transcriptVisibility"] = json!("hidden");
            value["visibility"] = json!("model-only");
            value["semantics"] = next_semantics;
            info = serde_json::from_value(value).map_err(|error| {
                stable_fork_error(
                    &format!("Fork message does not match the message contract: {error}"),
                    json!({}),
                )
            })?;
        }
        copied_messages.push(MessageWithParts { info, parts });
    }
    let mut cloned_entries = Vec::with_capacity(entries.len());
    for entry in &entries {
        cloned_entries.push(clone_verifier_entry_for_atomic_fork(entry, &identities)?.0);
    }
    let model_selection_entry =
        build_model_selection_entry(&child_session_id, model_selection.as_ref());
    if side_chat {
        copied_messages.push(build_selection_side_chat_boundary(
            runtime,
            &child_session_id,
            model_selection.as_ref(),
        )?);
    } else {
        copied_messages.extend(build_atomic_fork_notice(
            runtime,
            BuildAtomicForkNoticeOptions {
                identities: &identities,
                model_selection: model_selection.as_ref(),
                execution_state: Some(execution_state),
                source_command_id: options.source_command_id,
                target_message_id: &options.target_message_id,
            },
        )?);
    }
    let command_fact = match options.command_fact {
        Some(fact) => fact,
        None => {
            let mut metadata = Map::new();
            metadata.insert(
                "forkOrigin".into(),
                json!({
                    "parentSessionId": session_id,
                    "targetMessageId": options.target_message_id,
                }),
            );
            if let Some(target) = options.target {
                metadata.insert(
                    "forkTarget".into(),
                    serde_json::to_value(target).unwrap_or(Value::Null),
                );
            }
            ForkCommandFact {
                parent_session_id: session_id.clone(),
                source_command_id: options.source_command_id.to_string(),
                ack: ForkCommandAck {
                    command_id: options.source_command_id.to_string(),
                    status: AcceptedStatus::default(),
                    revision_at_decision: options.revision_at_decision.unwrap_or(0) as i64,
                    result: if side_chat {
                        ForkCommandResult::CreateSelectionSideSession {
                            session_id: child_session_id.clone(),
                        }
                    } else {
                        ForkCommandResult::ForkAssistant {
                            session_id: child_session_id.clone(),
                        }
                    },
                },
                metadata,
            }
        }
    };
    let goal = match &options.goal_boundary {
        StableForkGoalBoundaryMetadata::Snapshot { target, .. } if !side_chat => Some(ForkGoal {
            source: remap_goal_for_fork(target, &identities)?,
            status: target.status,
        }),
        _ => None,
    };
    let mut copy_messages = Map::new();
    for (source, target) in &identities.message_ids {
        copy_messages.insert(target.clone(), Value::String(source.clone()));
    }
    let mut copy_parts = Map::new();
    for (source, target) in &identities.part_ids {
        copy_parts.insert(target.clone(), Value::String(source.clone()));
    }
    let mut bundle_entries = cloned_entries;
    bundle_entries.push(model_selection_entry);
    bundle_entries.push(build_execution_state_entry(
        &child_session_id,
        &execution_state,
        now_ms(),
    ));
    let committed_child = store.commit_fork_bundle(&ForkCommitBundle {
        child: build_forked_session_input(
            runtime,
            options.parent_session,
            &child_session_id,
            options.kind,
        ),
        messages: copied_messages,
        entries: bundle_entries,
        copy_sources: Some(ForkCopySources {
            messages: copy_messages,
            parts: copy_parts,
        }),
        goal,
        initial_input: options.initial_input,
        command_fact,
    })?;
    let forked_session_id = committed_child.id;
    if !side_chat {
        let forked_event = create_event(
            runtime,
            SessionEventType::SessionForked,
            json!({
                "originalSessionId": session_id,
                "forkedSessionId": forked_session_id,
                "forkPoint": options.messages.len(),
                "targetMessageId": options.target_message_id,
                "restoredFileCount": 0,
                "strategy": RewindStrategy::ForkRequired,
            }),
            &options.trace_context,
        );
        if let Err(error) = append_event(runtime, forked_event, &options.trace_context)
            && let Some(logger) = &logger
        {
            logger.warn(
                "Parent fork event append failed after durable fork commit",
                Some(&trace_log_context(
                    &options.trace_context,
                    json!({
                        "error": error.to_string(),
                        "event": "session.fork.parent_event.failed_after_commit",
                        "forkedSessionId": forked_session_id,
                        "module": "core.runtime",
                        "parentSessionId": session_id,
                    }),
                )),
            );
        }
    }
    let count = options.messages.len();
    Ok(WorkspaceForkResult {
        checkpoint: None,
        copied_message_count: count as u64,
        response: if side_chat {
            format!("Created selection side chat {forked_session_id}.")
        } else {
            format!(
                "Forked session {forked_session_id} from message {}: copied {count} messages.",
                options.target_message_id
            )
        },
        forked_session_id,
        parent_session_id: session_id,
        target_message_id: options.target_message_id,
        target_checkpoint_id: None,
        restored_files: Vec::new(),
    })
}

/// `createSelectionSideConversation(options)`: the side screen starts from the parent active
/// transcript's stable persisted boundary; while a turn runs only its committed real-user
/// input is kept. Goal, queue and blocking run state are not copied.
pub fn create_selection_side_conversation(
    runtime: &AgentRuntime,
    options: SelectionSideChatCreateOptions,
) -> Result<WorkspaceForkResult, RuntimeError> {
    if options.source_command_id.trim().is_empty() {
        return Err(stable_fork_error(
            "Selection side chat sourceCommandId must not be empty",
            json!({}),
        ));
    }
    let (store, session_id, active_turn_id, root_trace_context) = {
        let internal = runtime.lock();
        (
            internal.session_store.clone(),
            internal.session_id.clone(),
            internal
                .active_turn
                .as_ref()
                .map(|turn| turn.turn_id.clone()),
            internal.root_trace_context.clone(),
        )
    };
    let Some(store) =
        store.filter(|store| store.implements(SessionStoreOptionalMethod::CommitForkBundle))
    else {
        return Err(stable_fork_error(
            "Selection side chat requires commitForkBundle",
            json!({}),
        ));
    };
    let Some(parent_session) = store.get_session(&session_id)? else {
        return Err(stable_fork_error(
            &format!("Session not found: {session_id}"),
            json!({}),
        ));
    };
    let parent_messages = store.messages(&session_id)?;
    let active_messages = fork_source_messages_for_session(&parent_messages, &parent_session);
    let history = selection_side_chat_history_messages(&active_messages, active_turn_id.as_deref());
    let target_message_id = history
        .last()
        .map(|message| message.info.id().clone())
        .unwrap_or_else(|| create_message_id(None));
    commit_atomic_conversation_fork(
        runtime,
        CommitAtomicConversationForkOptions {
            command_fact: None,
            model_selection: options.model_selection.as_ref(),
            forked_session_id: None,
            goal_boundary: StableForkGoalBoundaryMetadata::None,
            initial_input: None,
            messages: &history,
            parent_session: &parent_session,
            revision_at_decision: options.revision_at_decision,
            source_command_id: &options.source_command_id,
            target_message_id,
            target: None,
            trace_context: options.trace_context.unwrap_or(root_trace_context),
            kind: ForkedSessionKind::SelectionSideChat,
        },
    )
}

/// `selectionSideChatHistoryMessages(activeMessages, activeTurnId?)`.
pub fn selection_side_chat_history_messages(
    active_messages: &[MessageWithParts],
    active_turn_id: Option<&str>,
) -> Vec<MessageWithParts> {
    let Some(active_turn_id) = active_turn_id.filter(|id| !id.is_empty()) else {
        return active_messages.to_vec();
    };
    let active_user_index = active_messages.iter().position(|message| {
        matches!(message.info, MessageInfo::User(_))
            && message_anchor(message).is_some_and(|anchor| {
                anchor.turn_id.as_deref() == Some(active_turn_id)
                    && anchor.origin == Some(MessageAnchorOrigin::RealUser)
            })
    });
    if let Some(index) = active_user_index {
        return active_messages[..=index].to_vec();
    }
    match active_messages.iter().position(|message| {
        message_anchor(message).and_then(|anchor| anchor.turn_id.as_deref()) == Some(active_turn_id)
    }) {
        Some(start) => active_messages[..start].to_vec(),
        None => active_messages.to_vec(),
    }
}

/// The parent session and its fork source messages, the shared head of the two V4 entries.
fn load_fork_parent(
    runtime: &AgentRuntime,
    missing_store_message: &str,
) -> Result<(SessionInfo, Vec<MessageWithParts>, TraceContext), RuntimeError> {
    let (store, session_id, root_trace_context) = {
        let internal = runtime.lock();
        (
            internal.session_store.clone(),
            internal.session_id.clone(),
            internal.root_trace_context.clone(),
        )
    };
    let Some(store) =
        store.filter(|store| store.implements(SessionStoreOptionalMethod::CommitForkBundle))
    else {
        return Err(stable_fork_error(missing_store_message, json!({})));
    };
    let Some(parent_session) = store.get_session(&session_id)? else {
        return Err(stable_fork_error(
            &format!("Session not found: {session_id}"),
            json!({}),
        ));
    };
    let parent_messages = store.messages(&session_id)?;
    let active_messages = fork_source_messages_for_session(&parent_messages, &parent_session);
    Ok((parent_session, active_messages, root_trace_context))
}

/// `forkStableConversationAtMessage(options)`: the V4 running stable fork, a pure transcript
/// copy that neither reads nor restores a workspace checkpoint.
pub fn fork_stable_conversation_at_message(
    runtime: &AgentRuntime,
    options: StableConversationForkOptions,
) -> Result<WorkspaceForkResult, RuntimeError> {
    if options.source_command_id.trim().is_empty() {
        return Err(stable_fork_error(
            "Stable fork sourceCommandId must not be empty",
            json!({}),
        ));
    }
    let (parent_session, active_messages, root_trace_context) =
        load_fork_parent(runtime, "Stable fork requires commitForkBundle")?;
    let history = stable_fork_history_messages(&active_messages, &options.target)?;
    commit_atomic_conversation_fork(
        runtime,
        CommitAtomicConversationForkOptions {
            command_fact: None,
            model_selection: options.model_selection.as_ref(),
            forked_session_id: options.forked_session_id,
            goal_boundary: options.goal_boundary,
            initial_input: None,
            messages: &history,
            parent_session: &parent_session,
            revision_at_decision: options.revision_at_decision,
            source_command_id: &options.source_command_id,
            target_message_id: options.target.boundary_message_id.clone(),
            target: Some(&options.target),
            trace_context: options.trace_context.unwrap_or(root_trace_context),
            kind: ForkedSessionKind::Fork,
        },
    )
}

/// `forkConversationBeforeMessage(options)`: a compact-covered edit copies the active
/// conversation prefix before the target real user input.
pub fn fork_conversation_before_message(
    runtime: &AgentRuntime,
    options: ConversationBeforeInputForkOptions,
) -> Result<WorkspaceForkResult, RuntimeError> {
    let (parent_session, active_messages, root_trace_context) =
        load_fork_parent(runtime, "Fork requires a session adapter")?;
    let prefix = conversation_history_before_input(&active_messages, &options.target_message_id)?;
    commit_atomic_conversation_fork(
        runtime,
        CommitAtomicConversationForkOptions {
            command_fact: Some(options.command_fact),
            model_selection: options.model_selection.as_ref(),
            forked_session_id: options.forked_session_id,
            goal_boundary: options.goal_boundary,
            initial_input: options.initial_input,
            messages: &prefix,
            parent_session: &parent_session,
            revision_at_decision: None,
            source_command_id: &options.source_command_id,
            target_message_id: options.target_message_id,
            target: None,
            trace_context: options.trace_context.unwrap_or(root_trace_context),
            kind: ForkedSessionKind::Fork,
        },
    )
}

/// `stableForkHistoryMessages(activeMessages, target)`: the active transcript before the
/// resolver's segment plus the segment itself, which must be contiguous on the active branch
/// and end at a completed assistant message.
pub fn stable_fork_history_messages(
    active_messages: &[MessageWithParts],
    target: &StableForkTargetMetadata,
) -> Result<Vec<MessageWithParts>, RuntimeError> {
    let ordered = &target.ordered_message_ids;
    if ordered.last() != Some(&target.boundary_message_id) {
        return Err(stable_fork_error(
            "Stable fork target has an invalid boundary",
            json!({ "boundaryMessageId": target.boundary_message_id }),
        ));
    }
    if ordered.iter().collect::<HashSet<_>>().len() != ordered.len() {
        return Err(stable_fork_error(
            "Stable fork target contains duplicate message ids",
            json!({}),
        ));
    }
    // `new Map(entries)`: a later duplicate id wins.
    let index_by_id: HashMap<&str, usize> = active_messages
        .iter()
        .enumerate()
        .map(|(index, message)| (message.info.id().as_str(), index))
        .collect();
    let Some(&segment_start_index) = index_by_id.get(ordered[0].as_str()) else {
        return Err(stable_fork_error(
            "Stable fork target is not an active transcript segment",
            json!({ "messageId": ordered[0] }),
        ));
    };
    for (offset, message_id) in ordered.iter().enumerate() {
        let actual = active_messages.get(segment_start_index + offset);
        if actual.map(|message| message.info.id()) != Some(message_id) {
            return Err(stable_fork_error(
                "Stable fork target is not a contiguous active transcript segment",
                json!({ "messageId": message_id }),
            ));
        }
    }
    let end = segment_start_index + ordered.len();
    let completed_assistant = matches!(
        &active_messages[end - 1].info,
        MessageInfo::Assistant(info) if info.error.is_none()
    );
    if !completed_assistant {
        return Err(stable_fork_error(
            "Stable fork boundary is not a completed assistant message",
            json!({ "boundaryMessageId": target.boundary_message_id }),
        ));
    }
    Ok(active_messages[..end].to_vec())
}

#[cfg(test)]
mod tests {
    //! Expected values from `lanes/t13/fork_rewind_probe.ts` (`hist*`, `side*`,
    //! `identity*`), which runs the original's exported functions on the same transcripts.

    use serde_json::{Value, json};

    use super::*;
    use crate::runtime::agent_runtime::test_support::test_session_id;
    use crate::runtime::methods::stable_fork_boundary::tests::{assistant_info, user_info};

    fn message(info: MessageInfo) -> MessageWithParts {
        MessageWithParts {
            info,
            parts: Vec::new(),
        }
    }

    fn transcript() -> Vec<MessageWithParts> {
        vec![
            message(user_info("u1", None)),
            message(assistant_info("a1", true, None, None)),
            message(user_info("u2", None)),
            message(assistant_info(
                "a2",
                true,
                Some(json!({ "sourceCommandId": "c1" })),
                None,
            )),
        ]
    }

    fn ids(messages: &[MessageWithParts]) -> Vec<String> {
        messages
            .iter()
            .map(|message| message.info.id().clone())
            .collect()
    }

    fn hist(ordered: &[&str], boundary: &str, list: &[MessageWithParts]) -> Value {
        let target = StableForkTargetMetadata {
            product_turn_id: "p".to_string(),
            transcript_turn_id: "t".to_string(),
            ordered_message_ids: ordered.iter().map(|id| id.to_string()).collect(),
            boundary_message_id: boundary.to_string(),
        };
        match stable_fork_history_messages(list, &target) {
            Ok(messages) => json!(ids(&messages)),
            Err(error) => json!(format!("error: {error}")),
        }
    }

    #[test]
    fn stable_fork_history_matches_the_original() {
        let list = transcript();
        assert_eq!(
            hist(&["u2", "a2"], "a2", &list),
            json!(["u1", "a1", "u2", "a2"])
        );
        let cases = [
            (vec![], "a2", "Stable fork target has an invalid boundary"),
            (
                vec!["u2", "a2"],
                "u2",
                "Stable fork target has an invalid boundary",
            ),
            (
                vec!["a2", "a2"],
                "a2",
                "Stable fork target contains duplicate message ids",
            ),
            (
                vec!["zz", "a2"],
                "a2",
                "Stable fork target is not an active transcript segment",
            ),
            (
                vec!["u1", "a2"],
                "a2",
                "Stable fork target is not a contiguous active transcript segment",
            ),
            (
                vec!["a1", "u2"],
                "u2",
                "Stable fork boundary is not a completed assistant message",
            ),
        ];
        for (ordered, boundary, expected) in cases {
            assert_eq!(
                hist(&ordered, boundary, &list),
                json!(format!("error: {expected}")),
                "{ordered:?}"
            );
        }
        let mut with_error = list[..3].to_vec();
        with_error.push(message(assistant_info(
            "a3",
            true,
            None,
            Some(json!({ "name": "UnknownError", "data": { "message": "x" } })),
        )));
        assert_eq!(
            hist(&["u2", "a3"], "a3", &with_error),
            json!("error: Stable fork boundary is not a completed assistant message")
        );
    }

    #[test]
    fn side_chat_history_matches_the_original() {
        let side = vec![
            message(user_info(
                "u1",
                Some(json!({ "turnId": "T1", "origin": "realUser" })),
            )),
            message(assistant_info(
                "a1",
                true,
                Some(json!({ "turnId": "T1" })),
                None,
            )),
            message(user_info(
                "u2",
                Some(json!({ "turnId": "T2", "origin": "realUser" })),
            )),
            message(assistant_info(
                "a2",
                false,
                Some(json!({ "turnId": "T2" })),
                None,
            )),
            message(assistant_info(
                "a3",
                false,
                Some(json!({ "turnId": "T3" })),
                None,
            )),
        ];
        let run = |turn: Option<&str>| ids(&selection_side_chat_history_messages(&side, turn));
        assert_eq!(run(None), ["u1", "a1", "u2", "a2", "a3"]);
        assert_eq!(run(Some("T2")), ["u1", "a1", "u2"]);
        assert_eq!(run(Some("T3")), ["u1", "a1", "u2", "a2"]);
        assert_eq!(run(Some("T9")), ["u1", "a1", "u2", "a2", "a3"]);
    }

    fn sorted_keys(map: &HashMap<String, String>) -> Vec<String> {
        let mut keys: Vec<String> = map.keys().cloned().collect();
        keys.sort();
        keys
    }

    #[test]
    fn identity_map_keys_match_the_original() {
        let session = test_session_id();
        let parts: Vec<MessagePart> = serde_json::from_value(json!([
            { "id": "p1", "sessionID": session, "messageID": "a1", "type": "text", "text": "x" },
            { "id": "p3", "sessionID": session, "messageID": "a1", "type": "timeline",
              "timelineType": "goal_verification", "display": "worklog", "status": "completed",
              "anchorMessageId": "a1", "anchorTurnId": "T2", "targetId": "tg1",
              "verificationId": "v1", "time": { "start": 1, "end": 2 } },
        ]))
        .expect("parts parse");
        let messages = vec![
            message(user_info(
                "u1",
                Some(json!({ "turnId": "T1", "productTurnId": "u1" })),
            )),
            MessageWithParts {
                info: assistant_info(
                    "a1",
                    true,
                    Some(json!({ "turnId": "T1", "productTurnId": "P9" })),
                    None,
                ),
                parts,
            },
        ];
        let entries: Vec<SessionEntryInfo> = serde_json::from_value(json!([{
            "id": "e1", "sessionID": session, "type": "x", "time": { "created": 1, "updated": 1 },
            "data": { "payload": { "verificationId": "v2", "anchorTurnId": "T3" } },
        }]))
        .expect("entries parse");
        let goal: SessionGoal = serde_json::from_value(json!({
            "sessionID": session, "targetID": "tg2", "objective": "o", "summaryTitle": null,
            "status": "active", "tokenBudget": null, "tokensUsed": 0, "timeUsedSeconds": 0,
            "time": { "created": 1, "updated": 1 },
        }))
        .expect("goal parses");
        let map = create_fork_identity_map(CreateForkIdentityMapOptions {
            child_session_id: "ses_child".to_string(),
            entries: &entries,
            goal_snapshots: &[goal],
            messages: &messages,
            parent_session_id: session,
        });
        assert_eq!(sorted_keys(&map.message_ids), ["a1", "u1"]);
        assert_eq!(sorted_keys(&map.part_ids), ["p1", "p3"]);
        assert_eq!(sorted_keys(&map.turn_ids), ["T1", "T2", "T3"]);
        assert_eq!(sorted_keys(&map.product_turn_ids), ["P9", "u1"]);
        assert_eq!(sorted_keys(&map.target_ids), ["tg1", "tg2"]);
        assert_eq!(sorted_keys(&map.verifier_entry_ids), ["e1"]);
        assert_eq!(sorted_keys(&map.verification_ids), ["v1", "v2"]);
        assert!(map.tool_call_ids.is_empty());
        assert_eq!(map.product_turn_ids.get("u1"), map.message_ids.get("u1"));
        assert_eq!(map.notice.product_turn_id, map.notice.hidden_message_id);
        assert!(map.target_ids["tg1"].starts_with("fork_target_"));
        assert!(map.verification_ids["v1"].starts_with("fork_verify_"));
        assert!(map.verifier_entry_ids["e1"].starts_with("fork_goal_verify_"));
    }
}
