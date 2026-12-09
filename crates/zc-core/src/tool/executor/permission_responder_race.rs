//! Port of `apps/zcode-cli/packages/core/src/tool/executor/permission-responder-race.ts` (93
//! lines): the concurrent race between the PermissionRequest hook chain and the interactive
//! broker.
//!
//! The old path awaited the hook chain serially after emitPermissionRequested, and the broker's
//! answer deferred was registered only after the hooks returned. While a synchronous hook (a
//! bridge that forwards the permission request to an external UI and blocks for the external
//! click) hung, the confirmation was already visible to the user, but every click was dropped by
//! resolveInteraction as "no match, idempotent success": the confirmation died for good and the
//! turn hung for good. The fix: both responders start concurrently, the first answer decides,
//! the loser is aborted at once and not awaited.
//!
//! Differences: the two responders run on `zc_rt::registry` threads (broker first) and settle
//! one `Resolver`; the losing side's token is cancelled (`CancelReason::Superseded`; JavaScript's
//! `abort()` without a reason) and its thread is not joined. The error type of the responders is
//! a type parameter (`unknown` in JavaScript). `onHookFailure` is called from the hook thread.

use std::sync::{Arc, Mutex, MutexGuard};

use zc_contracts::interfaces::permission_port::PermissionBrokerResult;
use zc_rt::{CancelReason, CancelToken, Resolver, deferred};

use super::timeout::link_abort_signal;

/// `claimResponse`: claims the race for the broker while it commits an answer; `false` when the
/// race is already settled or the broker side was aborted.
pub type ClaimResponse = Arc<dyn Fn() -> bool + Send + Sync>;

/// `runHooks`.
pub type RunHooks<E> =
    Box<dyn FnOnce(CancelToken) -> Result<Option<PermissionBrokerResult>, E> + Send>;

/// `requestBroker`.
pub type RequestBroker<E> =
    Box<dyn FnOnce(CancelToken, ClaimResponse) -> Result<PermissionBrokerResult, E> + Send>;

/// `PermissionResponderRaceInput`.
pub struct PermissionResponderRaceInput<E> {
    /// The hook chain responder. `Ok(None)` means no decision (it withdraws and the broker waits
    /// alone); an error withdraws as well and is reported through `on_hook_failure`: an
    /// infrastructure failure of a helper responder must not deny on the user's behalf.
    pub run_hooks: RunHooks<E>,
    /// The broker responder. Its answer channel (the v4 interaction deferred / the TUI approval
    /// queue) must be set up synchronously inside this call: that is what makes a visible
    /// confirmation answerable, guaranteed by the existing broker contract. A rejection
    /// (timeout, cancel, fail-closed) propagates as it is when no hook won, with the same error
    /// shape as the old serial path.
    pub request_broker: RequestBroker<E>,
    /// The outer turn cancel signal: aborts both sides; the broker's rejection then propagates
    /// as above.
    pub signal: Option<CancelToken>,
    /// Called when the hook chain fails while the race is still open (the caller logs a warning).
    pub on_hook_failure: Option<Box<dyn FnOnce(E) + Send>>,
}

/// `PermissionResponderRaceOutcome["source"]`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PermissionResponderSource {
    /// `"hook"`
    Hook,
    /// `"broker"`
    Broker,
}

/// `PermissionResponderRaceOutcome`.
#[derive(Debug, Clone, PartialEq)]
pub struct PermissionResponderRaceOutcome {
    /// The decision.
    pub result: PermissionBrokerResult,
    /// Who decided.
    pub source: PermissionResponderSource,
}

#[derive(Default)]
struct RaceState {
    settled: bool,
    broker_claimed: bool,
}

/// Resolves the race when dropped: the outcome becomes visible only after the loser's abort was
/// issued, and it is still delivered when an abort callback panics.
struct DeliverOnDrop<'a, E> {
    resolver: &'a Resolver<Result<PermissionResponderRaceOutcome, E>>,
    outcome: Option<Result<PermissionResponderRaceOutcome, E>>,
}

impl<E> Drop for DeliverOnDrop<'_, E> {
    fn drop(&mut self) {
        if let Some(outcome) = self.outcome.take() {
            drop(self.resolver.try_resolve(outcome));
        }
    }
}

struct Race<E> {
    state: Mutex<RaceState>,
    resolver: Resolver<Result<PermissionResponderRaceOutcome, E>>,
}

impl<E> Race<E> {
    fn lock(&self) -> MutexGuard<'_, RaceState> {
        self.state
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    /// `settle(action, abortLoser)`: the first call wins.
    fn settle(
        &self,
        outcome: Result<PermissionResponderRaceOutcome, E>,
        abort_loser: &CancelToken,
    ) {
        {
            let mut state = self.lock();
            if state.settled {
                return;
            }
            state.settled = true;
        }
        // The loser is aborted BEFORE the outcome becomes visible. In the original, `resolve`
        // only queues the awaiter's continuation and `abortLoser()` runs in the same tick, so
        // whoever reads the outcome finds the loser already aborted (the original's tests
        // assert it). On threads the waiter can wake between the two calls: measured as 2
        // failed runs in 600 of this module's tests before this order. The guard keeps the
        // original's other property: the outcome is delivered even if an abort callback
        // panics, as the promise is resolved before `abortLoser()` can throw.
        let deliver = DeliverOnDrop {
            resolver: &self.resolver,
            outcome: Some(outcome),
        };
        abort_loser.cancel(CancelReason::Superseded);
        drop(deliver);
    }
}

/// `racePermissionResponders(input)`.
pub fn race_permission_responders<E: Send + 'static>(
    input: PermissionResponderRaceInput<E>,
) -> Result<PermissionResponderRaceOutcome, E> {
    let hook_controller = CancelToken::new();
    let broker_controller = CancelToken::new();
    let unlink_hook = link_abort_signal(input.signal.as_ref(), &hook_controller);
    let unlink_broker = link_abort_signal(input.signal.as_ref(), &broker_controller);

    let (resolver, outcome) = deferred::<Result<PermissionResponderRaceOutcome, E>>();
    let race = Arc::new(Race {
        state: Mutex::new(RaceState::default()),
        resolver,
    });

    // The broker starts first: requestPermission registers the answer deferred synchronously,
    // so a click on a visible confirmation always has somewhere to go, and the hooks get no
    // exclusive window.
    let claim_response: ClaimResponse = {
        let race = Arc::clone(&race);
        let broker_signal = broker_controller.clone();
        let hook_controller = hook_controller.clone();
        Arc::new(move || {
            {
                let mut state = race.lock();
                if state.settled || broker_signal.is_cancelled() {
                    return false;
                }
                state.broker_claimed = true;
            }
            hook_controller.cancel(CancelReason::Superseded);
            true
        })
    };
    {
        let race = Arc::clone(&race);
        let broker_signal = broker_controller.clone();
        let hook_controller = hook_controller.clone();
        let request_broker = input.request_broker;
        drop(zc_rt::registry::spawn("permission-broker", move || {
            match request_broker(broker_signal, claim_response) {
                Ok(result) => race.settle(
                    Ok(PermissionResponderRaceOutcome {
                        result,
                        source: PermissionResponderSource::Broker,
                    }),
                    &hook_controller,
                ),
                // A rejection caused by our own abort of the broker after a hook win is our own
                // cancel and is swallowed (the race is settled); a rejection while the race is
                // open (timeout, outer cancel, fail-closed) is a real error and propagates.
                Err(error) => race.settle(Err(error), &hook_controller),
            }
        }));
    }

    {
        let race = Arc::clone(&race);
        let hook_signal = hook_controller.clone();
        let broker_controller = broker_controller.clone();
        let run_hooks = input.run_hooks;
        let on_hook_failure = input.on_hook_failure;
        drop(zc_rt::registry::spawn("permission-hooks", move || {
            match run_hooks(hook_signal) {
                Ok(decision) => {
                    // No decision = withdrawal: the race state does not move, the broker goes on
                    // waiting alone.
                    let Some(decision) = decision else {
                        return;
                    };
                    if race.lock().broker_claimed {
                        return;
                    }
                    race.settle(
                        Ok(PermissionResponderRaceOutcome {
                            result: decision,
                            source: PermissionResponderSource::Hook,
                        }),
                        &broker_controller,
                    );
                }
                Err(error) => {
                    if race.lock().settled {
                        return;
                    }
                    if let Some(on_hook_failure) = on_hook_failure {
                        on_hook_failure(error);
                    }
                }
            }
        }));
    }
    drop(race);

    let outcome = outcome
        .wait(&CancelToken::new())
        .expect("the broker side always settles the race");
    unlink_hook();
    unlink_broker();
    outcome
}

#[cfg(test)]
mod tests {
    // Ported from tests/permission-responder-race.test.ts, describe("racePermissionResponders
    // (unit)"), its nine cases. A side that "never settles" in JavaScript blocks here until its
    // token fires, and every side reports its end through a latch the test waits for.
    use super::*;
    use std::time::Duration;
    use zc_contracts::events::session_events::PermissionDecision;
    use zc_rt::Latch;

    fn decision(decision: PermissionDecision, reason: Option<&str>) -> PermissionBrokerResult {
        PermissionBrokerResult {
            decision,
            reason: reason.map(str::to_string),
            ..serde_json::from_value::<PermissionBrokerResult>(serde_json::json!({
                "decision": "allow"
            }))
            .expect("a bare decision is a broker result")
        }
    }

    fn allow(reason: &str) -> PermissionBrokerResult {
        decision(PermissionDecision::Allow, Some(reason))
    }

    fn deny(reason: &str) -> PermissionBrokerResult {
        decision(PermissionDecision::Deny, Some(reason))
    }

    /// Blocks until `token` fires (bounded at 10 s), then reports through `ended`.
    fn hang(token: &CancelToken, ended: &Latch) {
        let _ = token.wait(Duration::from_secs(10));
        ended.set();
    }

    fn wait(latch: &Latch) {
        assert!(
            latch
                .wait_timeout(Duration::from_secs(10), &CancelToken::new())
                .unwrap_or(false)
        );
    }

    fn input(
        run_hooks: RunHooks<String>,
        request_broker: RequestBroker<String>,
    ) -> PermissionResponderRaceInput<String> {
        PermissionResponderRaceInput {
            run_hooks,
            request_broker,
            signal: None,
            on_hook_failure: None,
        }
    }

    #[test]
    fn a_broker_claim_excludes_a_late_hook_and_a_won_hook_cannot_be_claimed() {
        let (claims, claimed) = zc_rt::mailbox::<ClaimResponse>();
        let (answer_broker, broker_answer) = zc_rt::mailbox::<PermissionBrokerResult>();
        let (answer_hook, hook_answer) = zc_rt::mailbox::<PermissionBrokerResult>();
        let race = zc_rt::registry::spawn("t7-race-claim", move || {
            race_permission_responders(input(
                Box::new(move |_signal| Ok(hook_answer.recv(&CancelToken::new()).ok())),
                Box::new(move |_signal, claim| {
                    drop(claims.send(claim));
                    broker_answer
                        .recv(&CancelToken::new())
                        .map_err(|error| error.to_string())
                }),
            ))
        });
        let claim = claimed
            .recv(&CancelToken::new())
            .expect("the broker hands out its claim");
        assert!(claim());
        drop(answer_hook.send(decision(PermissionDecision::Deny, None)));
        drop(answer_broker.send(decision(PermissionDecision::Allow, None)));
        let outcome = race.join().expect("the race thread ends");
        assert_eq!(
            outcome.map(|outcome| outcome.source),
            Ok(PermissionResponderSource::Broker)
        );
        assert!(!claim());

        let (claims, claimed) = zc_rt::mailbox::<ClaimResponse>();
        let broker_ended = Latch::new();
        let ended = broker_ended.clone();
        let next = race_permission_responders(input(
            Box::new(|_signal| Ok(Some(decision(PermissionDecision::Deny, None)))),
            Box::new(move |signal, claim| {
                drop(claims.send(claim));
                hang(&signal, &ended);
                Err("aborted".to_string())
            }),
        ));
        assert_eq!(
            next.map(|outcome| outcome.source),
            Ok(PermissionResponderSource::Hook)
        );
        let claim = claimed
            .recv(&CancelToken::new())
            .expect("the broker hands out its claim");
        assert!(!claim());
        wait(&broker_ended);
    }

    #[test]
    fn resolves_with_the_broker_answer_while_hooks_never_settle_and_aborts_the_hook_side() {
        let hook_ended = Latch::new();
        let ended = hook_ended.clone();
        let (signals, hook_signal) = zc_rt::mailbox::<CancelToken>();
        let outcome = race_permission_responders(input(
            Box::new(move |signal| {
                drop(signals.send(signal.clone()));
                hang(&signal, &ended);
                Ok(None)
            }),
            Box::new(|_signal, _claim| Ok(allow("clicked in app"))),
        ));
        assert_eq!(
            outcome,
            Ok(PermissionResponderRaceOutcome {
                result: allow("clicked in app"),
                source: PermissionResponderSource::Broker,
            })
        );
        let hook_signal = hook_signal
            .recv(&CancelToken::new())
            .expect("the hook side ran");
        assert!(hook_signal.is_cancelled());
        wait(&hook_ended);
    }

    #[test]
    fn resolves_with_the_hook_decision_while_the_broker_never_settles_and_aborts_the_broker() {
        let broker_ended = Latch::new();
        let ended = broker_ended.clone();
        let (signals, broker_signal) = zc_rt::mailbox::<CancelToken>();
        let outcome = race_permission_responders(input(
            Box::new(|_signal| Ok(Some(deny("denied by hook")))),
            Box::new(move |signal, _claim| {
                drop(signals.send(signal.clone()));
                hang(&signal, &ended);
                Err("aborted".to_string())
            }),
        ));
        assert_eq!(
            outcome,
            Ok(PermissionResponderRaceOutcome {
                result: deny("denied by hook"),
                source: PermissionResponderSource::Hook,
            })
        );
        let broker_signal = broker_signal
            .recv(&CancelToken::new())
            .expect("the broker side ran");
        assert!(broker_signal.is_cancelled());
        wait(&broker_ended);
    }

    #[test]
    fn keeps_waiting_for_the_broker_when_hooks_resolve_without_a_decision() {
        let (answer_broker, broker_answer) = zc_rt::mailbox::<PermissionBrokerResult>();
        let hook_ended = Latch::new();
        let ended = hook_ended.clone();
        let race = zc_rt::registry::spawn("t7-race-withdraw", move || {
            race_permission_responders(input(
                Box::new(move |_signal| {
                    ended.set();
                    Ok(None)
                }),
                Box::new(move |_signal, _claim| {
                    broker_answer
                        .recv(&CancelToken::new())
                        .map_err(|error| error.to_string())
                }),
            ))
        });
        // The hooks withdrew; the broker's answer still settles the whole race.
        wait(&hook_ended);
        drop(answer_broker.send(allow("late click")));
        assert_eq!(
            race.join().expect("the race thread ends"),
            Ok(PermissionResponderRaceOutcome {
                result: allow("late click"),
                source: PermissionResponderSource::Broker,
            })
        );
    }

    #[test]
    fn treats_a_hook_chain_failure_as_forfeiting_the_race_instead_of_denying() {
        let (answer_broker, broker_answer) = zc_rt::mailbox::<PermissionBrokerResult>();
        let (failures, failure) = zc_rt::mailbox::<String>();
        let race = zc_rt::registry::spawn("t7-race-hook-failure", move || {
            race_permission_responders(PermissionResponderRaceInput {
                run_hooks: Box::new(|_signal| Err("hook infrastructure exploded".to_string())),
                request_broker: Box::new(move |_signal, _claim| {
                    broker_answer
                        .recv(&CancelToken::new())
                        .map_err(|error| error.to_string())
                }),
                signal: None,
                on_hook_failure: Some(Box::new(move |error| drop(failures.send(error)))),
            })
        });
        assert_eq!(
            failure.recv(&CancelToken::new()).ok(),
            Some("hook infrastructure exploded".to_string())
        );
        drop(answer_broker.send(allow("user still decides")));
        assert_eq!(
            race.join().expect("the race thread ends"),
            Ok(PermissionResponderRaceOutcome {
                result: allow("user still decides"),
                source: PermissionResponderSource::Broker,
            })
        );
        assert!(failure.try_recv().is_none());
    }

    #[test]
    fn propagates_a_broker_rejection_when_no_hook_decision_arrived_and_aborts_hooks() {
        let hook_ended = Latch::new();
        let ended = hook_ended.clone();
        let (signals, hook_signal) = zc_rt::mailbox::<CancelToken>();
        let outcome = race_permission_responders(input(
            Box::new(move |signal| {
                drop(signals.send(signal.clone()));
                hang(&signal, &ended);
                Ok(None)
            }),
            Box::new(|_signal, _claim| Err("No permission client configured".to_string())),
        ));
        assert_eq!(outcome, Err("No permission client configured".to_string()));
        let hook_signal = hook_signal
            .recv(&CancelToken::new())
            .expect("the hook side ran");
        assert!(hook_signal.is_cancelled());
        wait(&hook_ended);
    }

    #[test]
    fn swallows_the_broker_rejection_caused_by_our_own_abort_after_a_hook_win() {
        let broker_ended = Latch::new();
        let ended = broker_ended.clone();
        let outcome = race_permission_responders(input(
            Box::new(|_signal| Ok(Some(allow("hook won")))),
            Box::new(move |signal, _claim| {
                hang(&signal, &ended);
                Err("aborted".to_string())
            }),
        ));
        assert_eq!(
            outcome.map(|outcome| outcome.source),
            Ok(PermissionResponderSource::Hook)
        );
        wait(&broker_ended);
    }

    #[test]
    fn settles_exactly_once_when_both_sides_decide_at_once() {
        let outcome = race_permission_responders(input(
            Box::new(|_signal| Ok(Some(deny("hook same tick")))),
            Box::new(|_signal, _claim| Ok(allow("broker same tick"))),
        ))
        .expect("one side wins");
        // The latch is first come, first served; the assertion is "exactly one winner", not
        // which one.
        let expected_reason = match outcome.source {
            PermissionResponderSource::Hook => "hook same tick",
            PermissionResponderSource::Broker => "broker same tick",
        };
        assert_eq!(outcome.result.reason.as_deref(), Some(expected_reason));
    }

    #[test]
    fn aborts_both_sides_when_the_outer_signal_fires_and_propagates_the_broker_rejection() {
        let outer = CancelToken::new();
        let hook_ended = Latch::new();
        let ended = hook_ended.clone();
        let (signals, hook_signal) = zc_rt::mailbox::<CancelToken>();
        let broker_started = Latch::new();
        let started = broker_started.clone();
        let race_signal = outer.clone();
        let race = zc_rt::registry::spawn("t7-race-outer", move || {
            race_permission_responders(PermissionResponderRaceInput {
                run_hooks: Box::new(move |signal| {
                    drop(signals.send(signal.clone()));
                    hang(&signal, &ended);
                    Ok(None)
                }),
                request_broker: Box::new(move |signal, _claim| {
                    started.set();
                    let _ = signal.wait(Duration::from_secs(10));
                    Err("cancelled by turn".to_string())
                }),
                signal: Some(race_signal),
                on_hook_failure: None,
            })
        });
        wait(&broker_started);
        outer.cancel(CancelReason::User);
        assert_eq!(
            race.join().expect("the race thread ends"),
            Err("cancelled by turn".to_string())
        );
        let hook_signal = hook_signal
            .recv(&CancelToken::new())
            .expect("the hook side ran");
        assert!(hook_signal.is_cancelled());
        wait(&hook_ended);
    }
}
