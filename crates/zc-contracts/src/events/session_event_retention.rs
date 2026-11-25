//! Port of `apps/zcode-cli/packages/contracts/src/events/session-event-retention.ts`: which
//! session events the in-memory store may drop, and when.
//!
//! Differences from the TypeScript:
//! - `Pick<SessionEvent, "type">` / `Pick<SessionEvent, "type" | "turnId">` parameters take the
//!   picked fields directly.
//! - The policy is a trait object with `&mut self` methods (it belongs to the one event store
//!   that owns it).
//! - The turn-window policy's `openTurns` set is only written in the TypeScript, never read; it
//!   carries no behaviour and is left out.
//! - `SessionEvent` and `SessionEventType` are lane o4's (`events/session_events.rs`, not
//!   written yet): the field names used here (`type_`, `payload`) are unverified.

use serde_json::{Map, Value};

use super::session_events::{SessionEvent, SessionEventType};

/// The transient events that come at the rate of the message stream. They still get a seq from
/// the event store and go to the live sink, but once their turn has ended and been replaced by
/// the next turn they can be dropped from memory: the text of a finished turn is rebuilt from
/// the persisted messages, and reducer, rewind, fork and checkpoint do not consume these types.
pub const TRANSIENT_SESSION_EVENT_TYPES: [SessionEventType; 4] = [
    SessionEventType::ModelStreaming,
    SessionEventType::ToolCallProgress,
    SessionEventType::StreamingToolLedgerUpdated,
    SessionEventType::ModelNetworkStatus,
];

/// The time fallback for a sealed turn without a successor turn. A subagent's child session has
/// a single turn and never sees another turn_started; on a real machine one child session left
/// about ten thousand deltas behind until its record was recycled by the pool. The 60 s sampling
/// tick calls `collect_expired`, and sealed turns older than the grace are dropped with it.
pub const SEALED_TURN_TRANSIENT_GRACE_MS: i64 = 120_000;

/// `isTransientSessionEvent(event)`.
pub fn is_transient_session_event(event_type: SessionEventType) -> bool {
    TRANSIENT_SESSION_EVENT_TYPES.contains(&event_type)
}

/// `slimRetainedModelRequest(event)`: the metadata slimming of the retained copy of a
/// `model_request` when its sealed turn is evicted. Root cause of the bug: `messages` is the
/// whole context of every model request, one per tool iteration, retained forever as a
/// non-transient event; compaction only shortens later requests and does not reclaim retained
/// events, and the event store of a long session was measured growing linearly by about 150 MB
/// with the turns. The readers of the in-memory store only use `messages.length`, and the live
/// sink (debug JSONL) gets the full object that append returned, so only the retained copy
/// replaces `messages` with `messageCount`; the event id, seq and other payload fields stay.
pub fn slim_retained_model_request(event: &SessionEvent) -> SessionEvent {
    if event.type_ != SessionEventType::ModelRequest {
        return event.clone();
    }
    let Some(payload) = event.payload.as_object() else {
        return event.clone();
    };
    let Some(messages) = payload.get("messages").and_then(Value::as_array) else {
        return event.clone();
    };
    let mut slim = Map::new();
    for (key, value) in payload {
        if key != "messages" {
            slim.insert(key.clone(), value.clone());
        }
    }
    slim.insert("messageCount".to_string(), Value::from(messages.len()));
    let mut slimmed = event.clone();
    slimmed.payload = Value::Object(slim);
    slimmed
}

/// `"unbounded" | "turn-window"`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum SessionEventRetentionMode {
    /// `"unbounded"`
    Unbounded,
    /// `"turn-window"`
    TurnWindow,
}

/// Decides which turns' transient events the in-memory store drops.
pub trait SessionEventRetentionPolicy: Send {
    /// Called once after every append. Returns the turn ids whose transient events should be
    /// dropped from memory; empty means nothing. The policy only looks at the event sequence
    /// itself, not at what was persisted.
    fn on_append(
        &mut self,
        event_type: SessionEventType,
        turn_id: Option<&str>,
        now_ms: i64,
    ) -> Vec<String>;

    /// The time fallback: returns the sealed turn ids that ended before `now_ms - grace_ms`
    /// and still have no successor turn, and removes them from the pending set. Called by a
    /// low-frequency tick.
    fn collect_expired(&mut self, now_ms: i64, grace_ms: i64) -> Vec<String>;
}

/// The policy that never evicts.
struct UnboundedRetention;

impl SessionEventRetentionPolicy for UnboundedRetention {
    fn on_append(&mut self, _: SessionEventType, _: Option<&str>, _: i64) -> Vec<String> {
        Vec::new()
    }

    fn collect_expired(&mut self, _: i64, _: i64) -> Vec<String> {
        Vec::new()
    }
}

/// The turn-window policy: `turn_complete` / `turn_error` only mark a turn as ended (sealed);
/// when the next `turn_started` arrives, the transient events of every sealed turn are evicted
/// at once (one turn behind). The reason for the lag: right after a turn ends its messages may
/// not be on disk yet, and a cold recovery still needs the in-memory transient events to build
/// the text; the next turn starting means the user sent another message, so the previous turn
/// is certainly persisted.
#[derive(Default)]
struct TurnWindowRetention {
    /// Sealed turn id -> when it was sealed, in sealing order.
    sealed_at: Vec<(String, i64)>,
}

impl SessionEventRetentionPolicy for TurnWindowRetention {
    fn on_append(
        &mut self,
        event_type: SessionEventType,
        turn_id: Option<&str>,
        now_ms: i64,
    ) -> Vec<String> {
        let Some(turn_id) = turn_id.filter(|id| !id.is_empty()) else {
            return Vec::new();
        };
        match event_type {
            SessionEventType::TurnStarted => {
                let evict = self
                    .sealed_at
                    .iter()
                    .filter(|(sealed, _)| sealed != turn_id)
                    .map(|(sealed, _)| sealed.clone())
                    .collect();
                self.sealed_at.clear();
                evict
            }
            SessionEventType::TurnComplete | SessionEventType::TurnError => {
                if !self.sealed_at.iter().any(|(sealed, _)| sealed == turn_id) {
                    self.sealed_at.push((turn_id.to_string(), now_ms));
                }
                Vec::new()
            }
            _ => Vec::new(),
        }
    }

    fn collect_expired(&mut self, now_ms: i64, grace_ms: i64) -> Vec<String> {
        let expired: Vec<String> = self
            .sealed_at
            .iter()
            .filter(|(_, at)| now_ms - at >= grace_ms)
            .map(|(turn_id, _)| turn_id.clone())
            .collect();
        self.sealed_at
            .retain(|(turn_id, _)| !expired.contains(turn_id));
        expired
    }
}

/// `createSessionEventRetentionPolicy(mode)`.
pub fn create_session_event_retention_policy(
    mode: SessionEventRetentionMode,
) -> Box<dyn SessionEventRetentionPolicy> {
    match mode {
        SessionEventRetentionMode::Unbounded => Box::new(UnboundedRetention),
        SessionEventRetentionMode::TurnWindow => Box::new(TurnWindowRetention::default()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use SessionEventType as T;

    #[test]
    fn turn_window_seals_at_turn_end_and_evicts_when_the_next_turn_starts() {
        let mut policy =
            create_session_event_retention_policy(SessionEventRetentionMode::TurnWindow);
        assert!(policy.on_append(T::TurnStarted, Some("t1"), 0).is_empty());
        assert!(
            policy
                .on_append(T::ModelStreaming, Some("t1"), 0)
                .is_empty()
        );
        assert!(policy.on_append(T::ModelComplete, Some("t1"), 0).is_empty());
        assert!(policy.on_append(T::TurnComplete, Some("t1"), 0).is_empty());
        // Still inside the lag window: nothing evicted.
        assert!(
            policy
                .on_append(T::SessionTitleUpdated, Some("t1"), 0)
                .is_empty()
        );
        assert_eq!(policy.on_append(T::TurnStarted, Some("t2"), 0), ["t1"]);
        assert!(policy.on_append(T::TurnError, Some("t2"), 0).is_empty());
        assert_eq!(policy.on_append(T::TurnStarted, Some("t3"), 0), ["t2"]);
    }

    #[test]
    fn rewind_does_not_evict_and_events_without_a_turn_id_do_not_count() {
        let mut policy =
            create_session_event_retention_policy(SessionEventRetentionMode::TurnWindow);
        policy.on_append(T::TurnStarted, Some("t1"), 0);
        policy.on_append(T::TurnComplete, Some("t1"), 0);
        policy.on_append(T::TurnStarted, Some("t2"), 0);
        policy.on_append(T::TurnComplete, Some("t2"), 0);
        assert!(
            policy
                .on_append(T::RewindTriggered, Some("t2"), 0)
                .is_empty()
        );
        assert!(policy.on_append(T::TurnStarted, None, 0).is_empty());
        assert_eq!(policy.on_append(T::TurnStarted, Some("t3"), 0), ["t2"]);
    }

    #[test]
    fn unbounded_never_evicts() {
        let mut policy =
            create_session_event_retention_policy(SessionEventRetentionMode::Unbounded);
        policy.on_append(T::TurnStarted, Some("t1"), 0);
        policy.on_append(T::TurnComplete, Some("t1"), 0);
        assert!(policy.on_append(T::TurnStarted, Some("t2"), 0).is_empty());
        assert!(policy.collect_expired(1_000_000, 0).is_empty());
    }

    #[test]
    fn the_transient_set_is_the_four_stream_rate_events() {
        assert!(is_transient_session_event(T::ModelStreaming));
        assert!(is_transient_session_event(T::ToolCallProgress));
        assert!(is_transient_session_event(T::StreamingToolLedgerUpdated));
        assert!(is_transient_session_event(T::ModelNetworkStatus));
        assert!(!is_transient_session_event(T::ModelComplete));
    }

    #[test]
    fn collect_expired_hands_out_sealed_turns_past_the_grace_once() {
        let mut policy =
            create_session_event_retention_policy(SessionEventRetentionMode::TurnWindow);
        policy.on_append(T::TurnStarted, Some("child"), 0);
        policy.on_append(T::ModelStreaming, Some("child"), 1_000);
        policy.on_append(T::TurnComplete, Some("child"), 10_000);
        assert!(policy.collect_expired(60_000, 120_000).is_empty());
        assert_eq!(policy.collect_expired(130_000, 120_000), ["child"]);
        // Handed out once only.
        assert!(policy.collect_expired(200_000, 120_000).is_empty());
    }

    #[test]
    fn a_successor_turn_evicts_first_and_the_time_fallback_does_not_repeat_it() {
        let mut policy =
            create_session_event_retention_policy(SessionEventRetentionMode::TurnWindow);
        policy.on_append(T::TurnStarted, Some("t1"), 0);
        policy.on_append(T::TurnComplete, Some("t1"), 5_000);
        assert_eq!(policy.on_append(T::TurnStarted, Some("t2"), 6_000), ["t1"]);
        assert!(policy.collect_expired(500_000, 120_000).is_empty());
    }
}
