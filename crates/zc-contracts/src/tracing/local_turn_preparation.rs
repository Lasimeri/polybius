//! Port of `apps/zcode-cli/packages/contracts/src/tracing/local-turn-preparation.ts`: the
//! preparation stages of a local turn, published to the CLI's TTFT recorder.
//!
//! Differences from the TypeScript:
//! - The module-level `Map` of subscriptions is a process-wide `OnceLock<Mutex<HashMap>>`, locked
//!   only for lookup, insert and removal; publishing happens outside the lock.
//! - `localTtftNow()` reads the clock the caller passes (`zc_shared::local_ttft::local_ttft_now`).
//! - The returned "end" function is [`LocalTurnPreparationEnd`] (`end` is idempotent, like the
//!   TypeScript closure with its `ended` flag); the returned unsubscribe function is
//!   [`LocalTurnPreparationObservation`].

use std::collections::HashMap;
use std::sync::{Arc, Mutex, OnceLock};

use serde::{Deserialize, Serialize};
use zc_rt::Clock;
use zc_shared::local_ttft::{LOCAL_TTFT_MAX_PENDING, local_ttft_now};

/// A preparation stage (a TTFT preparation stage, or `"execution"`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PreparationStage {
    /// `"context"`
    Context,
    /// `"hooks"`
    Hooks,
    /// `"persistence"`
    Persistence,
    /// `"compaction"`
    Compaction,
    /// `"mcp"`
    Mcp,
    /// `"tools"`
    Tools,
    /// `"request_assembly"`
    RequestAssembly,
    /// `"execution"`
    Execution,
}

/// How a stage ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LocalTurnPreparationOutcome {
    /// `"completed"`
    Completed,
    /// `"failed"`
    Failed,
    /// `"cancelled"`
    Cancelled,
}

/// One preparation fact.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LocalTurnPreparationFact {
    /// The session.
    pub session_id: String,
    /// The turn.
    pub turn_id: String,
    /// `prepare:<n>`.
    pub id: String,
    /// The stage.
    pub stage: PreparationStage,
    /// When it started (TTFT time line).
    #[serde(with = "crate::events::session_events::js_number")]
    pub start: f64,
    /// When it ended.
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        with = "crate::events::session_events::js_number_opt"
    )]
    pub end: Option<f64>,
    /// How it ended.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub outcome: Option<LocalTurnPreparationOutcome>,
}

/// Receives preparation facts.
pub type PreparationPublisher = Arc<dyn Fn(&LocalTurnPreparationFact) + Send + Sync>;

struct Subscription {
    id: u64,
    publish: PreparationPublisher,
    sequence: Mutex<u64>,
}

// Only the observation callbacks are kept, never business input or stage facts; the CLI
// recorder owns the facts and the subscription lifecycle.
fn subscriptions() -> &'static Mutex<HashMap<String, Arc<Subscription>>> {
    static SUBSCRIPTIONS: OnceLock<Mutex<HashMap<String, Arc<Subscription>>>> = OnceLock::new();
    SUBSCRIPTIONS.get_or_init(|| Mutex::new(HashMap::new()))
}

fn lock_subscriptions() -> std::sync::MutexGuard<'static, HashMap<String, Arc<Subscription>>> {
    subscriptions()
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

fn next_subscription_id() -> u64 {
    static NEXT: OnceLock<Mutex<u64>> = OnceLock::new();
    let mut next = NEXT
        .get_or_init(|| Mutex::new(0))
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    *next += 1;
    *next
}

/// The handle of an observation; `unsubscribe` is the returned `() => void`.
pub struct LocalTurnPreparationObservation {
    entry: Option<(String, u64)>,
}

impl LocalTurnPreparationObservation {
    /// Stops observing (only removes the subscription this observation created).
    pub fn unsubscribe(self) {
        let Some((input_id, id)) = self.entry else {
            return;
        };
        let mut subscriptions = lock_subscriptions();
        if subscriptions
            .get(&input_id)
            .is_some_and(|current| current.id == id)
        {
            subscriptions.remove(&input_id);
        }
    }
}

/// Observes the preparation of the turn of `input_id`; a no-op when the table is full or the id
/// is already observed.
pub fn observe_local_turn_preparation(
    input_id: &str,
    publish: PreparationPublisher,
) -> LocalTurnPreparationObservation {
    let mut subscriptions = lock_subscriptions();
    if subscriptions.len() >= LOCAL_TTFT_MAX_PENDING || subscriptions.contains_key(input_id) {
        return LocalTurnPreparationObservation { entry: None };
    }
    let id = next_subscription_id();
    subscriptions.insert(
        input_id.to_string(),
        Arc::new(Subscription {
            id,
            publish,
            sequence: Mutex::new(0),
        }),
    );
    LocalTurnPreparationObservation {
        entry: Some((input_id.to_string(), id)),
    }
}

/// The trace a stage belongs to.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct LocalTurnPreparationTrace {
    /// The query (the observed input id).
    pub query_id: Option<String>,
    /// The session.
    pub session_id: Option<String>,
    /// The turn.
    pub turn_id: Option<String>,
}

/// Ends a stage (the function `beginLocalTurnPreparation` returns).
pub struct LocalTurnPreparationEnd {
    state: Option<EndState>,
    ended: bool,
}

struct EndState {
    query_id: String,
    subscription: Arc<Subscription>,
    fact: LocalTurnPreparationFact,
    clock: Arc<dyn Clock>,
}

impl LocalTurnPreparationEnd {
    /// Publishes the end of the stage once; `outcome` defaults to `completed`.
    pub fn end(&mut self, outcome: Option<LocalTurnPreparationOutcome>) {
        if self.ended {
            return;
        }
        self.ended = true;
        let Some(state) = &self.state else {
            return;
        };
        let fact = LocalTurnPreparationFact {
            end: Some(local_ttft_now(state.clock.as_ref())),
            outcome: Some(outcome.unwrap_or(LocalTurnPreparationOutcome::Completed)),
            ..state.fact.clone()
        };
        publish(&state.query_id, &state.subscription, &fact);
    }
}

fn publish(query_id: &str, subscription: &Arc<Subscription>, fact: &LocalTurnPreparationFact) {
    // A failing observation callback must not change Core's return value or error; after the
    // first output unbinds, the tool loop is not sampled any more.
    let current = lock_subscriptions()
        .get(query_id)
        .is_some_and(|current| Arc::ptr_eq(current, subscription));
    if !current {
        return;
    }
    // Telemetry takes no part in business decisions; a panicking callback is the caller's bug
    // and is not caught here (Rust has no `catch` for an ordinary error to swallow).
    (subscription.publish)(fact);
}

/// Starts a stage of the turn in `trace`; the returned handle ends it.
pub fn begin_local_turn_preparation(
    trace: &LocalTurnPreparationTrace,
    stage: PreparationStage,
    clock: Arc<dyn Clock>,
) -> LocalTurnPreparationEnd {
    let subscription = trace
        .query_id
        .as_ref()
        .and_then(|query_id| lock_subscriptions().get(query_id).cloned());
    let (Some(subscription), Some(query_id), Some(session_id), Some(turn_id)) = (
        subscription,
        trace.query_id.clone(),
        trace.session_id.clone(),
        trace.turn_id.clone(),
    ) else {
        return LocalTurnPreparationEnd {
            state: None,
            ended: false,
        };
    };
    let sequence = {
        let mut sequence = subscription
            .sequence
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        let current = *sequence;
        *sequence += 1;
        current
    };
    let fact = LocalTurnPreparationFact {
        session_id,
        turn_id,
        id: format!("prepare:{sequence}"),
        stage,
        start: local_ttft_now(clock.as_ref()),
        end: None,
        outcome: None,
    };
    publish(&query_id, &subscription, &fact);
    LocalTurnPreparationEnd {
        state: Some(EndState {
            query_id,
            subscription,
            fact,
            clock,
        }),
        ended: false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use zc_rt::FakeClock;

    #[test]
    fn stages_are_published_with_their_end_once() {
        let seen: Arc<Mutex<Vec<LocalTurnPreparationFact>>> = Arc::new(Mutex::new(Vec::new()));
        let sink = seen.clone();
        let observation = observe_local_turn_preparation(
            "q3-input-1",
            Arc::new(move |fact: &LocalTurnPreparationFact| {
                sink.lock()
                    .unwrap_or_else(|poisoned| poisoned.into_inner())
                    .push(fact.clone());
            }),
        );
        let clock: Arc<dyn Clock> = Arc::new(FakeClock::new(1_000));
        let trace = LocalTurnPreparationTrace {
            query_id: Some("q3-input-1".to_string()),
            session_id: Some("s".to_string()),
            turn_id: Some("t".to_string()),
        };
        let mut end = begin_local_turn_preparation(&trace, PreparationStage::Hooks, clock);
        end.end(None);
        end.end(Some(LocalTurnPreparationOutcome::Failed));
        observation.unsubscribe();
        let facts = seen
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .clone();
        assert_eq!(facts.len(), 2);
        assert_eq!(facts[0].id, "prepare:0");
        assert_eq!(
            facts[1].outcome,
            Some(LocalTurnPreparationOutcome::Completed)
        );
        assert_eq!(facts[1].end, Some(1_000.0));
    }
}
