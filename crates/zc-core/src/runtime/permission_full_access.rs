//! Port of `apps/zcode-cli/packages/core/src/runtime/permission-full-access.ts` (110 lines).
//!
//! Full access changes only the current task; the receipt fixes the target set, so a failed
//! publication cannot re-capture a later queue.
//!
//! The original's `appliedGrants` (a `WeakMap<AgentRuntimeInternal, Set<string>>`) is the field
//! `applied_permission_grants` of the runtime's own state (internal.rs), so it lives and dies
//! with that runtime.

use std::collections::HashSet;
use std::sync::Arc;

use serde_json::{Value, json};
use zc_contracts::events::session_events::{SessionEvent, SessionEventType};
use zc_contracts::interfaces::permission_full_access::{
    PERMISSION_FULL_ACCESS_ENTRY, PermissionFullAccessReceipt,
    permission_full_access_receipt_schema,
};
use zc_contracts::interfaces::session_port::{CollaborationMode, IntentMode};
use zc_contracts::interfaces::session_store_port::{
    CommitPermissionFullAccessInput, EntryTime, SessionEntryInfo, SessionStoreOptionalMethod,
};
use zc_rt::CancelToken;
use zc_shared::execution_state::{ExecutionPermissionMode, ExecutionState};

use super::agent_runtime::AgentRuntime;
use super::execution_state::{build_execution_state_entry, read_runtime_execution_state};
use super::methods::events::{append_event, create_event, notify_event_sinks};
use super::methods::message_persistence::rebuild_projection;
use super::permission_grant_recovery::{
    UnpublishedPermissionGrant, recover_pending_permission_grant,
    unpublished_permission_grants_delete, unpublished_permission_grants_get,
    unpublished_permission_grants_set,
};
use super::types::RuntimeError;

/// `grantPermissionFullAccess(interactionId, signal?)`.
pub fn grant_permission_full_access(
    runtime: &AgentRuntime,
    interaction_id: &str,
    signal: Option<&CancelToken>,
) -> Result<String, RuntimeError> {
    let session_store = {
        let guard = runtime.lock();
        let store = guard
            .session_store
            .clone()
            .filter(|store| {
                store.implements(SessionStoreOptionalMethod::CommitPermissionFullAccess)
            })
            .ok_or_else(|| RuntimeError::new("Full access is unsupported"))?;
        if guard.permission_full_access_pending == Some(true)
            || !guard.pending_input_reservations.is_empty()
            || guard.pending_input_drains.is_some_and(|drains| drains != 0)
        {
            return Err(RuntimeError::new("Queue mutation is busy; retry approval"));
        }
        store
    };
    if let Some(unpublished) = unpublished_permission_grants_get(runtime)
        && unpublished.interaction_id != interaction_id
    {
        recover_pending_permission_grant(runtime)?;
    }
    runtime.lock().permission_full_access_pending = Some(true);
    let result = grant_inner(runtime, &session_store, interaction_id, signal);
    runtime.lock().permission_full_access_pending = Some(false);
    result
}

fn grant_inner(
    runtime: &AgentRuntime,
    session_store: &Arc<dyn zc_contracts::interfaces::session_store_port::SessionStorePort>,
    interaction_id: &str,
    signal: Option<&CancelToken>,
) -> Result<String, RuntimeError> {
    if let Some(signal) = signal {
        signal.check()?;
    }
    let (session_id, root_trace_context, now) = {
        let guard = runtime.lock();
        (
            guard.session_id.clone(),
            guard.root_trace_context.clone(),
            guard.now.clone(),
        )
    };
    let receipt_id = format!("{session_id}:permission-full-access:{interaction_id}");
    // `sessionEntries?.(...)`: an absent optional method gives `undefined`.
    let entries = if session_store.implements(SessionStoreOptionalMethod::SessionEntries) {
        Some(session_store.session_entries(&session_id, Some(PERMISSION_FULL_ACCESS_ENTRY))?)
    } else {
        None
    };
    let saved = entries
        .as_ref()
        .and_then(|entries| entries.iter().find(|entry| entry.id == receipt_id));
    let event: SessionEvent = if let Some(saved) = saved {
        let parsed = zc_schema::zod3::parse(&permission_full_access_receipt_schema(), &saved.data)
            .map_err(|error| RuntimeError::named("ZodError", error.to_string()))?;
        let data: PermissionFullAccessReceipt =
            serde_json::from_value(parsed).map_err(|error| RuntimeError::new(error.to_string()))?;
        if data.event.session_id != session_id || data.interaction_id != interaction_id {
            return Err(RuntimeError::new("Permission receipt scope mismatch"));
        }
        serde_json::from_value(
            serde_json::to_value(&data.event)
                .map_err(|error| RuntimeError::new(error.to_string()))?,
        )
        .map_err(|error| RuntimeError::new(error.to_string()))?
    } else {
        let projection = rebuild_projection(runtime)?;
        let queue_item_ids: Vec<String> = projection
            .pending_steer_inputs
            .iter()
            .map(|item| item.pending_input_id.clone())
            .collect();
        let previous = read_runtime_execution_state(runtime);
        let next = ExecutionState {
            mode: ExecutionPermissionMode::Yolo,
            plan_enabled: previous.plan_enabled,
        };
        let event = create_event(
            runtime,
            SessionEventType::SessionModeChanged,
            json!({
                "mode": next.mode.as_str(),
                "planEnabled": next.plan_enabled,
                "previousMode": previous.mode.as_str(),
                "previousPlanEnabled": previous.plan_enabled,
                "source": "command",
                "permissionGrant": {
                    "interactionId": interaction_id,
                    "queueItemIds": queue_item_ids,
                },
            }),
            &root_trace_context,
        );
        if let Some(signal) = signal {
            signal.check()?;
        }
        let event_value =
            serde_json::to_value(&event).map_err(|error| RuntimeError::new(error.to_string()))?;
        let created = now();
        let fallback_cancel = CancelToken::new();
        session_store.commit_permission_full_access(
            &CommitPermissionFullAccessInput {
                session_id: session_id.clone(),
                queue_item_ids,
                execution: build_execution_state_entry(&session_id, &next, created),
                receipt: SessionEntryInfo {
                    id: receipt_id,
                    session_id: session_id.clone(),
                    type_: PERMISSION_FULL_ACCESS_ENTRY.to_string(),
                    touch_session: Some(false),
                    time: EntryTime {
                        created,
                        updated: created,
                    },
                    data: json!({ "interactionId": interaction_id, "event": event_value }),
                },
            },
            signal.unwrap_or(&fallback_cancel),
        )?;
        event
    };
    let payload = &event.payload;
    let weak = runtime.weak();
    let recover_id = interaction_id.to_string();
    unpublished_permission_grants_set(
        runtime,
        UnpublishedPermissionGrant {
            interaction_id: interaction_id.to_string(),
            recover: Arc::new(move || match weak.upgrade() {
                Some(runtime) => grant_permission_full_access(&runtime, &recover_id, None),
                None => Err(RuntimeError::new("the runtime is gone")),
            }),
        },
    );
    let ids: HashSet<String> = payload
        .pointer("/permissionGrant/queueItemIds")
        .and_then(Value::as_array)
        .map(|items| {
            items
                .iter()
                .filter_map(|item| item.as_str().map(str::to_string))
                .collect()
        })
        .unwrap_or_default();
    // The transaction is committed: memory and projection publication must finish even if the
    // transport is cancelled afterwards, never half a grant.
    let already_applied = runtime
        .lock()
        .applied_permission_grants
        .contains(interaction_id);
    if !already_applied {
        let mode = payload
            .get("mode")
            .cloned()
            .and_then(|mode| serde_json::from_value::<CollaborationMode>(mode).ok());
        let plan_enabled = payload.get("planEnabled").and_then(Value::as_bool);
        {
            let mut guard = runtime.lock();
            guard.last_permission_grant_id = Some(interaction_id.to_string());
            guard.config.mode = mode;
            guard.config.plan_enabled = plan_enabled;
            if let Some(active_turn) = guard.active_turn.as_mut() {
                for item in active_turn.pending_inputs.iter_mut() {
                    if ids.contains(&item.id)
                        && let Some(intent) = item.intent.as_mut()
                    {
                        intent.mode = Some(IntentMode::Yolo);
                    }
                }
            }
            guard
                .applied_permission_grants
                .insert(interaction_id.to_string());
        }
    }
    let event_store = runtime.lock().event_store.clone();
    let existing = event_store
        .get_events(&session_id)?
        .into_iter()
        .find(|item| item.id == event.id);
    let event_id = event.id.clone();
    match existing {
        Some(existing) => notify_event_sinks(runtime, &existing, &root_trace_context)?,
        None => append_event(runtime, event, &root_trace_context)?,
    }
    unpublished_permission_grants_delete(runtime);
    Ok(event_id.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::runtime::agent_runtime::test_support::test_runtime;
    use crate::runtime::types::AgentRuntimeConfig;

    // Pinned by lanes/t5/permission_full_access_probe.ts (run 2026-12-21): `no_store error
    // "Full access is unsupported"`.
    #[test]
    fn a_runtime_without_a_session_store_refuses_full_access() {
        let runtime = test_runtime(AgentRuntimeConfig::default());
        let error = grant_permission_full_access(&runtime, "i-1", None)
            .expect_err("no store has commitPermissionFullAccess");
        assert_eq!(error.message(), "Full access is unsupported");
        assert_eq!(runtime.lock().permission_full_access_pending, None);
    }

    // The original's `WeakMap` entry belongs to one runtime object: a runtime built after
    // another one is gone starts with no applied ids, whatever address it gets.
    #[test]
    fn two_runtimes_built_one_after_the_other_do_not_share_applied_ids() {
        let first = test_runtime(AgentRuntimeConfig::default());
        first
            .lock()
            .applied_permission_grants
            .insert("i-1".to_string());
        assert!(first.lock().applied_permission_grants.contains("i-1"));
        drop(first);
        for _ in 0..8 {
            let next = test_runtime(AgentRuntimeConfig::default());
            assert!(next.lock().applied_permission_grants.is_empty());
        }
        let a = test_runtime(AgentRuntimeConfig::default());
        let b = test_runtime(AgentRuntimeConfig::default());
        a.lock().applied_permission_grants.insert("i-2".to_string());
        assert!(b.lock().applied_permission_grants.is_empty());
    }
}
