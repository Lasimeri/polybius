//! Port of `apps/zcode-cli/packages/contracts/src/events/in-memory-session-event-store.ts`: the
//! in-process session event store.
//!
//! Differences from the TypeScript:
//! - The store is shared through the `&self` methods of `SessionEventStorePort`; its sessions
//!   live behind one mutex, locked only for the bookkeeping of a call (no I/O, no callbacks
//!   under the lock).
//! - The injected `now` clock is a `zc_rt::Clock` (`wall_ms`), the system clock by default.
//! - A custom retention policy factory is a shared closure.
//! - `pruneTransientEvents(nowMs?, graceMs?)` is
//!   [`InMemorySessionEventStore::prune_transient_events_with`]; the port method of the same
//!   name keeps the default grace.
//! - `SessionEvent` is lane o4's (`events/session_events.rs`, not written yet): the field names
//!   used here (`session_id`, `sequence_number`, `turn_id`, `type_`) are unverified.

use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex};

use zc_rt::{Clock, SystemClock};

use super::session_event_retention::{
    SEALED_TURN_TRANSIENT_GRACE_MS, SessionEventRetentionMode, SessionEventRetentionPolicy,
    create_session_event_retention_policy, is_transient_session_event, slim_retained_model_request,
};
use super::session_events::SessionEvent;
use crate::interfaces::session_port::{PortError, SessionEventStorePort, SessionEventStoreStats};
use crate::interfaces::shared::SessionId;

/// Creates one retention policy per session.
pub type SessionEventRetentionPolicyFactory =
    Arc<dyn Fn() -> Box<dyn SessionEventRetentionPolicy> + Send + Sync>;

/// `SessionEventRetentionMode | (() => SessionEventRetentionPolicy)`.
#[derive(Clone)]
pub enum InMemorySessionEventStoreRetention {
    /// A built-in policy.
    Mode(SessionEventRetentionMode),
    /// A custom policy factory, called once per session.
    Factory(SessionEventRetentionPolicyFactory),
}

/// The options of [`InMemorySessionEventStore::new`].
#[derive(Clone, Default)]
pub struct InMemorySessionEventStoreOptions {
    /// `turn-window` by default; `unbounded` for rollback and comparison tests. A custom policy
    /// factory (one policy per session) can also be injected.
    pub retention: Option<InMemorySessionEventStoreRetention>,
    /// The clock tests inject; production uses the system clock.
    pub now: Option<Arc<dyn Clock>>,
}

struct SessionEventState {
    events: Vec<SessionEvent>,
    latest_sequence_number: i64,
    policy: Box<dyn SessionEventRetentionPolicy>,
    evicted_events: i64,
}

/// The in-process session event store.
///
/// It is the single source of the live, replay and snapshot sequence numbers, so every event
/// gets its seq through `append`; but transient events only stay for the turn window, and the
/// buckets of turns that finished and were replaced by the next turn are evicted from memory.
/// An append that copied the whole array every time and never evicted would make the memory of
/// a long session grow linearly with the tokens.
pub struct InMemorySessionEventStore {
    sessions: Mutex<HashMap<SessionId, SessionEventState>>,
    create_policy: SessionEventRetentionPolicyFactory,
    clock: Arc<dyn Clock>,
}

impl InMemorySessionEventStore {
    pub fn new(options: InMemorySessionEventStoreOptions) -> InMemorySessionEventStore {
        let retention = options
            .retention
            .unwrap_or(InMemorySessionEventStoreRetention::Mode(
                SessionEventRetentionMode::TurnWindow,
            ));
        let create_policy: SessionEventRetentionPolicyFactory = match retention {
            InMemorySessionEventStoreRetention::Factory(factory) => factory,
            InMemorySessionEventStoreRetention::Mode(mode) => {
                Arc::new(move || create_session_event_retention_policy(mode))
            }
        };
        InMemorySessionEventStore {
            sessions: Mutex::new(HashMap::new()),
            create_policy,
            clock: options.now.unwrap_or_else(|| Arc::new(SystemClock::new())),
        }
    }

    /// Time fallback (called by the 60 s low-frequency tick): evicts the transient events of
    /// sealed turns that ended more than `grace_ms` ago and have no successor turn. Covers
    /// one-shot sessions such as a subagent's child session. Returns the number evicted.
    pub fn prune_transient_events_with(&self, now_ms: Option<i64>, grace_ms: Option<i64>) -> i64 {
        let now_ms = now_ms.unwrap_or_else(|| self.clock.wall_ms());
        let grace_ms = grace_ms.unwrap_or(SEALED_TURN_TRANSIENT_GRACE_MS);
        let mut sessions = self.sessions.lock().unwrap_or_else(|p| p.into_inner());
        let mut evicted = 0;
        for state in sessions.values_mut() {
            let expired = state.policy.collect_expired(now_ms, grace_ms);
            if expired.is_empty() {
                continue;
            }
            let before = state.evicted_events;
            evict_transient_events(state, &expired.into_iter().collect());
            evicted += state.evicted_events - before;
        }
        evicted
    }

    /// For memory diagnostic logs: the resident size; only counts lengths, copies nothing.
    pub fn stats(&self) -> SessionEventStoreStats {
        let sessions = self.sessions.lock().unwrap_or_else(|p| p.into_inner());
        let mut events = 0;
        let mut evicted_events = 0;
        let mut retained_transient = 0;
        for state in sessions.values() {
            events += state.events.len();
            evicted_events += state.evicted_events;
            retained_transient += state
                .events
                .iter()
                .filter(|event| is_transient_session_event(event.type_))
                .count();
        }
        SessionEventStoreStats {
            sessions: count_i64(sessions.len()),
            events: count_i64(events),
            evicted_events: Some(evicted_events),
            retained_transient: Some(count_i64(retained_transient)),
        }
    }
}

fn count_i64(count: usize) -> i64 {
    i64::try_from(count).unwrap_or(i64::MAX)
}

fn evict_transient_events(state: &mut SessionEventState, turn_ids: &HashSet<String>) {
    let in_turns = |event: &SessionEvent| {
        event
            .turn_id
            .as_ref()
            .is_some_and(|turn| !turn.is_empty() && turn_ids.contains(turn))
    };
    let mut retained = Vec::with_capacity(state.events.len());
    for event in state.events.drain(..) {
        if is_transient_session_event(event.type_) && in_turns(&event) {
            state.evicted_events += 1;
            continue;
        }
        // The same eviction beat: a sealed and persisted turn's model_request only needs its
        // metadata.
        if in_turns(&event) {
            retained.push(slim_retained_model_request(&event));
        } else {
            retained.push(event);
        }
    }
    state.events = retained;
}

impl SessionEventStorePort for InMemorySessionEventStore {
    fn append(&self, event: SessionEvent) -> Result<SessionEvent, PortError> {
        let now_ms = self.clock.wall_ms();
        let mut sessions = self.sessions.lock().unwrap_or_else(|p| p.into_inner());
        let state = sessions
            .entry(event.session_id.clone())
            .or_insert_with(|| SessionEventState {
                events: Vec::new(),
                latest_sequence_number: 0,
                policy: (self.create_policy)(),
                evicted_events: 0,
            });
        let sequence_number = if event.sequence_number > 0 {
            event.sequence_number
        } else {
            state.latest_sequence_number + 1
        };
        // The counter only grows: eviction must never make a later
        // get_latest_sequence_number() + 1 produce a duplicate seq.
        state.latest_sequence_number = state.latest_sequence_number.max(sequence_number);
        let mut stored_event = event;
        stored_event.sequence_number = sequence_number;
        state.events.push(stored_event.clone());
        let evict_turn_ids =
            state
                .policy
                .on_append(stored_event.type_, stored_event.turn_id.as_deref(), now_ms);
        if !evict_turn_ids.is_empty() {
            evict_transient_events(state, &evict_turn_ids.into_iter().collect());
        }
        Ok(stored_event)
    }

    fn get_events(&self, session_id: &SessionId) -> Result<Vec<SessionEvent>, PortError> {
        let sessions = self.sessions.lock().unwrap_or_else(|p| p.into_inner());
        Ok(sessions
            .get(session_id)
            .map(|state| state.events.clone())
            .unwrap_or_default())
    }

    fn get_events_after(
        &self,
        session_id: &SessionId,
        sequence_number: i64,
    ) -> Result<Vec<SessionEvent>, PortError> {
        let sessions = self.sessions.lock().unwrap_or_else(|p| p.into_inner());
        Ok(sessions
            .get(session_id)
            .map(|state| {
                state
                    .events
                    .iter()
                    .filter(|event| event.sequence_number > sequence_number)
                    .cloned()
                    .collect()
            })
            .unwrap_or_default())
    }

    fn get_latest_sequence_number(&self, session_id: &SessionId) -> Result<i64, PortError> {
        let sessions = self.sessions.lock().unwrap_or_else(|p| p.into_inner());
        Ok(sessions
            .get(session_id)
            .map_or(0, |state| state.latest_sequence_number))
    }

    fn delete_session(&self, session_id: &SessionId) -> Result<(), PortError> {
        let mut sessions = self.sessions.lock().unwrap_or_else(|p| p.into_inner());
        sessions.remove(session_id);
        Ok(())
    }

    fn get_stats(&self) -> Option<SessionEventStoreStats> {
        Some(self.stats())
    }

    fn prune_transient_events(&self, now_ms: Option<i64>) -> Option<i64> {
        Some(self.prune_transient_events_with(now_ms, None))
    }
}

/// `createInMemorySessionEventStore(options?)`.
pub fn create_in_memory_session_event_store(
    options: Option<InMemorySessionEventStoreOptions>,
) -> InMemorySessionEventStore {
    InMemorySessionEventStore::new(options.unwrap_or_default())
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::time::Duration;

    use serde_json::{Value, json};
    use zc_rt::FakeClock;

    use super::*;
    use crate::events::session_events::SessionEventType;

    static EVENT_COUNTER: AtomicUsize = AtomicUsize::new(0);

    fn event(
        session_id: &str,
        type_: SessionEventType,
        turn_id: Option<&str>,
        sequence_number: i64,
    ) -> SessionEvent {
        let id = EVENT_COUNTER.fetch_add(1, Ordering::Relaxed) + 1;
        let mut value = json!({
            "id": format!("evt_{id}"),
            "sessionId": session_id,
            "type": type_,
            "timestamp": "1970-01-01T00:00:00.001Z",
            "traceId": "trace",
            "sequenceNumber": sequence_number,
            "payload": {}
        });
        if let Some(turn_id) = turn_id {
            value["turnId"] = json!(turn_id);
        }
        serde_json::from_value(value).expect("a session event")
    }

    const S: &str = "session_a";

    fn run_two_turns(
        store: &InMemorySessionEventStore,
        deltas_per_turn: usize,
    ) -> Vec<SessionEvent> {
        let mut appended = Vec::new();
        let mut push = |e: SessionEvent| appended.push(store.append(e).expect("appends"));
        push(event(S, SessionEventType::SessionCreated, None, 0));
        push(event(S, SessionEventType::TurnStarted, Some("t1"), 0));
        for _ in 0..deltas_per_turn {
            push(event(S, SessionEventType::ModelStreaming, Some("t1"), 0));
        }
        push(event(S, SessionEventType::ModelComplete, Some("t1"), 0));
        push(event(S, SessionEventType::TurnComplete, Some("t1"), 0));
        push(event(S, SessionEventType::TurnStarted, Some("t2"), 0));
        for _ in 0..deltas_per_turn {
            push(event(S, SessionEventType::ModelStreaming, Some("t2"), 0));
        }
        appended
    }

    fn stats(store: &InMemorySessionEventStore) -> (i64, i64, Option<i64>, Option<i64>) {
        let stats = store.stats();
        (
            stats.sessions,
            stats.events,
            stats.evicted_events,
            stats.retained_transient,
        )
    }

    #[test]
    fn sequence_numbers_increase_strictly_and_never_go_back_after_eviction() {
        let store = InMemorySessionEventStore::new(InMemorySessionEventStoreOptions::default());
        let appended = run_two_turns(&store, 3);
        let seqs: Vec<i64> = appended.iter().map(|e| e.sequence_number).collect();
        assert_eq!(seqs, (1..=11).collect::<Vec<i64>>());
        let retained: Vec<i64> = store
            .get_events(&S.to_string())
            .expect("events")
            .iter()
            .map(|e| e.sequence_number)
            .collect();
        // The 3 deltas of turn 1 are evicted, everything else stays, in seq order.
        assert_eq!(
            retained,
            seqs.iter()
                .copied()
                .filter(|seq| *seq < 3 || *seq > 5)
                .collect::<Vec<_>>()
        );
        assert_eq!(
            store
                .get_latest_sequence_number(&S.to_string())
                .expect("seq"),
            11
        );
        let next = store
            .append(event(S, SessionEventType::ModelComplete, Some("t2"), 0))
            .expect("appends");
        assert_eq!(next.sequence_number, 12);
    }

    #[test]
    fn events_after_hold_the_window_transients_and_delete_resets_the_stats() {
        let store = InMemorySessionEventStore::new(InMemorySessionEventStoreOptions::default());
        run_two_turns(&store, 3);
        let after = store.get_events_after(&S.to_string(), 1).expect("events");
        let is_delta = |e: &SessionEvent, turn: &str| {
            e.turn_id.as_deref() == Some(turn) && e.type_ == SessionEventType::ModelStreaming
        };
        assert!(!after.iter().any(|e| is_delta(e, "t1")));
        assert_eq!(after.iter().filter(|e| is_delta(e, "t2")).count(), 3);
        assert!(
            after
                .iter()
                .any(|e| e.type_ == SessionEventType::ModelComplete)
        );
        assert_eq!(stats(&store), (1, 8, Some(3), Some(3)));
        store.delete_session(&S.to_string()).expect("deletes");
        assert_eq!(stats(&store), (0, 0, Some(0), Some(0)));
        assert_eq!(
            store
                .get_latest_sequence_number(&S.to_string())
                .expect("seq"),
            0
        );
    }

    #[test]
    fn unbounded_and_turn_window_agree_on_non_transient_events() {
        let bounded = InMemorySessionEventStore::new(InMemorySessionEventStoreOptions::default());
        let unbounded = InMemorySessionEventStore::new(InMemorySessionEventStoreOptions {
            retention: Some(InMemorySessionEventStoreRetention::Mode(
                SessionEventRetentionMode::Unbounded,
            )),
            now: None,
        });
        let a = run_two_turns(&bounded, 3);
        let b = run_two_turns(&unbounded, 3);
        let seqs =
            |events: &[SessionEvent]| events.iter().map(|e| e.sequence_number).collect::<Vec<_>>();
        assert_eq!(seqs(&a), seqs(&b));
        let non_transient = |store: &InMemorySessionEventStore| {
            store
                .get_events(&S.to_string())
                .expect("events")
                .into_iter()
                .filter(|e| e.type_ != SessionEventType::ModelStreaming)
                .map(|e| (e.type_, e.turn_id, e.sequence_number))
                .collect::<Vec<_>>()
        };
        assert_eq!(non_transient(&bounded), non_transient(&unbounded));
        assert_eq!(
            unbounded.get_events(&S.to_string()).expect("events").len(),
            bounded.get_events(&S.to_string()).expect("events").len() + 3
        );
        assert_eq!(unbounded.stats().evicted_events, Some(0));
    }

    #[test]
    fn long_sessions_stay_bounded() {
        let store = InMemorySessionEventStore::new(InMemorySessionEventStoreOptions::default());
        let (turns, deltas) = (50, 200);
        for t in 1..=turns {
            let turn = format!("t{t}");
            store
                .append(event(S, SessionEventType::TurnStarted, Some(&turn), 0))
                .expect("appends");
            for _ in 0..deltas {
                store
                    .append(event(S, SessionEventType::ModelStreaming, Some(&turn), 0))
                    .expect("appends");
            }
            store
                .append(event(S, SessionEventType::ModelComplete, Some(&turn), 0))
                .expect("appends");
            store
                .append(event(S, SessionEventType::TurnComplete, Some(&turn), 0))
                .expect("appends");
        }
        let stats = store.stats();
        assert!(stats.events <= turns * 3 + 2 * deltas);
        assert_eq!(stats.retained_transient, Some(deltas));
        assert_eq!(stats.evicted_events, Some((turns - 1) * deltas));
        assert_eq!(
            store
                .get_latest_sequence_number(&S.to_string())
                .expect("seq"),
            turns * (deltas + 3)
        );
    }

    #[test]
    fn an_explicit_sequence_number_wins_and_the_counter_takes_the_maximum() {
        let store = InMemorySessionEventStore::new(InMemorySessionEventStoreOptions::default());
        store
            .append(event(S, SessionEventType::SessionCreated, None, 10))
            .expect("appends");
        let next = store
            .append(event(S, SessionEventType::TurnStarted, Some("t1"), 0))
            .expect("appends");
        assert_eq!(next.sequence_number, 11);
    }

    struct NeverEvict;

    impl SessionEventRetentionPolicy for NeverEvict {
        fn on_append(&mut self, _: SessionEventType, _: Option<&str>, _: i64) -> Vec<String> {
            Vec::new()
        }
        fn collect_expired(&mut self, _: i64, _: i64) -> Vec<String> {
            Vec::new()
        }
    }

    #[test]
    fn a_custom_policy_factory_runs_once_per_session() {
        let created = Arc::new(AtomicUsize::new(0));
        let counter = Arc::clone(&created);
        let store = InMemorySessionEventStore::new(InMemorySessionEventStoreOptions {
            retention: Some(InMemorySessionEventStoreRetention::Factory(Arc::new(
                move || {
                    counter.fetch_add(1, Ordering::Relaxed);
                    Box::new(NeverEvict)
                },
            ))),
            now: None,
        });
        store
            .append(event("a", SessionEventType::SessionCreated, None, 0))
            .expect("appends");
        store
            .append(event("b", SessionEventType::SessionCreated, None, 0))
            .expect("appends");
        store
            .append(event("a", SessionEventType::TurnStarted, Some("t1"), 0))
            .expect("appends");
        assert_eq!(created.load(Ordering::Relaxed), 2);
    }

    #[test]
    fn the_time_fallback_evicts_one_shot_sessions_after_the_grace() {
        let clock = Arc::new(FakeClock::new(0));
        let store = InMemorySessionEventStore::new(InMemorySessionEventStoreOptions {
            retention: None,
            now: Some(clock.clone()),
        });
        let child = "sess_subagent_child";
        store
            .append(event(child, SessionEventType::TurnStarted, Some("c1"), 0))
            .expect("appends");
        for _ in 0..5 {
            store
                .append(event(
                    child,
                    SessionEventType::ModelStreaming,
                    Some("c1"),
                    0,
                ))
                .expect("appends");
        }
        store
            .append(event(child, SessionEventType::ModelComplete, Some("c1"), 0))
            .expect("appends");
        clock.advance(Duration::from_millis(10_000));
        store
            .append(event(child, SessionEventType::TurnComplete, Some("c1"), 0))
            .expect("appends");
        assert_eq!(store.prune_transient_events_with(Some(60_000), None), 0);
        assert_eq!(store.stats().retained_transient, Some(5));
        assert_eq!(store.prune_transient_events_with(Some(130_000), None), 5);
        let (_, events, evicted, retained) = stats(&store);
        assert_eq!((events, evicted, retained), (3, Some(5), Some(0)));
        assert_eq!(
            store
                .get_latest_sequence_number(&child.to_string())
                .expect("seq"),
            8
        );
        assert_eq!(store.prune_transient_events_with(Some(200_000), None), 0);
    }

    #[test]
    fn the_time_fallback_leaves_running_turns_alone() {
        let store = InMemorySessionEventStore::new(InMemorySessionEventStoreOptions {
            retention: None,
            now: Some(Arc::new(FakeClock::new(0))),
        });
        store
            .append(event(S, SessionEventType::TurnStarted, Some("t1"), 0))
            .expect("appends");
        store
            .append(event(S, SessionEventType::ModelStreaming, Some("t1"), 0))
            .expect("appends");
        assert_eq!(store.prune_transient_events_with(Some(10_000_000), None), 0);
        assert_eq!(store.stats().retained_transient, Some(1));
    }

    fn model_request(turn_id: &str, message_count: usize) -> SessionEvent {
        let mut request = event(S, SessionEventType::ModelRequest, Some(turn_id), 0);
        let messages: Vec<Value> = (0..message_count)
            .map(|i| json!({ "role": "user", "content": format!("m{i}") }))
            .collect();
        request.payload = json!({
            "messages": messages,
            "providerId": "p",
            "modelId": "m",
            "querySource": "repl_main_thread",
            "toolCount": 3
        });
        request
    }

    fn requests(store: &InMemorySessionEventStore) -> Vec<SessionEvent> {
        store
            .get_events(&S.to_string())
            .expect("events")
            .into_iter()
            .filter(|e| e.type_ == SessionEventType::ModelRequest)
            .collect()
    }

    #[test]
    fn evicted_turns_keep_only_the_message_count_of_their_model_requests() {
        let store = InMemorySessionEventStore::new(InMemorySessionEventStoreOptions::default());
        let mut appended = Vec::new();
        for e in [
            event(S, SessionEventType::TurnStarted, Some("t1"), 0),
            model_request("t1", 4),
            event(S, SessionEventType::TurnComplete, Some("t1"), 0),
            event(S, SessionEventType::TurnStarted, Some("t2"), 0),
            model_request("t2", 6),
        ] {
            appended.push(store.append(e).expect("appends"));
        }
        let found = requests(&store);
        assert_eq!(found.len(), 2);
        assert_eq!(found[0].sequence_number, appended[1].sequence_number);
        assert_eq!(
            serde_json::to_string(&found[0].payload).expect("serializes"),
            r#"{"providerId":"p","modelId":"m","querySource":"repl_main_thread","toolCount":3,"messageCount":4}"#
        );
        assert_eq!(
            found[1].payload["messages"].as_array().map(Vec::len),
            Some(6)
        );
        // The live sink gets the value append returned, which must keep the whole context.
        assert_eq!(
            appended[1].payload["messages"].as_array().map(Vec::len),
            Some(4)
        );
    }

    #[test]
    fn the_time_fallback_slims_model_requests_too_and_unbounded_does_not() {
        let clock = Arc::new(FakeClock::new(0));
        let store = InMemorySessionEventStore::new(InMemorySessionEventStoreOptions {
            retention: None,
            now: Some(clock.clone()),
        });
        store
            .append(event(S, SessionEventType::TurnStarted, Some("t1"), 0))
            .expect("appends");
        store.append(model_request("t1", 2)).expect("appends");
        store
            .append(event(S, SessionEventType::TurnComplete, Some("t1"), 0))
            .expect("appends");
        clock.advance(Duration::from_millis(10 * 60_000));
        store.prune_transient_events_with(None, None);
        let found = requests(&store);
        assert!(found[0].payload.get("messages").is_none());
        assert_eq!(found[0].payload["messageCount"], json!(2));

        let unbounded = InMemorySessionEventStore::new(InMemorySessionEventStoreOptions {
            retention: Some(InMemorySessionEventStoreRetention::Mode(
                SessionEventRetentionMode::Unbounded,
            )),
            now: None,
        });
        for e in [
            event(S, SessionEventType::TurnStarted, Some("t1"), 0),
            model_request("t1", 4),
            event(S, SessionEventType::TurnComplete, Some("t1"), 0),
            event(S, SessionEventType::TurnStarted, Some("t2"), 0),
            model_request("t2", 6),
        ] {
            unbounded.append(e).expect("appends");
        }
        let lengths: Vec<Option<usize>> = requests(&unbounded)
            .iter()
            .map(|e| e.payload["messages"].as_array().map(Vec::len))
            .collect();
        assert_eq!(lengths, [Some(4), Some(6)]);
    }
}
