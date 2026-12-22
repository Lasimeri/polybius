//! Port of `apps/zcode-cli/packages/tui/src/app-session-event-handler.ts`: the entry pipeline of
//! session events into the TUI's state: session gate, then deduplication, then the reducer.
//!
//! `SessionEventApplierInput` (the handlers plus the copy, `getMainSessionId`, `setLastEvent`,
//! `observeSessionEvent`) is the trait [`SessionEventApplierInput`] over
//! [`SessionEventHandlers`]. The set of applied event ids (a JavaScript `Set`, which keeps
//! insertion order) is [`AppliedSessionEventIds`]. The React hooks `useSessionEventApplier` and
//! `useSessionEventSubscription` (a ref holding the set, a callback, an effect that subscribes)
//! are not carried: [`SessionEventApplier`] is the applier with its set, and the host subscribes
//! it to its event source.

use std::collections::{HashSet, VecDeque};

use zc_contracts::events::session_events::SessionEvent;
use zc_i18n::types::TuiCopy;

use crate::app_events::{SessionEventHandlers, apply_session_event_to_state};
use crate::app_subagent_events::is_subagent_tool_mirror;
use crate::state::describe_session_event;

/// The memory window of applied event ids.
///
/// Why: the cross-turn subscription and the per-turn `onEvent` deliver the **same** event. The
/// workflow mirror is immune to a double delivery, the transcript is not (`assistant_message`
/// appends unconditionally, so the reply would show twice). Bounded is enough: both sinks fire
/// on the same emit, so a duplicate is always adjacent.
const MAX_REMEMBERED_EVENT_IDS: usize = 2_048;

/// Only events of the **main** session go into the transcript.
///
/// Why: raw events of actors and child sessions reach the parent runtime's external sink set
/// through `notifyExternalChildSessionEvent` and **keep the child's own sessionId**. The TUI's
/// sink hangs on that set, so without the filter an actor's stream deltas, tool calls,
/// `submit_result` and `turn_complete` would all be drawn into the main transcript.
///
/// Without a main session id everything passes: better to render a little more than to leave
/// the transcript blank for a missing id.
pub fn is_main_session_event(event: &SessionEvent, main_session_id: Option<&str>) -> bool {
    // Tool mirrors deliberately carry the parent's sessionId. They are activity metadata, not
    // parent transcript/tool/usage facts.
    if is_subagent_tool_mirror(event) {
        return false;
    }
    let Some(main_session_id) = main_session_id.filter(|id| !id.is_empty()) else {
        return true;
    };
    event.session_id == main_session_id
}

/// What the pipeline needs beside the handlers.
pub trait SessionEventApplierInput: SessionEventHandlers {
    /// `observeSessionEvent?`: sees every event before the gate.
    fn observe_session_event(&mut self, _event: &SessionEvent) {}
    /// The copy.
    fn copy(&self) -> &'static TuiCopy;
    /// `getMainSessionId?`.
    fn get_main_session_id(&self) -> Option<String> {
        None
    }
    /// `setLastEvent`.
    fn set_last_event(&mut self, event: String);
}

/// Applied event ids in insertion order (the original's `Set<string>`).
#[derive(Debug, Clone, Default)]
pub struct AppliedSessionEventIds {
    order: VecDeque<String>,
    ids: HashSet<String>,
}

impl AppliedSessionEventIds {
    /// The number of remembered ids.
    pub fn len(&self) -> usize {
        self.ids.len()
    }

    /// Whether no id is remembered.
    pub fn is_empty(&self) -> bool {
        self.ids.is_empty()
    }

    /// Whether `id` is remembered.
    pub fn contains(&self, id: &str) -> bool {
        self.ids.contains(id)
    }
}

/// The whole entry pipeline: session gate, deduplication, apply. Returns whether the event was
/// applied. The gate comes before deduplication: a foreign event should not take a slot of the
/// bounded window (pushed out by actor events, a duplicate of the main session would slip
/// through).
pub fn apply_main_session_event(
    event: &SessionEvent,
    applied: &mut AppliedSessionEventIds,
    input: &mut dyn SessionEventApplierInput,
) -> bool {
    let main_session_id = input.get_main_session_id();
    if !is_main_session_event(event, main_session_id.as_deref()) {
        return false;
    }
    if !remember_session_event(applied, event) {
        return false;
    }
    input.set_last_event(describe_session_event(event));
    let copy = input.copy();
    apply_session_event_to_state(event, input, Some(copy));
    true
}

/// `useSessionEventApplier` without React: the applier owns its set of applied ids.
#[derive(Debug, Default)]
pub struct SessionEventApplier {
    applied: AppliedSessionEventIds,
}

impl SessionEventApplier {
    /// A new applier with no applied ids.
    pub fn new() -> SessionEventApplier {
        SessionEventApplier::default()
    }

    /// Lets the input observe the event, then runs the pipeline.
    pub fn apply_event(&mut self, event: &SessionEvent, input: &mut dyn SessionEventApplierInput) {
        input.observe_session_event(event);
        apply_main_session_event(event, &mut self.applied, input);
    }
}

/// Remembers the event; `false` means it was applied already (the caller skips it whole). An
/// event without an id always passes: better to render twice than to swallow an event for a
/// missing key.
pub fn remember_session_event(applied: &mut AppliedSessionEventIds, event: &SessionEvent) -> bool {
    if event.id.is_empty() {
        return true;
    }
    if applied.ids.contains(&event.id) {
        return false;
    }
    applied.ids.insert(event.id.clone());
    applied.order.push_back(event.id.clone());
    while applied.ids.len() > MAX_REMEMBERED_EVENT_IDS {
        // The oldest go first.
        if let Some(oldest) = applied.order.pop_front() {
            applied.ids.remove(&oldest);
        }
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn event(id: &str, session_id: &str, payload: serde_json::Value) -> SessionEvent {
        serde_json::from_value(json!({
            "id": id, "sessionId": session_id, "type": "tool_call_started",
            "timestamp": "1970-01-01T00:00:00.000Z", "traceId": "t", "sequenceNumber": 1,
            "payload": payload
        }))
        .expect("a session event")
    }

    #[test]
    fn the_gate_and_the_window_are_the_originals() {
        let main = event("e1", "s1", json!({}));
        assert!(is_main_session_event(&main, Some("s1")));
        assert!(!is_main_session_event(
            &event("e2", "s2", json!({})),
            Some("s1")
        ));
        assert!(is_main_session_event(&event("e2", "s2", json!({})), None));
        assert!(!is_main_session_event(
            &event("e3", "s1", json!({"source": "subagent"})),
            None
        ));
        let mut applied = AppliedSessionEventIds::default();
        assert!(remember_session_event(&mut applied, &main));
        assert!(!remember_session_event(&mut applied, &main));
        for index in 0..MAX_REMEMBERED_EVENT_IDS {
            remember_session_event(&mut applied, &event(&format!("x{index}"), "s1", json!({})));
        }
        assert_eq!(applied.len(), MAX_REMEMBERED_EVENT_IDS);
        assert!(!applied.contains("e1"));
        assert!(remember_session_event(
            &mut applied,
            &event("", "s1", json!({}))
        ));
    }
}
