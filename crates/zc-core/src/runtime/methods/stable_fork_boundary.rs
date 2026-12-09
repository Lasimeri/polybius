//! Port of `apps/zcode-cli/packages/core/src/runtime/methods/stable-fork-boundary.ts` (155 lines),
//! whole: `persistStableForkCompletionBoundary` with its three helpers.
//!
//! The original's optional-method tests `typeof store.readTarget === "function"` and
//! `store.sessionEntries` are `SessionStorePort::implements` here.

use serde_json::Value;
use zc_contracts::interfaces::session_store_port::{
    MessageInfo, MessageProjectionAnchor, SESSION_ENTRY_TARGET_COMPLETION_VERIFICATION,
    SessionEntryInfo, SessionStoreOptionalMethod, StableForkGoalBoundaryMetadata,
};
use zc_contracts::interfaces::shared::MessageId;
use zc_contracts::tools::target::SessionGoal;
use zc_contracts::tracing::tracer::TraceContext;
use zc_json::Maybe;

use crate::runtime::agent_runtime::AgentRuntime;
use crate::runtime::types::RuntimeError;

/// `VerificationEntryPayload`.
#[derive(Debug, Clone, Default, PartialEq)]
struct VerificationEntryPayload {
    anchor_assistant_message_id: Option<String>,
    target_id: Option<String>,
}

/// The `input` of [`persist_stable_fork_completion_boundary`].
#[derive(Debug, Clone)]
pub struct PersistStableForkCompletionBoundaryInput {
    /// `boundaryMessageId`.
    pub boundary_message_id: MessageId,
    /// `startMessageId`.
    pub start_message_id: MessageId,
    /// `historyRoundCount`.
    pub history_round_count: i64,
    /// `traceContext`.
    pub trace_context: TraceContext,
}

fn is_completed_assistant(info: &MessageInfo) -> bool {
    match info {
        MessageInfo::Assistant(info) => info.error.is_none() && info.time.completed.is_some(),
        MessageInfo::User(_) => false,
    }
}

/// `persistStableForkCompletionBoundary(runtime, input)`: before TurnComplete becomes visible
/// to subscribers, pins the history facts a fork needs onto the final assistant message.
/// `productTurnId` belongs to the bootstrap projection domain; only the raw message segment
/// that core owns is pinned here, and the resolver fills `productTurnId` from the projection
/// candidate (core must not copy the `~qN` algorithm).
pub fn persist_stable_fork_completion_boundary(
    runtime: &AgentRuntime,
    input: PersistStableForkCompletionBoundaryInput,
) -> Result<(), RuntimeError> {
    let (store, session_id) = {
        let internal = runtime.lock();
        (internal.session_store.clone(), internal.session_id.clone())
    };
    let Some(store) = store else {
        return Ok(());
    };

    let messages = store.messages(&session_id)?;
    let boundary_index = messages.iter().rposition(|message| {
        message.info.id() == &input.boundary_message_id && is_completed_assistant(&message.info)
    });
    let start_index = boundary_index.and_then(|boundary_index| {
        messages[..=boundary_index]
            .iter()
            .rposition(|message| message.info.id() == &input.start_message_id)
    });
    let (Some(boundary_index), Some(start_index)) = (boundary_index, start_index) else {
        // Compatible with old adapters and test doubles that implement only part of
        // SessionStorePort, and with transcripts rewritten by edit or rewind before the turn
        // closed. Without the exact segment no pseudo anchor is written; the resolver still
        // decides by the legacy unambiguous rules.
        return Ok(());
    };
    let boundary = &messages[boundary_index];
    let MessageInfo::Assistant(boundary_info) = &boundary.info else {
        return Ok(());
    };

    let ordered_message_ids: Vec<MessageId> = messages[start_index..=boundary_index]
        .iter()
        .map(|message| message.info.id().clone())
        .collect();
    let prefix_message_ids: Vec<&str> = messages[..=boundary_index]
        .iter()
        .map(|message| message.info.id().as_str())
        .collect();
    let target = if store.implements(SessionStoreOptionalMethod::ReadTarget) {
        store.read_target(&session_id)?
    } else {
        None
    };
    let goal_boundary = match target {
        Some(target) => StableForkGoalBoundaryMetadata::Snapshot {
            verification_entry_ids: verification_entry_ids_at_boundary(
                runtime,
                &target,
                &prefix_message_ids,
            )?,
            target: Box::new(stable_goal_snapshot(&target)),
        },
        None => StableForkGoalBoundaryMetadata::None,
    };

    let mut anchor: MessageProjectionAnchor = boundary_info.anchor.clone().unwrap_or_default();
    if let Some(turn_id) = input
        .trace_context
        .turn_id
        .as_ref()
        .filter(|turn_id| !turn_id.is_empty())
    {
        anchor.turn_id = Some(turn_id.clone());
    }
    anchor.history_round_count = Some(input.history_round_count);
    anchor.ordered_message_ids = Some(ordered_message_ids);
    anchor.boundary_message_id = Some(input.boundary_message_id);
    anchor.goal_boundary = Some(goal_boundary);
    let mut info = boundary_info.clone();
    info.anchor = Some(anchor);
    store.save_message(&MessageInfo::Assistant(info), None)?;
    Ok(())
}

/// `stableGoalSnapshot(target)`: the active run fields are the parent's transient execution
/// right, not state a child inherits. The production adapter's `cloneTargetForFork` clears
/// them too; the anchor clears them first so queries and diagnostics do not read the history
/// as still running.
fn stable_goal_snapshot(target: &SessionGoal) -> SessionGoal {
    SessionGoal {
        active_input_id: Maybe::Null,
        active_run_started_at_ms: Maybe::Null,
        active_run_last_seen_at_ms: Maybe::Null,
        time: target.time,
        ..target.clone()
    }
}

/// `verificationEntryIdsAtBoundary(runtime, target, prefixMessageIds)`.
fn verification_entry_ids_at_boundary(
    runtime: &AgentRuntime,
    target: &SessionGoal,
    prefix_message_ids: &[&str],
) -> Result<Vec<String>, RuntimeError> {
    let (store, session_id) = {
        let internal = runtime.lock();
        (internal.session_store.clone(), internal.session_id.clone())
    };
    let Some(store) =
        store.filter(|store| store.implements(SessionStoreOptionalMethod::SessionEntries))
    else {
        // With a goal but no readable verifier ledger an empty boundary must not be faked, or
        // the child may silently lose the verifiers before the fork point. An explicit failure
        // stops TurnComplete/canFork from being published before the authoritative anchor.
        return Ok(Vec::new());
    };
    let entries = store.session_entries(
        &session_id,
        Some(SESSION_ENTRY_TARGET_COMPLETION_VERIFICATION),
    )?;
    Ok(entries
        .into_iter()
        .filter_map(|entry| {
            let payload = verification_entry_payload(&entry)?;
            if payload.target_id.as_deref() != Some(target.target_id.as_str()) {
                return None;
            }
            if let Some(anchor) = payload
                .anchor_assistant_message_id
                .as_deref()
                .filter(|anchor| !anchor.is_empty())
                && !prefix_message_ids.contains(&anchor)
            {
                return None;
            }
            Some(entry.id)
        })
        .collect())
}

/// `verificationEntryPayload(entry)`: the string `targetId` and `anchorAssistantMessageId` of
/// `entry.data.payload`, or `None` when either level is not a plain object.
fn verification_entry_payload(entry: &SessionEntryInfo) -> Option<VerificationEntryPayload> {
    let Value::Object(data) = &entry.data else {
        return None;
    };
    let Some(Value::Object(record)) = data.get("payload") else {
        return None;
    };
    Some(VerificationEntryPayload {
        target_id: record
            .get("targetId")
            .and_then(Value::as_str)
            .map(str::to_string),
        anchor_assistant_message_id: record
            .get("anchorAssistantMessageId")
            .and_then(Value::as_str)
            .map(str::to_string),
    })
}
