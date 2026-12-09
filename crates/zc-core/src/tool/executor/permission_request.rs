//! Port of `apps/zcode-cli/packages/core/src/tool/executor/permission-request.ts` (138 lines):
//! one permission request lifecycle. A user-once request and a re-judged request only switch
//! off the hook responder; they do not start another approval pipeline.
//!
//! Differences from the TypeScript:
//! - `requestPermission` blocks here (the contracts port). The `registered` promise is the
//!   `on_registered` callback of the request options: publishing (`emitPermissionRequested`)
//!   starts on its own thread when the broker calls it, as `registered.then(publish)` does.
//!   A broker that never calls it cannot be told apart from one that registers synchronously
//!   before blocking; for it the request is published when its call returns (the TypeScript
//!   publishes right after the synchronous call), so the event can follow the answer.
//! - `Promise.race([Promise.all([published, outcome]), cancellation])` is one `Resolver` that
//!   the first of these settles: a publish failure, the race's failure, or the race's success
//!   after the publish succeeded; the caller waits on it with the request's own controller, so
//!   a cancellation returns at once without waiting for a hung responder.
//! - The parameter object is [`RequestPermissionResponseParams`]; the error type of both
//!   responders is `RuntimeError` (`unknown` in JavaScript).

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use serde_json::{Map, Value};
use zc_contracts::errors::index::{CoreErrorType, CreateCoreErrorOptions, create_core_error};
use zc_contracts::interfaces::permission_port::{
    ClaimResponse, PermissionBrokerRequest, PermissionBrokerRequestOptions,
    PermissionOptionsPolicy, PermissionUpdate,
};
use zc_contracts::interfaces::session_port::CollaborationMode;
use zc_contracts::logging::logger::{LogContext, LogStatus};
use zc_contracts::tools::tool_result_metadata::ToolResultDisplayPayload;
use zc_contracts::tracing::tracer::{TraceContext, trace_context_to_log_context};
use zc_rt::{CancelReason, CancelToken, Clock, Latch, Resolver, SystemClock, deferred};

use super::events::{
    PermissionRequestedApproval, PermissionRequestedArgs, emit_permission_requested,
};
use super::hook_flow::{RunPermissionRequestHooksInput, run_permission_request_hooks};
use super::permission_responder_race::{
    PermissionResponderRaceInput, PermissionResponderRaceOutcome, race_permission_responders,
};
use super::timeout::link_abort_signal;
use super::types::ToolExecutorDeps;
use crate::permission::service::PermissionDecisionResult;
use crate::runtime::types::RuntimeError;
use crate::tool::types::ExecutableToolCall;

/// `params.approval`: what the approval shows and which options it offers.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct PermissionRequestApproval {
    /// `display`
    pub display: Option<ToolResultDisplayPayload>,
    /// `optionsPolicy`
    pub options_policy: Option<PermissionOptionsPolicy>,
}

/// The parameter object of `requestPermissionResponse`.
pub struct RequestPermissionResponseParams<'a> {
    /// `deps`
    pub deps: &'a ToolExecutorDeps,
    /// `toolCall`
    pub tool_call: &'a ExecutableToolCall,
    /// `input`
    pub input: &'a Value,
    /// `decision`
    pub decision: &'a PermissionDecisionResult,
    /// `mode`
    pub mode: CollaborationMode,
    /// `requestId`
    pub request_id: &'a str,
    /// `traceContext`
    pub trace_context: &'a TraceContext,
    /// `suggestedPermissionUpdates`
    pub suggested_permission_updates: &'a [PermissionUpdate],
    /// `approval`
    pub approval: Option<&'a PermissionRequestApproval>,
    /// `runHooks`
    pub run_hooks: bool,
    /// `signal`
    pub signal: Option<&'a CancelToken>,
}

/// The owned copies the responder threads and the publisher share.
struct RequestShared {
    deps: ToolExecutorDeps,
    tool_call: ExecutableToolCall,
    input: Value,
    decision: PermissionDecisionResult,
    mode: CollaborationMode,
    request_id: String,
    trace_context: TraceContext,
    suggested_permission_updates: Vec<PermissionUpdate>,
    approval: Option<PermissionRequestApproval>,
    controller: CancelToken,
    /// `registered`: the broker can now answer (set by `on_registered`, or when its call
    /// returns).
    registered: Latch,
    publish_started: AtomicBool,
    settled: Resolver<Result<PermissionResponderRaceOutcome, RuntimeError>>,
    /// `published`: `true` once published (or skipped after cancellation), `false` when the
    /// publish failed (its error settled the request).
    published: Resolver<bool>,
}

impl RequestShared {
    /// `publish`: the registration may come after the cancellation closed the request; an
    /// invalid request is never published again.
    fn publish(&self) {
        if self.controller.is_cancelled() {
            let _ = self.published.try_resolve(true);
            return;
        }
        let approval = PermissionRequestedApproval {
            approval_mode: self.decision.approval_mode,
            display: self
                .approval
                .as_ref()
                .and_then(|approval| approval.display.clone()),
            options_policy: self
                .approval
                .as_ref()
                .and_then(|approval| approval.options_policy),
        };
        let result = emit_permission_requested(
            &self.deps,
            &self.tool_call,
            PermissionRequestedArgs {
                input: &self.input,
                request_id: &self.request_id,
                risk_level: self.decision.risk_level,
                reason: self.decision.reason.as_deref(),
                suggested_permission_updates: &self.suggested_permission_updates,
            },
            &self.trace_context,
            Some(&approval),
        );
        match result {
            Ok(()) => drop(self.published.try_resolve(true)),
            Err(error) => {
                drop(self.settled.try_resolve(Err(error)));
                let _ = self.published.try_resolve(false);
            }
        }
    }

    /// Starts `publish` once (`published = registered ? registered.then(publish) : publish()`).
    fn start_publish(self: &Arc<Self>, on_own_thread: bool) {
        self.registered.set();
        if self.publish_started.swap(true, Ordering::SeqCst) {
            return;
        }
        if on_own_thread {
            let shared = Arc::clone(self);
            drop(zc_rt::registry::spawn("permission-publish", move || {
                shared.publish();
            }));
        } else {
            self.publish();
        }
    }

    /// The broker request of this lifecycle.
    fn broker_request(&self) -> PermissionBrokerRequest {
        PermissionBrokerRequest {
            input: self.input.clone(),
            mode: self.mode,
            request_id: self.request_id.clone(),
            requested_at: SystemClock::new().wall_ms(),
            reason: self
                .decision
                .reason
                .clone()
                .unwrap_or_else(|| "Tool requires approval".to_string()),
            risk_level: self.decision.risk_level,
            rule_id: self.decision.rule_id.clone(),
            session_id: self.deps.session_id.clone(),
            side_effect_scope: self.decision.side_effect_scope,
            suggested_permission_updates: Some(self.suggested_permission_updates.clone()),
            approval_mode: self.decision.approval_mode,
            options_policy: self
                .approval
                .as_ref()
                .and_then(|approval| approval.options_policy),
            tool_call_id: self.tool_call.id.clone(),
            tool_name: self.tool_call.name.clone(),
            trace_id: self.trace_context.trace_id.clone(),
            turn_id: self
                .trace_context
                .turn_id
                .clone()
                .or_else(|| self.deps.turn_id.clone()),
            origin: None,
        }
    }

    /// `onHookFailure`: the hook chain withdrew; the client decision is awaited.
    fn warn_hook_failure(&self, error: &RuntimeError) {
        let Some(logger) = &self.deps.logger else {
            return;
        };
        // The trace and event are kept after the responder wait moved to its own module, so a
        // hook's withdrawal can be correlated with the final user response.
        let mut context: LogContext = trace_context_to_log_context(&self.trace_context);
        context.event = Some("tool.permission.hook_race_forfeited".into());
        context.module = Some("core.tool.executor".into());
        context.status = Some(LogStatus::Waiting);
        context.tool_call_id = Some(self.tool_call.id.clone());
        let mut extra = Map::new();
        extra.insert("requestId".into(), Value::String(self.request_id.clone()));
        extra.insert(
            "toolName".into(),
            Value::String(self.tool_call.name.clone()),
        );
        extra.insert("errorMessage".into(), Value::String(error.message()));
        context.extra.extend(extra);
        logger.warn(
            "PermissionRequest hook chain failed; waiting for client decision",
            Some(&context),
        );
    }
}

fn permission_request_cancelled() -> RuntimeError {
    RuntimeError::from(create_core_error(
        CoreErrorType::ToolCancelled,
        "Permission request cancelled",
        Some(CreateCoreErrorOptions {
            recoverable: Some(true),
            ..Default::default()
        }),
    ))
}

/// `requestPermissionResponse(params)`.
pub fn request_permission_response(
    params: RequestPermissionResponseParams<'_>,
) -> Result<PermissionResponderRaceOutcome, RuntimeError> {
    let controller = CancelToken::new();
    let unlink = link_abort_signal(params.signal, &controller);
    let (settled, outcome_waiter) =
        deferred::<Result<PermissionResponderRaceOutcome, RuntimeError>>();
    let (published, published_waiter) = deferred::<bool>();
    let shared = Arc::new(RequestShared {
        deps: params.deps.clone(),
        tool_call: params.tool_call.clone(),
        input: params.input.clone(),
        decision: params.decision.clone(),
        mode: params.mode,
        request_id: params.request_id.to_string(),
        trace_context: params.trace_context.clone(),
        suggested_permission_updates: params.suggested_permission_updates.to_vec(),
        approval: params.approval.cloned(),
        controller: controller.clone(),
        registered: Latch::new(),
        publish_started: AtomicBool::new(false),
        settled,
        published,
    });
    let run_hooks = params.run_hooks;

    // Root cause: publishing first lets an immediate response arrive before the deferred is
    // registered; an asynchronous broker must say explicitly when registration is done.
    let request_broker = {
        let shared = Arc::clone(&shared);
        Box::new(
            move |broker_signal: CancelToken, claim_response: ClaimResponse| {
                let on_registered = {
                    let shared = Arc::clone(&shared);
                    Arc::new(move || shared.start_publish(true))
                };
                let response = shared.deps.permission_broker.request_permission(
                    &shared.broker_request(),
                    &PermissionBrokerRequestOptions {
                        claim_response: Some(claim_response),
                        cancel: Some(broker_signal),
                        timeout_ms: shared.deps.permission_timeout_ms,
                        on_registered: Some(on_registered),
                    },
                );
                // A broker that never signalled registration is published now.
                shared.start_publish(false);
                response.map_err(RuntimeError::from)
            },
        )
    };
    let hooks = {
        let shared = Arc::clone(&shared);
        Box::new(move |hook_signal: CancelToken| {
            if !run_hooks {
                return Ok(None);
            }
            // `if (registered) await registered`: the hooks start once the request can be
            // answered.
            if shared.registered.wait(&hook_signal).is_err() || hook_signal.is_cancelled() {
                return Ok(None);
            }
            run_permission_request_hooks(RunPermissionRequestHooksInput {
                deps: &shared.deps,
                tool_call: &shared.tool_call,
                input: &shared.input,
                request_id: &shared.request_id,
                permission_decision: &shared.decision,
                mode: shared.mode,
                trace_context: &shared.trace_context,
                cancel: &hook_signal,
            })
        })
    };
    let on_hook_failure = {
        let shared = Arc::clone(&shared);
        Box::new(move |error: RuntimeError| shared.warn_hook_failure(&error))
    };
    {
        let shared = Arc::clone(&shared);
        let signal = controller.clone();
        drop(zc_rt::registry::spawn("permission-request", move || {
            let outcome = race_permission_responders(PermissionResponderRaceInput {
                run_hooks: hooks,
                request_broker,
                signal: Some(signal),
                on_hook_failure: Some(on_hook_failure),
            });
            match outcome {
                // Registration/publishing and the answer must both complete before the call
                // may run.
                Ok(outcome) => {
                    if matches!(published_waiter.wait(&CancelToken::new()), Ok(true)) {
                        drop(shared.settled.try_resolve(Ok(outcome)));
                    }
                }
                Err(error) => drop(shared.settled.try_resolve(Err(error))),
            }
        }));
    }
    drop(shared);

    // Cancellation or a failed answer does not wait for a slow registration.
    let result = match outcome_waiter.wait(&controller) {
        Ok(settled) => settled.and_then(|outcome| {
            if params.signal.is_some_and(CancelToken::is_cancelled) {
                Err(permission_request_cancelled())
            } else {
                Ok(outcome)
            }
        }),
        Err(_) => Err(permission_request_cancelled()),
    };
    controller.cancel(CancelReason::Superseded);
    unlink();
    result
}

#[cfg(test)]
mod tests {
    // Every expected value is lanes/t7/permission_request_probe.ts's output.
    use std::sync::Mutex;

    use serde_json::json;
    use zc_contracts::events::session_events::SessionEvent;
    use zc_contracts::interfaces::permission_port::{PermissionBrokerPort, PermissionBrokerResult};
    use zc_contracts::interfaces::session_port::PortError;

    use super::*;
    use crate::tool::executor::permission_responder_race::PermissionResponderSource;
    use crate::tool::executor::permission_rules_persistence::tests::bare_deps;

    #[derive(Clone, Copy, PartialEq)]
    enum Mode {
        SyncAllow,
        RegisteredDeny,
        Reject,
        PreCancelled,
    }

    struct FakeBroker {
        mode: Mode,
        log: Arc<Mutex<Vec<String>>>,
        requests: Mutex<Vec<Value>>,
    }

    impl PermissionBrokerPort for FakeBroker {
        fn request_permission(
            &self,
            request: &PermissionBrokerRequest,
            options: &PermissionBrokerRequestOptions,
        ) -> Result<PermissionBrokerResult, PortError> {
            self.log.lock().unwrap().push("broker".into());
            let mut seen = serde_json::to_value(request).expect("request JSON");
            let object = seen.as_object_mut().expect("object");
            let requested_at = object.remove("requestedAt");
            object.insert(
                "requestedAtIsDate".into(),
                Value::Bool(requested_at.is_some_and(|value| value.is_string())),
            );
            object.insert("timeoutMs".into(), json!(options.timeout_ms));
            self.requests.lock().unwrap().push(seen);
            match self.mode {
                Mode::Reject => Err(PortError::Failed {
                    name: "Error".into(),
                    message: "boom".into(),
                }),
                Mode::SyncAllow | Mode::PreCancelled => Ok(serde_json::from_value(
                    json!({ "decision": "allow", "reason": "ok" }),
                )
                .expect("result")),
                Mode::RegisteredDeny => {
                    self.log.lock().unwrap().push("registered".into());
                    if let Some(on_registered) = &options.on_registered {
                        on_registered();
                    }
                    // The answer comes after the publish, as the probe's resolved promise does.
                    std::thread::sleep(std::time::Duration::from_millis(50));
                    Ok(
                        serde_json::from_value(json!({ "decision": "deny", "reason": "no" }))
                            .expect("result"),
                    )
                }
            }
        }
    }

    struct Run {
        outcome: Result<PermissionResponderRaceOutcome, RuntimeError>,
        requests: Vec<Value>,
        events: Vec<Value>,
        order: Vec<String>,
    }

    fn run(mode: Mode) -> Run {
        let log = Arc::new(Mutex::new(Vec::<String>::new()));
        let events = Arc::new(Mutex::new(Vec::<Value>::new()));
        let broker = Arc::new(FakeBroker {
            mode,
            log: Arc::clone(&log),
            requests: Mutex::new(Vec::new()),
        });
        let mut deps = bare_deps();
        deps.turn_id = Some("turn-0".into());
        deps.permission_timeout_ms = Some(5000);
        deps.permission_broker = broker.clone();
        deps.emit_event = {
            let log = Arc::clone(&log);
            let events = Arc::clone(&events);
            Arc::new(move |event: SessionEvent| {
                let type_ = serde_json::to_value(event.type_).expect("type");
                log.lock()
                    .unwrap()
                    .push(format!("emit {}", type_.as_str().unwrap_or_default()));
                events
                    .lock()
                    .unwrap()
                    .push(json!({ "type": type_, "payload": event.payload }));
                Ok(())
            })
        };
        let decision: PermissionDecisionResult = serde_json::from_value(json!({
            "allowed": false, "decision": "ask", "escalated": true, "mode": "build",
            "reason": "needs ok", "riskLevel": "high", "ruleId": "rule-1",
            "sideEffectScope": "workspace"
        }))
        .expect("decision");
        let call = ExecutableToolCall {
            model_call_wrapper: None,
            id: "c1".into(),
            name: "Bash".into(),
            input: json!({ "command": "ls" }),
        };
        let trace: TraceContext =
            serde_json::from_value(json!({ "traceId": "t", "spanId": "p", "turnId": "turn-9" }))
                .expect("trace");
        let approval = PermissionRequestApproval {
            display: None,
            options_policy: serde_json::from_value(json!("no-always-allow")).expect("policy"),
        };
        let signal = CancelToken::new();
        if mode == Mode::PreCancelled {
            signal.cancel(CancelReason::Superseded);
        }
        let outcome = request_permission_response(RequestPermissionResponseParams {
            deps: &deps,
            tool_call: &call,
            input: &call.input,
            decision: &decision,
            mode: CollaborationMode::Build,
            request_id: "req-1",
            trace_context: &trace,
            suggested_permission_updates: &[],
            approval: (mode == Mode::SyncAllow).then_some(&approval),
            run_hooks: mode == Mode::RegisteredDeny,
            signal: Some(&signal),
        });
        Run {
            outcome,
            requests: std::mem::take(&mut *broker.requests.lock().unwrap()),
            events: std::mem::take(&mut *events.lock().unwrap()),
            order: std::mem::take(&mut *log.lock().unwrap()),
        }
    }

    fn request(options_policy: bool) -> Value {
        let mut request = json!({
            "input": { "command": "ls" }, "mode": "build", "requestId": "req-1",
            "reason": "needs ok", "riskLevel": "high", "ruleId": "rule-1", "sessionId": "s",
            "sideEffectScope": "workspace", "suggestedPermissionUpdates": [],
            "toolCallId": "c1", "toolName": "Bash", "traceId": "t", "turnId": "turn-9",
            "requestedAtIsDate": true, "timeoutMs": 5000
        });
        if options_policy {
            request["optionsPolicy"] = json!("no-always-allow");
        }
        request
    }

    fn event(options_policy: bool) -> Value {
        let mut payload = json!({
            "requestId": "req-1", "toolCallId": "c1", "toolName": "Bash", "riskLevel": "high",
            "reason": "needs ok", "input": { "command": "ls" }, "suggestedPermissionUpdates": []
        });
        if options_policy {
            payload["optionsPolicy"] = json!("no-always-allow");
        }
        json!({ "type": "permission_requested", "payload": payload })
    }

    #[test]
    fn a_synchronous_broker_answers_and_the_request_is_published() {
        let run = run(Mode::SyncAllow);
        let outcome = run.outcome.expect("allowed");
        assert_eq!(outcome.source, PermissionResponderSource::Broker);
        assert_eq!(
            serde_json::to_value(&outcome.result).expect("result"),
            json!({ "decision": "allow", "reason": "ok" })
        );
        assert_eq!(run.requests, vec![request(true)]);
        assert_eq!(run.events, vec![event(true)]);
        assert_eq!(run.order, vec!["broker", "emit permission_requested"]);
    }

    #[test]
    fn a_registered_broker_is_published_after_registration() {
        let run = run(Mode::RegisteredDeny);
        let outcome = run.outcome.expect("answered");
        assert_eq!(outcome.source, PermissionResponderSource::Broker);
        assert_eq!(
            serde_json::to_value(&outcome.result).expect("result"),
            json!({ "decision": "deny", "reason": "no" })
        );
        assert_eq!(run.requests, vec![request(false)]);
        assert_eq!(run.events, vec![event(false)]);
        assert_eq!(
            run.order,
            vec!["broker", "registered", "emit permission_requested"]
        );
    }

    #[test]
    fn a_broker_failure_propagates_after_the_publish() {
        let run = run(Mode::Reject);
        assert_eq!(run.outcome.expect_err("rejected").message(), "boom");
        assert_eq!(run.requests, vec![request(false)]);
        assert_eq!(run.events, vec![event(false)]);
        assert_eq!(run.order, vec!["broker", "emit permission_requested"]);
    }

    /// The probe's broker is still called (its order is `["broker"]`); here it runs on its
    /// own thread, which may start after the call returned, so only the absence of a publish
    /// is checked.
    #[test]
    fn a_cancelled_request_is_never_published() {
        let run = run(Mode::PreCancelled);
        let error = run.outcome.expect_err("cancelled");
        assert_eq!(error.message(), "Permission request cancelled");
        assert_eq!(error.code(), Some("TOOL_CANCELLED"));
        assert!(run.events.is_empty());
    }
}
