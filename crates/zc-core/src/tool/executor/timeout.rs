//! Port of `apps/zcode-cli/packages/core/src/tool/executor/timeout.ts` (229 lines): the
//! pausable tool deadline, the admission clock observer, `executeWithTimeout`, the timeout
//! resolution of an entry and the parent-to-child abort link.
//!
//! Differences:
//! - [`ToolDeadline`] takes the clock (`Arc<dyn Clock>`) the TypeScript reads globally
//!   (`setTimeout`, `Date.now()` = `wall_ms`); it is a shared handle (clones share one state,
//!   as the call runner and the admission observer share the JavaScript object). `onExpire` is
//!   called after the state lock is released.
//! - [`execute_with_timeout`]: the handler runs on a `zc_rt::registry` thread with its own clone
//!   of the context; the first of handler result, deadline expiry and abort settles a
//!   `Resolver`, and the settle runs the cleanup at once (deadline cleared, abort listener
//!   removed), as `resolveOnce` / `rejectOnce` do. A handler result that arrives after the
//!   context's token fired yields to the abort (JavaScript runs the abort listener inside
//!   `abort()`; zc-rt wakes waiters before it runs listeners). A handler that does not stop
//!   after the abort keeps running on its thread, as the JavaScript promise does; the registry
//!   joins it at shutdown. `abortController.abort(error)` is `cancel(CancelReason::Timeout)`: the token
//!   carries the reason kind, not the error object. A panicking handler (JavaScript has no
//!   panics; the nearest is a thrown non-core error) settles the call with a
//!   `tool_execution_failed` error naming the panic, instead of leaving the wait without an
//!   answer.
//! - `resolveTimeoutMs`: the contracts declaration always carries the timeout policy, so
//!   `policy?.defaultMs` is the timed policy's `default_ms`; numbers from the input are `f64`.
//! - `linkAbortSignal` returns the unlink function as a boxed closure.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;

use serde_json::{Map, Value};
use zc_contracts::errors::{CoreErrorType, CreateCoreErrorOptions, create_core_error};
use zc_contracts::events::session_events::{SessionEvent, SessionEventType};
use zc_contracts::tools::contract::ToolTimeoutPolicy;
use zc_rt::{CancelReason, CancelToken, Clock, Scheduled, deferred};

use super::super::types::{ToolEntry, ToolError, ToolExecutionContext, ToolExecutionModelContext};
use super::utils::is_record;

type ExpireCallback = Arc<dyn Fn() + Send + Sync>;

struct DeadlineState {
    remaining_ms: Option<i64>,
    timer: Option<Scheduled>,
    armed_at: i64,
    paused_at: i64,
    pause_depth: u32,
    queued_total_ms: i64,
    on_expire: Option<ExpireCallback>,
}

/// `ToolDeadline`: the pausable tool deadline.
///
/// While a model request inside the tool queues before the process-wide admission gate, the
/// clock pauses; with the ticket it resumes, and the remaining time is conserved. The timeout
/// guards against "the provider hung", not "our own queue is long": otherwise a gate that lowers
/// the cap would push WebSearch / WebFetch one by one into 60 s timeouts, the model would search
/// again, and the more it is throttled the noisier it gets (7 such cancels in one deep-research
/// run). Several concurrent requests take the union (a counter); backoff sleeps do not pause
/// (that is the provider being slow); without `timeoutMs` only the queued time is accumulated
/// and nothing is timed.
#[derive(Clone)]
pub struct ToolDeadline {
    /// `timeoutMs`.
    pub timeout_ms: Option<i64>,
    clock: Arc<dyn Clock>,
    state: Arc<Mutex<DeadlineState>>,
}

impl std::fmt::Debug for ToolDeadline {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ToolDeadline")
            .field("timeout_ms", &self.timeout_ms)
            .field("queued_ms", &self.queued_ms())
            .finish()
    }
}

impl ToolDeadline {
    /// `new ToolDeadline(timeoutMs)` on `clock`.
    pub fn new(timeout_ms: Option<i64>, clock: Arc<dyn Clock>) -> Self {
        ToolDeadline {
            timeout_ms,
            clock,
            state: Arc::new(Mutex::new(DeadlineState {
                remaining_ms: timeout_ms,
                timer: None,
                armed_at: 0,
                paused_at: 0,
                pause_depth: 0,
                queued_total_ms: 0,
                on_expire: None,
            })),
        }
    }

    fn lock(&self) -> MutexGuard<'_, DeadlineState> {
        self.state
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    /// `start(onExpire)`.
    pub fn start(&self, on_expire: ExpireCallback) {
        let mut state = self.lock();
        state.on_expire = Some(on_expire);
        self.arm(&mut state);
    }

    /// `pause()`.
    pub fn pause(&self) {
        let timer = {
            let mut state = self.lock();
            state.pause_depth += 1;
            if state.pause_depth != 1 {
                return;
            }
            state.paused_at = self.clock.wall_ms();
            let Some(timer) = state.timer.take() else {
                return;
            };
            state.remaining_ms =
                Some((state.remaining_ms.unwrap_or(0) - (state.paused_at - state.armed_at)).max(0));
            timer
        };
        drop(timer);
    }

    /// `resume()`.
    pub fn resume(&self) {
        let mut state = self.lock();
        if state.pause_depth == 0 {
            return;
        }
        state.pause_depth -= 1;
        if state.pause_depth != 0 {
            return;
        }
        state.queued_total_ms += self.clock.wall_ms() - state.paused_at;
        self.arm(&mut state);
    }

    /// `clear()`.
    pub fn clear(&self) {
        let (timer, on_expire) = {
            let mut state = self.lock();
            (state.timer.take(), state.on_expire.take())
        };
        drop(timer);
        drop(on_expire);
    }

    /// `queuedMs`: the accumulated queued time, including a pause still running; the timeout
    /// error's context carries it, to tell "slow" from "waiting".
    pub fn queued_ms(&self) -> i64 {
        let state = self.lock();
        state.queued_total_ms
            + if state.pause_depth > 0 {
                self.clock.wall_ms() - state.paused_at
            } else {
                0
            }
    }

    fn arm(&self, state: &mut DeadlineState) {
        let Some(remaining_ms) = state.remaining_ms else {
            return;
        };
        if state.on_expire.is_none() || state.pause_depth > 0 {
            return;
        }
        state.armed_at = self.clock.wall_ms();
        let shared = Arc::downgrade(&self.state);
        state.timer = Some(self.clock.schedule(
            Duration::from_millis(remaining_ms.max(0) as u64),
            Box::new(move || {
                let Some(shared) = shared.upgrade() else {
                    return;
                };
                let (timer, on_expire) = {
                    let mut state = shared
                        .lock()
                        .unwrap_or_else(|poisoned| poisoned.into_inner());
                    (state.timer.take(), state.on_expire.clone())
                };
                drop(timer);
                if let Some(on_expire) = on_expire {
                    on_expire();
                }
            }),
        ));
    }
}

/// `observeToolAdmissionClock(event, toolCallId, deadline)`: reads both ends of the admission
/// wait from this call's own model status events (`queued` pauses, `admitted` resumes). Only
/// events carrying this toolCallId count: the same emitEvent also carries other tool calls'
/// statuses.
pub fn observe_tool_admission_clock(
    event: &SessionEvent,
    tool_call_id: &str,
    deadline: &ToolDeadline,
) {
    if event.type_ != SessionEventType::ModelNetworkStatus {
        return;
    }
    let payload = &event.payload;
    if payload.get("toolCallId").and_then(Value::as_str) != Some(tool_call_id) {
        return;
    }
    match payload.get("type").and_then(Value::as_str) {
        Some("model_request_queued") => deadline.pause(),
        Some("model_request_admitted") => deadline.resume(),
        _ => {}
    }
}

fn cancelled_message(entry: &ToolEntry) -> String {
    entry.declaration.cancellation.user_visible_message.clone()
}

fn cleanup_name(entry: &ToolEntry) -> Value {
    serde_json::to_value(entry.declaration.cancellation.cleanup).unwrap_or(Value::Null)
}

/// `executeWithTimeout(handler, input, context, deadline, abortController, entry)`.
pub fn execute_with_timeout<TInput, TOutput, F>(
    handler: F,
    input: TInput,
    context: &ToolExecutionContext,
    deadline: &ToolDeadline,
    abort_controller: &CancelToken,
    entry: &ToolEntry,
) -> Result<TOutput, ToolError>
where
    TInput: Send + 'static,
    TOutput: Send + 'static,
    F: FnOnce(TInput, &ToolExecutionContext) -> Result<TOutput, ToolError> + Send + 'static,
{
    if context.cancel.is_cancelled() {
        return Err(Box::new(create_core_error(
            CoreErrorType::ToolCancelled,
            &cancelled_message(entry),
            None,
        )));
    }

    let (resolver, outcome) = deferred::<Result<TOutput, ToolError>>();
    let timed_out = Arc::new(AtomicBool::new(false));
    let abort_guard: Arc<Mutex<Option<zc_rt::CancelGuard>>> = Arc::new(Mutex::new(None));
    // `cleanup` + `resolveOnce` / `rejectOnce`: the first settle wins and cleans up at once.
    let settle_once = {
        let deadline = deadline.clone();
        let abort_guard = Arc::clone(&abort_guard);
        Arc::new(move |result: Result<TOutput, ToolError>| {
            if resolver.try_resolve(result).is_ok() {
                deadline.clear();
                let guard = abort_guard
                    .lock()
                    .unwrap_or_else(|poisoned| poisoned.into_inner())
                    .take();
                drop(guard);
            }
        })
    };

    // A tool without a timeout keeps the parent abort listener but creates no wall-clock timer
    // (deadline.start is a no-op for an absent timeoutMs).
    let timeout_ms = deadline.timeout_ms;
    {
        let timed_out = Arc::clone(&timed_out);
        let settle_once = Arc::clone(&settle_once);
        let deadline_for_context = deadline.clone();
        let abort_controller = abort_controller.clone();
        let cancellation = cleanup_name(entry);
        let tool_name = entry.metadata.name.clone();
        deadline.start(Arc::new(move || {
            timed_out.store(true, Ordering::SeqCst);
            let mut context = Map::new();
            context.insert("cancellation".into(), cancellation.clone());
            context.insert(
                "queuedMs".into(),
                Value::from(deadline_for_context.queued_ms()),
            );
            context.insert(
                "timeoutMs".into(),
                timeout_ms.map(Value::from).unwrap_or(Value::Null),
            );
            context.insert("toolName".into(), Value::String(tool_name.clone()));
            let error = create_core_error(
                CoreErrorType::ToolTimeout,
                &format!(
                    "Tool execution timed out after {}ms",
                    timeout_ms
                        .map(|timeout_ms| timeout_ms.to_string())
                        .unwrap_or_else(|| "undefined".into())
                ),
                Some(CreateCoreErrorOptions {
                    context: Some(context),
                    recoverable: Some(true),
                    ..CreateCoreErrorOptions::default()
                }),
            );
            abort_controller.cancel(CancelReason::Timeout);
            settle_once(Err(Box::new(error)));
        }));
    }

    let abort_handler = {
        let timed_out = Arc::clone(&timed_out);
        let settle_once = Arc::clone(&settle_once);
        let message = cancelled_message(entry);
        let cancellation = cleanup_name(entry);
        let tool_name = entry.metadata.name.clone();
        move |_reason: &CancelReason| {
            if timed_out.load(Ordering::SeqCst) {
                return;
            }
            let mut context = Map::new();
            context.insert("cancellation".into(), cancellation);
            context.insert("toolName".into(), Value::String(tool_name));
            settle_once(Err(Box::new(create_core_error(
                CoreErrorType::ToolCancelled,
                &message,
                Some(CreateCoreErrorOptions {
                    context: Some(context),
                    recoverable: Some(true),
                    ..CreateCoreErrorOptions::default()
                }),
            ))));
        }
    };
    let guard = context.cancel.on_cancel(abort_handler);
    *abort_guard
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner()) = Some(guard);
    if outcome.is_resolved() {
        // The abort fired while the listener was being added: its settle already ran, and the
        // guard stored after it must not outlive the call.
        let guard = abort_guard
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .take();
        drop(guard);
    }

    let handler_context = context.clone();
    let settle_handler = Arc::clone(&settle_once);
    drop(zc_rt::registry::spawn(
        &format!("tool-{}", entry.metadata.name),
        move || {
            let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                handler(input, &handler_context)
            }));
            // JavaScript runs the abort listener inside `abort()`, before any later settle: a
            // result that arrives after the token fired yields to the abort listener (or the
            // deadline that fired it), which settles the call.
            if handler_context.cancel.is_cancelled() {
                return;
            }
            settle_handler(match result {
                Ok(result) => result,
                Err(panic) => Err(Box::new(create_core_error(
                    CoreErrorType::ToolExecutionFailed,
                    &format!("Tool handler panicked: {}", panic_text(&*panic)),
                    None,
                ))),
            });
        },
    ));
    drop(settle_once);

    match outcome.wait(&CancelToken::new()) {
        Ok(result) => result,
        Err(error) => Err(Box::new(create_core_error(
            CoreErrorType::ToolExecutionFailed,
            &error.to_string(),
            None,
        ))),
    }
}

fn panic_text(panic: &(dyn std::any::Any + Send)) -> String {
    if let Some(text) = panic.downcast_ref::<&str>() {
        return (*text).to_string();
    }
    if let Some(text) = panic.downcast_ref::<String>() {
        return text.clone();
    }
    String::new()
}

/// `resolveTimeoutMs(entry, input, defaultTimeoutMs, context?)`.
pub fn resolve_timeout_ms(
    entry: &ToolEntry,
    input: &Value,
    default_timeout_ms: f64,
    context: Option<&ToolExecutionModelContext>,
) -> Option<i64> {
    let policy = match entry.declaration.timeout {
        ToolTimeoutPolicy::None(_) => return None,
        ToolTimeoutPolicy::Timed { policy, .. } => policy,
    };

    let default_ms = Some(policy.default_ms)
        .or(entry.metadata.timeout_ms)
        .map_or(default_timeout_ms, |timeout_ms| timeout_ms as f64);
    let entry_resolved_ms = entry
        .resolve_timeout_budget_ms
        .as_ref()
        .and_then(|resolve| resolve(input, context))
        .map(|timeout_ms| timeout_ms as f64);
    let call_number = |key: &str| -> Option<f64> {
        if policy.allow_call_override && is_record(input) {
            input.get(key).and_then(Value::as_f64)
        } else {
            None
        }
    };
    let requested_ms = entry_resolved_ms
        .or_else(|| call_number("timeout_ms"))
        .or_else(|| call_number("timeout"))
        .unwrap_or(default_ms);
    let capped_ms = match policy.max_ms {
        None => requested_ms,
        Some(max_ms) => requested_ms.min(max_ms as f64),
    };
    let cleanup_grace_ms = policy.cleanup_grace_ms.unwrap_or(0).max(0);
    Some((capped_ms.trunc().max(1.0)) as i64 + cleanup_grace_ms)
}

/// `linkAbortSignal(parentSignal, childController)`: aborts the child with the parent's reason;
/// returns the function that removes the link.
pub fn link_abort_signal(
    parent_signal: Option<&CancelToken>,
    child_controller: &CancelToken,
) -> Box<dyn FnOnce() + Send> {
    let Some(parent_signal) = parent_signal else {
        return Box::new(|| {});
    };

    let child = child_controller.clone();
    let abort_child = move |reason: &CancelReason| {
        if !child.is_cancelled() {
            child.cancel(reason.clone());
        }
    };

    if let Some(reason) = parent_signal.reason() {
        abort_child(&reason);
        return Box::new(|| {});
    }

    let guard = parent_signal.on_cancel(abort_child);
    Box::new(move || drop(guard))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use zc_contracts::tools::contract::{
        NoToolTimeoutPolicy, TimedToolTimeoutPolicy, ToolCancellationCleanup,
    };
    use zc_rt::FakeClock;

    fn deadline(timeout_ms: Option<i64>, clock: &FakeClock) -> ToolDeadline {
        ToolDeadline::new(timeout_ms, Arc::new(clock.clone()))
    }

    fn expiry_flag(deadline: &ToolDeadline) -> Arc<AtomicBool> {
        let expired = Arc::new(AtomicBool::new(false));
        let flag = Arc::clone(&expired);
        deadline.start(Arc::new(move || flag.store(true, Ordering::SeqCst)));
        expired
    }

    fn expired(flag: &AtomicBool) -> bool {
        flag.load(Ordering::SeqCst)
    }

    // Ported from tests/tool-deadline.test.ts, describe("ToolDeadline").

    #[test]
    fn a_pause_stops_the_clock_and_conserves_the_remaining_time() {
        let clock = FakeClock::new(0);
        let deadline = deadline(Some(1000), &clock);
        let flag = expiry_flag(&deadline);
        clock.advance(Duration::from_millis(300));
        deadline.pause();
        clock.advance(Duration::from_millis(5000));
        assert!(!expired(&flag));
        deadline.resume();
        assert_eq!(deadline.queued_ms(), 5000);
        clock.advance(Duration::from_millis(650));
        assert!(!expired(&flag));
        clock.advance(Duration::from_millis(60));
        assert!(expired(&flag));
    }

    #[test]
    fn concurrent_requests_take_the_union_and_a_pause_before_start_counts() {
        let clock = FakeClock::new(0);
        let deadline = deadline(Some(100), &clock);
        deadline.pause();
        let flag = expiry_flag(&deadline);
        deadline.pause();
        clock.advance(Duration::from_millis(1000));
        deadline.resume();
        clock.advance(Duration::from_millis(1000));
        assert!(!expired(&flag));
        deadline.resume();
        clock.advance(Duration::from_millis(99));
        assert!(!expired(&flag));
        clock.advance(Duration::from_millis(2));
        assert!(expired(&flag));
        assert_eq!(deadline.queued_ms(), 2000);
    }

    #[test]
    fn an_untimed_tool_only_accumulates_and_a_cleared_one_never_fires() {
        let clock = FakeClock::new(0);
        let untimed = deadline(None, &clock);
        let flag = expiry_flag(&untimed);
        untimed.pause();
        clock.advance(Duration::from_millis(10_000));
        untimed.resume();
        assert!(!expired(&flag));
        assert_eq!(untimed.queued_ms(), 10_000);

        let cleared = deadline(Some(50), &clock);
        let flag = expiry_flag(&cleared);
        cleared.clear();
        clock.advance(Duration::from_millis(100));
        assert!(!expired(&flag));
        assert_eq!(clock.pending_tasks(), 0);
    }

    fn status_event(event_type: SessionEventType, payload: Value) -> SessionEvent {
        serde_json::from_value(json!({
            "id": "event-1",
            "sessionId": "session-1",
            "type": event_type,
            "timestamp": "2026-01-01T00:00:00.000Z",
            "traceId": "trace-1",
            "sequenceNumber": 1,
            "payload": payload,
        }))
        .expect("the test event is a session event")
    }

    #[test]
    fn the_admission_observer_counts_only_this_calls_queued_and_admitted() {
        let clock = FakeClock::new(0);
        let deadline = deadline(Some(100), &clock);
        let flag = expiry_flag(&deadline);
        let status = |kind: &str, tool_call_id: &str| {
            status_event(
                SessionEventType::ModelNetworkStatus,
                json!({ "type": kind, "toolCallId": tool_call_id }),
            )
        };
        observe_tool_admission_clock(&status("model_request_queued", "other"), "mine", &deadline);
        clock.advance(Duration::from_millis(60));
        observe_tool_admission_clock(&status("model_request_queued", "mine"), "mine", &deadline);
        clock.advance(Duration::from_millis(1000));
        assert!(!expired(&flag));
        observe_tool_admission_clock(&status("model_request_admitted", "mine"), "mine", &deadline);
        clock.advance(Duration::from_millis(45));
        assert!(expired(&flag));
        // A non-status event does not move the clock.
        observe_tool_admission_clock(
            &status_event(SessionEventType::ToolCallStarted, json!({})),
            "mine",
            &deadline,
        );
    }

    fn entry(timeout: ToolTimeoutPolicy, metadata_timeout_ms: Option<i64>) -> ToolEntry {
        let mut entry = crate::tool::handlers::read::read_tool_entry();
        entry.metadata.name = "Probe".into();
        entry.metadata.timeout_ms = metadata_timeout_ms;
        entry.declaration.timeout = timeout;
        entry.declaration.cancellation.cleanup = ToolCancellationCleanup::BestEffort;
        entry.declaration.cancellation.user_visible_message = "Probe stopped".into();
        entry
    }

    fn timed(
        default_ms: i64,
        max_ms: Option<i64>,
        allow_call_override: bool,
        cleanup_grace_ms: Option<i64>,
    ) -> ToolTimeoutPolicy {
        ToolTimeoutPolicy::Timed {
            explicit_kind: true,
            policy: TimedToolTimeoutPolicy {
                default_ms,
                max_ms,
                allow_call_override,
                cleanup_grace_ms,
            },
        }
    }

    #[test]
    fn resolved_timeouts_match_the_original() {
        // Pinned by lanes/t7/timeout_probe.ts ("resolve ..."); the probe's grace of 6000.7 ms is
        // 6000 here (the contracts policy holds integer milliseconds), the same result.
        let cases = [
            (
                ToolTimeoutPolicy::None(NoToolTimeoutPolicy {}),
                json!({ "timeout_ms": 5 }),
                None,
            ),
            (
                timed(250, None, false, None),
                json!({ "timeout_ms": 5 }),
                Some(250),
            ),
            (
                timed(250, Some(900), true, Some(6000)),
                json!({ "timeout_ms": 1200.9, "timeout": 3 }),
                Some(6900),
            ),
            (
                timed(250, Some(900), true, None),
                json!({ "timeout": 0.4 }),
                Some(1),
            ),
            (
                timed(250, None, false, None),
                json!({ "timeout": 30 }),
                Some(250),
            ),
            (timed(250, None, true, None), json!([1]), Some(250)),
            (timed(250, None, false, Some(-5)), json!({}), Some(250)),
        ];
        for (policy, input, expected) in cases {
            assert_eq!(
                resolve_timeout_ms(&entry(policy, Some(777)), &input, 300_000.0, None),
                expected
            );
        }
    }

    fn error_fields(error: &ToolError) -> Value {
        let mut fields = json!({
            "type": error.type_.as_str(),
            "code": error.code,
            "message": error.message,
            "recoverable": error.recoverable,
        });
        if let Some(context) = &error.context {
            fields["context"] = Value::Object(context.clone());
        }
        fields
    }

    #[test]
    fn execution_outcomes_match_the_original() {
        // Pinned by lanes/t7/timeout_probe.ts ("timeout", "cancelled before", "cancelled while
        // running", "success"). Each handler thread reports its end through a latch.
        let clock = FakeClock::new(0);
        let probe = entry(timed(50, None, false, None), None);

        let controller = CancelToken::new();
        let context =
            ToolExecutionContext::new("call-1", "session-1", "/wd", "/wd", controller.clone());
        let ended = zc_rt::Latch::new();
        let handler_ended = ended.clone();
        let call_deadline = deadline(Some(50), &clock);
        let advancing = clock.clone();
        let advancer = zc_rt::registry::spawn("t7-timeout-advance", move || {
            // Advance only once the deadline's timer is scheduled (bounded at 10 s).
            for _ in 0..10_000 {
                if advancing.pending_tasks() > 0 {
                    break;
                }
                std::thread::sleep(Duration::from_millis(1));
            }
            advancing.advance(Duration::from_millis(50));
        });
        let result = execute_with_timeout(
            move |_input: (), context: &ToolExecutionContext| -> Result<(), ToolError> {
                let _ = context.cancel.wait(Duration::from_secs(10));
                handler_ended.set();
                Err(Box::new(create_core_error(
                    CoreErrorType::ToolExecutionFailed,
                    "late",
                    None,
                )))
            },
            (),
            &context,
            &call_deadline,
            &controller,
            &probe,
        );
        let error = result.expect_err("the handler outlives the deadline");
        let mut fields = error_fields(&error);
        fields["context"]["queuedMs"] = json!("<ms>");
        assert_eq!(
            fields,
            json!({"type":"tool_timeout","code":"TOOL_TIMEOUT",
                "message":"Tool execution timed out after 50ms",
                "context":{"cancellation":"bestEffort","queuedMs":"<ms>","timeoutMs":50,
                "toolName":"Probe"},"recoverable":true})
        );
        assert_eq!(controller.reason(), Some(CancelReason::Timeout));
        assert!(ended.wait(&CancelToken::new()).is_ok());
        assert!(advancer.join().is_ok());

        let aborted = CancelToken::new();
        aborted.cancel(CancelReason::User);
        let context =
            ToolExecutionContext::new("call-2", "session-1", "/wd", "/wd", aborted.clone());
        let error = execute_with_timeout(
            |_input: (), _context: &ToolExecutionContext| Ok(1),
            (),
            &context,
            &deadline(Some(50), &clock),
            &aborted,
            &probe,
        )
        .expect_err("an aborted call does not start");
        assert_eq!(
            error_fields(&error),
            json!({"type":"tool_cancelled","code":"TOOL_CANCELLED","message":"Probe stopped",
                "recoverable":false})
        );

        let controller = CancelToken::new();
        let context =
            ToolExecutionContext::new("call-3", "session-1", "/wd", "/wd", controller.clone());
        let ended = zc_rt::Latch::new();
        let handler_ended = ended.clone();
        let started = zc_rt::Latch::new();
        let handler_started = started.clone();
        let aborter_controller = controller.clone();
        let aborter = zc_rt::registry::spawn("t7-timeout-abort", move || {
            let _ = started.wait(&CancelToken::new());
            aborter_controller.cancel(CancelReason::User);
        });
        let untimed = entry(ToolTimeoutPolicy::None(NoToolTimeoutPolicy {}), None);
        let error = execute_with_timeout(
            move |_input: (), context: &ToolExecutionContext| -> Result<(), ToolError> {
                handler_started.set();
                let _ = context.cancel.wait(Duration::from_secs(10));
                handler_ended.set();
                Ok(())
            },
            (),
            &context,
            &deadline(None, &clock),
            &controller,
            &untimed,
        )
        .expect_err("the abort settles the call");
        assert_eq!(
            error_fields(&error),
            json!({"type":"tool_cancelled","code":"TOOL_CANCELLED","message":"Probe stopped",
                "context":{"cancellation":"bestEffort","toolName":"Probe"},"recoverable":true})
        );
        assert!(ended.wait(&CancelToken::new()).is_ok());
        assert!(aborter.join().is_ok());

        let context =
            ToolExecutionContext::new("call-4", "session-1", "/wd", "/wd", CancelToken::new());
        let result = execute_with_timeout(
            |input: i64, _context: &ToolExecutionContext| Ok(input + 1),
            41,
            &context,
            &deadline(Some(1000), &clock),
            &CancelToken::new(),
            &probe,
        );
        assert_eq!(result.ok(), Some(42));
    }

    #[test]
    fn the_link_aborts_the_child_with_the_parents_reason_until_it_is_removed() {
        let child = CancelToken::new();
        link_abort_signal(None, &child)();
        let parent = CancelToken::new();
        let unlink = link_abort_signal(Some(&parent), &child);
        parent.cancel(CancelReason::Superseded);
        assert_eq!(child.reason(), Some(CancelReason::Superseded));
        unlink();

        let parent = CancelToken::new();
        let child = CancelToken::new();
        let unlink = link_abort_signal(Some(&parent), &child);
        unlink();
        parent.cancel(CancelReason::User);
        assert!(!child.is_cancelled());

        let child = CancelToken::new();
        link_abort_signal(Some(&parent), &child)();
        assert_eq!(child.reason(), Some(CancelReason::User));
    }
}
