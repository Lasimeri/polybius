//! Port of `apps/zcode-cli/packages/core/src/hooks/runner.ts` (462 lines): the in-memory hook
//! runner. It matches the registrations of an event, resolves each one's admission at its
//! dispatch, runs the callbacks one after the other with a timeout (async hooks in the
//! background), merges their outputs and emits the lifecycle events.
//!
//! Differences: the class is a struct whose registrations live behind one shared lock
//! (`register` takes `&self`; a run works on the list as it was when the run began, as the
//! original's `filter` copies it); a clone shares that list, so the background hook of
//! `void this.runBackgroundHook(...)` runs on a named registry thread with a clone of the
//! runner. A callback runs on its own registry thread (named after the hook's source) and the
//! caller waits on a `Deferred`; the first of callback, timer and abort settles it, as the
//! original's promise does (a callback result that arrives after the abort yields to it, as
//! JavaScript runs the abort listener inside `abort()`). The timer is the system clock's `schedule` (the runner has no
//! clock option); `Date.now()` is the system wall clock and `crypto.randomUUID()`
//! `zc_shared::uuid::create_uuid`. A panicking callback settles as a thrown error "Hook
//! callback panicked: ..." (JavaScript has no panics). `emitHookEvent`'s eight positional
//! arguments that every call passes alike are one [`HookEventTarget`] (clippy
//! too_many_arguments); its `extra` is a JSON object whose keys follow the base keys, a key
//! whose value is `undefined` being left out as JSON leaves it out. The descriptor inside the
//! payload has its keys in sorted order, the order both of the original's descriptor builders
//! write (the contracts struct serializes in another order).

use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;

use serde_json::{Map, Value};
use zc_contracts::events::session_events::{SessionEvent, SessionEventType};
use zc_contracts::hooks::{
    HookExecutionDescriptor, HookInput, HookJsonOutput, HookOutcome, HookPermissionDecision,
    PermissionRequestHookDecision,
};
use zc_contracts::logging::logger::{LogContext, Logger};
use zc_contracts::tracing::tracer::{TraceContext, trace_context_to_log_context};
use zc_rt::{CancelReason, CancelToken, Clock, SystemClock, deferred};
use zc_shared::uuid::create_uuid;

use super::display_metadata::sanitize_hook_display_text;
use super::output::{merge_hook_run_result, process_hook_output};
use super::runner_helpers::{
    HOOK_TIMEOUT_ABORT_REASON, create_hook_cancelled_error, create_hook_timeout_error,
    link_abort_signal, matches_any_hook_matcher, read_hook_error_message, resolve_hook_descriptor,
    resolve_hook_failure_outcome, resolve_hook_run_admission,
};
use super::types::{
    HookCallbackContext, HookCallbackDiagnostics, HookCallbackReturn, HookEmitEvent,
    HookRegistration, HookRunOptions, HookRunResult, HookRunner, HookRunnerOptions,
};
use crate::runtime::types::RuntimeError;

/// `InMemoryHookRunner`.
#[derive(Clone)]
pub struct InMemoryHookRunner {
    default_timeout_ms: i64,
    emit_event: Option<HookEmitEvent>,
    hooks: Arc<Mutex<Vec<HookRegistration>>>,
    logger: Option<Arc<dyn Logger>>,
}

/// The arguments every `emitHookEvent` call passes alike (named in Rust only).
struct HookEventTarget<'a> {
    input: &'a HookInput,
    hook_invocation_id: &'a str,
    hook_run_id: &'a str,
    hook_index: usize,
    hook_count: usize,
    hook: &'a HookRegistration,
    descriptor: &'a HookExecutionDescriptor,
    started_at: i64,
}

/// The options of `runBackgroundHook`.
struct RunBackgroundHookOptions {
    client_visible_hook_count: usize,
    descriptor: HookExecutionDescriptor,
    hook: HookRegistration,
    hook_index: usize,
    hook_invocation_id: String,
    hook_run_id: String,
    input: HookInput,
    parent_signal: Option<CancelToken>,
    runtime_index: usize,
    started_at: i64,
}

impl InMemoryHookRunner {
    /// `new InMemoryHookRunner(options = {})`.
    pub fn new(options: Option<HookRunnerOptions>) -> InMemoryHookRunner {
        let options = options.unwrap_or_default();
        InMemoryHookRunner {
            default_timeout_ms: options.default_timeout_ms.unwrap_or(60000),
            emit_event: options.emit_event,
            hooks: Arc::new(Mutex::new(options.hooks.unwrap_or_default())),
            logger: options.logger,
        }
    }

    fn lock_hooks(&self) -> MutexGuard<'_, Vec<HookRegistration>> {
        self.hooks
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    /// `register(hook)`.
    pub fn register(&self, hook: HookRegistration) {
        self.lock_hooks().push(hook);
    }

    /// `run(input, options = {})`.
    pub fn run(
        &self,
        input: &HookInput,
        options: Option<HookRunOptions>,
    ) -> Result<HookRunResult, RuntimeError> {
        let options = options.unwrap_or_default();
        let matching_hooks: Vec<HookRegistration> = self
            .lock_hooks()
            .iter()
            .filter(|hook| {
                hook.event == input.hook_event_name()
                    && matches_any_hook_matcher(&options, hook.matcher.as_deref())
            })
            .cloned()
            .collect();
        let mut result = HookRunResult {
            additional_contexts: Vec::new(),
            ..HookRunResult::default()
        };
        let hook_invocation_id = create_uuid();

        // A skipLifecycle hook emits no events and must not count toward the hookCount the
        // client waits for. So the admission of every matching hook is resolved first, the
        // skipLifecycle ones are removed from the participants, and only then is
        // clientVisibleHookCount computed: hookCount === the hooks that really emit.
        //
        // This admission result serves only the skipLifecycle removal and the hookCount,
        // which depend on the stable property "is the configuration enabled". The allowed
        // decision must never be cached from this stage: when one event matches several
        // hooks that run one after the other, a revoke / policy tightening / trust store
        // reload during an earlier hook must take effect at once for the hooks not yet
        // started, so the loop resolves the admission again right before each dispatch.
        let mut participating_hooks: Vec<HookRegistration> = Vec::new();
        for hook in matching_hooks {
            let admission = resolve_hook_run_admission(&hook, input, self.logger.as_deref());
            if admission.skip_lifecycle == Some(true) {
                continue;
            }
            participating_hooks.push(hook);
        }

        let client_visible_hook_count = participating_hooks
            .iter()
            .filter(|hook| {
                resolve_hook_descriptor(hook, self.default_timeout_ms, input).client_visible
            })
            .count();
        let mut client_visible_hook_index = 0usize;

        for (runtime_index, hook) in participating_hooks.iter().enumerate() {
            let descriptor = resolve_hook_descriptor(hook, self.default_timeout_ms, input);
            let hook_index = if descriptor.client_visible {
                let index = client_visible_hook_index;
                client_visible_hook_index += 1;
                index
            } else {
                runtime_index
            };
            let hook_run_id = create_uuid();
            let started_at = SystemClock::new().wall_ms();
            let target = HookEventTarget {
                input,
                hook_invocation_id: &hook_invocation_id,
                hook_run_id: &hook_run_id,
                hook_index,
                hook_count: client_visible_hook_count,
                hook,
                descriptor: &descriptor,
                started_at,
            };
            // Resolve the authorization again before the dispatch. The pre-scan may be
            // stale: a user revoke, an administrator tightening the policy or a trust
            // store reload during an earlier hook changes the verdict. A security revision
            // is worth its name only when it is re-checked at the execution boundary; the
            // authorization decision must not be cached.
            let admission = resolve_hook_run_admission(hook, input, self.logger.as_deref());
            if !admission.allowed {
                let mut extra = Map::new();
                extra.insert("durationMs".into(), Value::from(0));
                if let Some(reason_code) = &admission.reason_code {
                    extra.insert("errorCode".into(), Value::String(reason_code.clone()));
                }
                extra.insert("outcome".into(), outcome_value(HookOutcome::Blocked));
                if let Some(reason_code) = admission
                    .reason_code
                    .as_deref()
                    .filter(|reason_code| !reason_code.is_empty())
                {
                    extra.insert(
                        "blockReason".into(),
                        Value::String(sanitize_hook_display_text(reason_code)),
                    );
                }
                self.emit_hook_event(SessionEventType::HookRunBlocked, &target, extra)?;
                continue;
            }
            self.emit_hook_event(SessionEventType::HookRunStarted, &target, Map::new())?;

            if hook.async_ == Some(true) {
                // An async command lives independently of the current turn; its output must
                // not reach back into an action that already went on.
                let runner = self.clone();
                let background = RunBackgroundHookOptions {
                    client_visible_hook_count,
                    descriptor: descriptor.clone(),
                    hook: hook.clone(),
                    hook_index,
                    hook_invocation_id: hook_invocation_id.clone(),
                    hook_run_id: hook_run_id.clone(),
                    input: input.clone(),
                    parent_signal: options.signal.clone(),
                    runtime_index,
                    started_at,
                };
                let source = hook.source.clone();
                let thread_name = format!("hook-async-{}", source.as_deref().unwrap_or("internal"));
                drop(zc_rt::registry::spawn(&thread_name, move || {
                    let input = background.input.clone();
                    let hook_index = background.hook_index;
                    if let Err(error) = runner.run_background_hook(background)
                        && let Some(logger) = &runner.logger
                    {
                        let mut context = hook_log_context(&input);
                        context.event = Some("hook.run.async_reporting_failed".into());
                        context.module = Some("core.hooks".into());
                        context
                            .extra
                            .insert("error".into(), Value::String(error.message()));
                        context.extra.insert(
                            "hookEventName".into(),
                            Value::String(input.hook_event_name().as_str().into()),
                        );
                        context
                            .extra
                            .insert("hookIndex".into(), Value::from(hook_index));
                        if let Some(source) = source {
                            context.extra.insert("source".into(), Value::String(source));
                        }
                        logger.warn("Async hook lifecycle reporting failed", Some(&context));
                    }
                }));
                continue;
            }

            let attempt = (|| -> Result<(), RuntimeError> {
                let callback_result = self.run_callback_with_timeout(
                    hook,
                    input,
                    runtime_index,
                    options.signal.as_ref(),
                )?;
                let (output, diagnostics) = unwrap_hook_callback_result(callback_result);
                let duration_ms = SystemClock::new().wall_ms() - started_at;
                let processed = process_hook_output(input.hook_event_name(), output.as_ref())
                    .map_err(|error| RuntimeError::from(*error))?;
                merge_hook_run_result(&mut result, &processed);
                let permission_request_deny = match &processed.permission_request_result {
                    Some(PermissionRequestHookDecision::Deny { message, .. }) => {
                        Some(message.clone())
                    }
                    _ => None,
                };
                let blocked = processed.permission_behavior == Some(HookPermissionDecision::Deny)
                    || permission_request_deny.is_some()
                    || processed.prevent_continuation == Some(true)
                    || processed.block_requested == Some(true);
                // The block reason must reach the persisted projection with the terminal
                // event; kept only in the TurnResult / tooltip it is lost on replay or on a
                // mobile restore, and the user cannot tell from the hook details which hook
                // stopped the request.
                let block_reason = blocked.then(|| {
                    sanitize_hook_display_text(
                        &processed
                            .stop_reason
                            .clone()
                            .or_else(|| processed.hook_permission_decision_reason.clone())
                            .or_else(|| permission_request_deny.clone().flatten())
                            .unwrap_or_else(|| "Hook blocked execution".to_string()),
                    )
                });
                let safe_diagnostics = if blocked {
                    sanitize_hook_diagnostics(diagnostics)
                } else {
                    None
                };

                let mut extra = Map::new();
                extra.insert("durationMs".into(), Value::from(duration_ms));
                extra.insert(
                    "outcome".into(),
                    outcome_value(if blocked {
                        HookOutcome::Blocked
                    } else {
                        HookOutcome::Success
                    }),
                );
                if let Some(block_reason) = block_reason.filter(|reason| !reason.is_empty()) {
                    extra.insert("blockReason".into(), Value::String(block_reason));
                }
                if let Some(safe_diagnostics) = safe_diagnostics {
                    let fields = [
                        ("errorMessage", safe_diagnostics.error_message),
                        ("stderrPreview", safe_diagnostics.stderr_preview),
                        ("stdoutPreview", safe_diagnostics.stdout_preview),
                    ];
                    for (key, value) in fields {
                        if let Some(value) = value.filter(|value| !value.is_empty()) {
                            extra.insert(key.into(), Value::String(value));
                        }
                    }
                }

                self.emit_hook_event(
                    if blocked {
                        SessionEventType::HookRunBlocked
                    } else {
                        SessionEventType::HookRunCompleted
                    },
                    &target,
                    extra,
                )
            })();
            if let Err(error) = attempt {
                let duration_ms = SystemClock::new().wall_ms() - started_at;
                self.emit_hook_event(
                    SessionEventType::HookRunFailed,
                    &target,
                    failure_extra(&error, duration_ms),
                )?;

                if let Some(logger) = &self.logger {
                    let mut context = hook_log_context(input);
                    context.duration_ms = Some(duration_ms);
                    context.event = Some("hook.run.failed".into());
                    context.module = Some("core.hooks".into());
                    insert_hook_fields(&mut context, input, hook_index, hook);
                    logger.warn("Hook execution failed", Some(&context));
                }
            }
        }

        Ok(result)
    }

    fn run_background_hook(&self, options: RunBackgroundHookOptions) -> Result<(), RuntimeError> {
        let RunBackgroundHookOptions {
            client_visible_hook_count,
            descriptor,
            hook,
            hook_index,
            hook_invocation_id,
            hook_run_id,
            input,
            parent_signal,
            runtime_index,
            started_at,
        } = options;
        let target = HookEventTarget {
            input: &input,
            hook_invocation_id: &hook_invocation_id,
            hook_run_id: &hook_run_id,
            hook_index,
            hook_count: client_visible_hook_count,
            hook: &hook,
            descriptor: &descriptor,
            started_at,
        };
        let attempt = (|| -> Result<(), RuntimeError> {
            self.run_callback_with_timeout(&hook, &input, runtime_index, parent_signal.as_ref())?;
            let mut extra = Map::new();
            extra.insert(
                "durationMs".into(),
                Value::from(SystemClock::new().wall_ms() - started_at),
            );
            extra.insert("outcome".into(), outcome_value(HookOutcome::Success));
            self.emit_hook_event(SessionEventType::HookRunCompleted, &target, extra)
        })();
        if let Err(error) = attempt {
            let duration_ms = SystemClock::new().wall_ms() - started_at;
            self.emit_hook_event(
                SessionEventType::HookRunFailed,
                &target,
                failure_extra(&error, duration_ms),
            )?;
            if let Some(logger) = &self.logger {
                let mut context = hook_log_context(&input);
                context.duration_ms = Some(duration_ms);
                context.event = Some("hook.run.async_failed".into());
                context.module = Some("core.hooks".into());
                insert_hook_fields(&mut context, &input, hook_index, &hook);
                logger.warn("Async hook execution failed", Some(&context));
            }
        }
        Ok(())
    }

    fn run_callback_with_timeout(
        &self,
        hook: &HookRegistration,
        input: &HookInput,
        hook_index: usize,
        parent_signal: Option<&CancelToken>,
    ) -> Result<HookCallbackReturn, RuntimeError> {
        let timeout_ms = hook.timeout_ms.unwrap_or(self.default_timeout_ms);
        let controller = CancelToken::new();
        let unlink = link_abort_signal(parent_signal, &controller);
        let mut timer = None;
        let mut abort_listener = None;

        let result = (|| -> Result<HookCallbackReturn, RuntimeError> {
            if controller.is_cancelled() {
                return Err(RuntimeError::from(create_hook_cancelled_error()));
            }
            let (resolver, outcome) = deferred::<Result<HookCallbackReturn, RuntimeError>>();
            let settle = Arc::new(move |result: Result<HookCallbackReturn, RuntimeError>| {
                // The first settle wins, as a promise settles once.
                let _ = resolver.try_resolve(result);
            });

            timer = Some({
                let controller = controller.clone();
                let settle = Arc::clone(&settle);
                SystemClock::new().schedule(
                    Duration::from_millis(u64::try_from(timeout_ms).unwrap_or(0)),
                    Box::new(move || {
                        controller.cancel(CancelReason::Other(HOOK_TIMEOUT_ABORT_REASON.into()));
                        settle(Err(RuntimeError::from(create_hook_timeout_error(
                            timeout_ms,
                        ))));
                    }),
                )
            });

            abort_listener = Some({
                let settle = Arc::clone(&settle);
                controller.on_cancel(move |reason: &CancelReason| {
                        settle(Err(RuntimeError::from(
                            if matches!(reason, CancelReason::Other(text) if text == HOOK_TIMEOUT_ABORT_REASON)
                            {
                                create_hook_timeout_error(timeout_ms)
                            } else {
                                create_hook_cancelled_error()
                            },
                        )));
                    })
            });

            let callback = Arc::clone(&hook.callback);
            let callback_input = input.clone();
            let context = HookCallbackContext {
                hook_index,
                signal: Some(controller.clone()),
            };
            let settle_callback = Arc::clone(&settle);
            drop(settle);
            let thread_name = format!(
                "hook-callback-{}",
                hook.source.as_deref().unwrap_or("internal")
            );
            drop(zc_rt::registry::spawn(&thread_name, move || {
                let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                    callback(&callback_input, &context)
                }));
                // JavaScript runs the abort listener inside `abort()`, before any later
                // settle; zc-rt wakes the token's waiters before it runs the listeners. A
                // result that arrives after the controller fired yields to the abort
                // listener, which settles the run.
                if context
                    .signal
                    .as_ref()
                    .is_some_and(|signal| signal.is_cancelled())
                {
                    return;
                }
                settle_callback(match result {
                    Ok(result) => result,
                    Err(panic) => Err(RuntimeError::new(format!(
                        "Hook callback panicked: {}",
                        panic_text(&*panic)
                    ))),
                });
            }));

            outcome
                .wait(&CancelToken::new())
                .map_err(RuntimeError::from)?
        })();

        drop(timer);
        drop(abort_listener);
        unlink();
        result
    }

    fn emit_hook_event(
        &self,
        type_: SessionEventType,
        target: &HookEventTarget<'_>,
        extra: Map<String, Value>,
    ) -> Result<(), RuntimeError> {
        let Some(emit_event) = &self.emit_event else {
            return Ok(());
        };
        let input = target.input;
        let base = input.base();
        let mut payload = Map::new();
        if let Some(agent_name) = &base.agent_name {
            payload.insert("agentName".into(), Value::String(agent_name.clone()));
        }
        payload.insert("descriptor".into(), descriptor_value(target.descriptor));
        payload.insert(
            "hookEventName".into(),
            Value::String(input.hook_event_name().as_str().into()),
        );
        payload.insert("hookIndex".into(), Value::from(target.hook_index));
        payload.insert("hookCount".into(), Value::from(target.hook_count));
        payload.insert(
            "hookInvocationId".into(),
            Value::String(target.hook_invocation_id.into()),
        );
        payload.insert("hookRunId".into(), Value::String(target.hook_run_id.into()));
        if let Some(source) = &target.hook.source {
            payload.insert("hookSource".into(), Value::String(source.clone()));
        }
        if let Some(matcher) = &target.hook.matcher {
            payload.insert("matcher".into(), Value::String(matcher.clone()));
        }
        if let HookInput::PermissionRequest { request_id, .. } = input {
            payload.insert("requestId".into(), Value::String(request_id.clone()));
        }
        payload.insert("startedAt".into(), Value::from(target.started_at));
        if let Some((tool_call_id, tool_name)) = tool_fields(input) {
            payload.insert("toolCallId".into(), Value::String(tool_call_id.into()));
            payload.insert("toolName".into(), Value::String(tool_name.into()));
        }
        for (key, value) in extra {
            payload.insert(key, value);
        }
        emit_event(SessionEvent {
            id: create_uuid(),
            session_id: base.session_id.clone(),
            turn_id: base.turn_id.clone(),
            type_,
            timestamp: if type_ == SessionEventType::HookRunStarted {
                target.started_at
            } else {
                SystemClock::new().wall_ms()
            },
            trace_id: base.trace_id.clone(),
            sequence_number: 0,
            payload: Value::Object(payload),
        })
    }
}

impl HookRunner for InMemoryHookRunner {
    fn run(
        &self,
        input: &HookInput,
        options: Option<HookRunOptions>,
    ) -> Result<HookRunResult, RuntimeError> {
        InMemoryHookRunner::run(self, input, options)
    }
}

/// `"toolCallId" in input` / `"toolName" in input`: the inputs of the tool events.
fn tool_fields(input: &HookInput) -> Option<(&str, &str)> {
    match input {
        HookInput::PreToolUse {
            tool_call_id,
            tool_name,
            ..
        }
        | HookInput::PermissionRequest {
            tool_call_id,
            tool_name,
            ..
        }
        | HookInput::PostToolUse {
            tool_call_id,
            tool_name,
            ..
        }
        | HookInput::PostToolUseFailure {
            tool_call_id,
            tool_name,
            ..
        } => Some((tool_call_id, tool_name)),
        HookInput::UserPromptSubmit { .. }
        | HookInput::SessionStart { .. }
        | HookInput::Stop { .. } => None,
    }
}

/// The descriptor as the payload carries it. The original's descriptor objects come from
/// `createHookExecutionDescriptor` and `resolveHookDescriptor`, both of which write their keys
/// in sorted order; the contracts struct serializes in its declaration order, so the keys are
/// put back into the order the original persists.
fn descriptor_value(descriptor: &HookExecutionDescriptor) -> Value {
    match serde_json::to_value(descriptor) {
        Ok(Value::Object(map)) => {
            let mut entries: Vec<(String, Value)> = map.into_iter().collect();
            entries.sort_by(|left, right| left.0.cmp(&right.0));
            Value::Object(entries.into_iter().collect())
        }
        Ok(other) => other,
        Err(_) => Value::Null,
    }
}

fn outcome_value(outcome: HookOutcome) -> Value {
    serde_json::to_value(outcome).unwrap_or(Value::Null)
}

/// The `extra` of a `HookRunFailed` event (the two `catch` blocks build it alike).
fn failure_extra(error: &RuntimeError, duration_ms: i64) -> Map<String, Value> {
    let outcome = resolve_hook_failure_outcome(error);
    let error_message = sanitize_hook_display_text(&read_hook_error_message(error));
    let mut extra = Map::new();
    extra.insert("durationMs".into(), Value::from(duration_ms));
    if let RuntimeError::Thrown(thrown) = error
        && let Some(core) = &thrown.core
    {
        extra.insert("errorCode".into(), Value::String(core.code.clone()));
    }
    extra.insert("errorMessage".into(), Value::String(error_message.clone()));
    extra.insert("outcome".into(), outcome_value(outcome));
    extra.insert("stderrPreview".into(), Value::String(error_message));
    extra
}

/// `traceContextToLogContext({ traceId, sessionId, turnId })` of the input.
fn hook_log_context(input: &HookInput) -> LogContext {
    let base = input.base();
    trace_context_to_log_context(&TraceContext {
        session_id: Some(base.session_id.clone()),
        turn_id: base.turn_id.clone(),
        ..TraceContext::new(base.trace_id.clone())
    })
}

/// `hookEventName`, `hookIndex`, `matcher` and `source` of a failure warning.
fn insert_hook_fields(
    context: &mut LogContext,
    input: &HookInput,
    hook_index: usize,
    hook: &HookRegistration,
) {
    context.extra.insert(
        "hookEventName".into(),
        Value::String(input.hook_event_name().as_str().into()),
    );
    context
        .extra
        .insert("hookIndex".into(), Value::from(hook_index));
    if let Some(matcher) = &hook.matcher {
        context
            .extra
            .insert("matcher".into(), Value::String(matcher.clone()));
    }
    if let Some(source) = &hook.source {
        context
            .extra
            .insert("source".into(), Value::String(source.clone()));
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

fn unwrap_hook_callback_result(
    result: HookCallbackReturn,
) -> (Option<HookJsonOutput>, Option<HookCallbackDiagnostics>) {
    if is_hook_callback_result(&result)
        && let HookCallbackReturn::Result(result) = result
    {
        return (result.output, result.diagnostics);
    }
    match result {
        HookCallbackReturn::Output(output) => (Some(output), None),
        HookCallbackReturn::Result(_) | HookCallbackReturn::Void => (None, None),
    }
}

fn is_hook_callback_result(value: &HookCallbackReturn) -> bool {
    matches!(value, HookCallbackReturn::Result(_))
}

fn sanitize_hook_diagnostics(
    diagnostics: Option<HookCallbackDiagnostics>,
) -> Option<HookCallbackDiagnostics> {
    let diagnostics = diagnostics?;
    let sanitize = |value: Option<String>| -> Option<String> {
        let trimmed = value?
            .trim_matches(zc_json::number::is_js_whitespace)
            .to_string();
        if trimmed.is_empty() {
            return None;
        }
        Some(zc_json::utf16::slice(
            &sanitize_hook_display_text(&trimmed),
            0,
            4000,
        ))
    };
    let error_message = sanitize(diagnostics.error_message).filter(|value| !value.is_empty());
    let stderr_preview = sanitize(diagnostics.stderr_preview).filter(|value| !value.is_empty());
    let stdout_preview = sanitize(diagnostics.stdout_preview).filter(|value| !value.is_empty());
    if error_message.is_none() && stderr_preview.is_none() && stdout_preview.is_none() {
        return None;
    }
    Some(HookCallbackDiagnostics {
        error_message,
        stderr_preview,
        stdout_preview,
    })
}

/// `createInMemoryHookRunner(options?)`.
pub fn create_in_memory_hook_runner(options: Option<HookRunnerOptions>) -> InMemoryHookRunner {
    InMemoryHookRunner::new(options)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::time::Instant;
    use zc_contracts::errors::{CoreErrorType, CreateCoreErrorOptions, create_core_error};
    use zc_contracts::hooks::{HookEventName, HookSpecificOutput};
    use zc_rt::Latch;

    use crate::hooks::output::tests::shown;
    use crate::hooks::types::{
        HookAdmission, HookCallback, HookCallbackResult, HookCallbackResultKind,
        HookRegistrationDescriptor, HookRunAdmissionDecision,
    };

    // Ported from tests/hook-runner-lifecycle.test.ts (the InMemoryHookRunner cases; the
    // configured-runner cases are in hooks/configured_runner.rs and
    // hooks/configured_runner_callback.rs) and tests/hook-runner-dispatch-admission.test.ts;
    // every payload is pinned by lanes/t7/batch4_probe.ts (ids and times masked, the two common
    // descriptors shown as <V> and <I>).

    const VISIBLE: &str = r#"{"clientVisible":true,"commandDisplay":"hook-command","executionMode":"foreground","executionType":"process","sourceKind":"user","sourcePath":"/cfg/config.json","timeoutMs":60000}"#;
    const INTERNAL: &str = r#"{"clientVisible":false,"commandDisplay":"Internal hook","executionMode":"foreground","executionType":"process","sourceKind":"internal","timeoutMs":60000}"#;
    const MASK: &str = "\u{2022}\u{2022}\u{2022}\u{2022}";

    type Events = Arc<Mutex<Vec<SessionEvent>>>;

    fn descriptor(text: &str) -> HookExecutionDescriptor {
        serde_json::from_str(text).expect("the test descriptor is a HookExecutionDescriptor")
    }

    fn visible_with(key: &str, value: Value) -> HookExecutionDescriptor {
        let mut map: Map<String, Value> =
            serde_json::from_str(VISIBLE).expect("the visible descriptor is an object");
        map.insert(key.into(), value);
        serde_json::from_value(Value::Object(map)).expect("the changed descriptor is valid")
    }

    fn input(value: Value) -> HookInput {
        serde_json::from_value(value).expect("the test input is a HookInput")
    }

    fn prompt_input() -> HookInput {
        input(json!({
            "cwd": "/workspace", "hookEventName": "UserPromptSubmit", "mode": "build",
            "prompt": "hello", "sessionId": "session-1",
            "timestamp": "2026-08-06T00:00:00.000Z", "traceId": "trace-1", "turnId": "turn-1"
        }))
    }

    fn lock(events: &Events) -> MutexGuard<'_, Vec<SessionEvent>> {
        events
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    fn recorder(fail_on: Option<SessionEventType>) -> (HookEmitEvent, Events) {
        let events: Events = Arc::default();
        let sink = Arc::clone(&events);
        let emit: HookEmitEvent = Arc::new(move |event: SessionEvent| {
            let type_ = event.type_;
            lock(&sink).push(event);
            if Some(type_) == fail_on {
                return Err(RuntimeError::new("emit failed"));
            }
            Ok(())
        });
        (emit, events)
    }

    fn registration(callback: HookCallback) -> HookRegistration {
        HookRegistration {
            admission: None,
            async_: None,
            callback,
            descriptor: None,
            event: HookEventName::UserPromptSubmit,
            matcher: None,
            source: None,
            source_kind: None,
            timeout_ms: None,
        }
    }

    fn with_descriptor(hook: HookRegistration, value: HookExecutionDescriptor) -> HookRegistration {
        HookRegistration {
            descriptor: Some(HookRegistrationDescriptor::Value(value)),
            ..hook
        }
    }

    fn returning(value: HookCallbackReturn) -> HookCallback {
        Arc::new(move |_input, _context| Ok(value.clone()))
    }

    fn output(value: Value) -> HookCallbackReturn {
        HookCallbackReturn::Output(serde_json::from_value(value).expect("a HookJSONOutput"))
    }

    fn diagnosed(value: Value, diagnostics: Value) -> HookCallbackReturn {
        HookCallbackReturn::Result(HookCallbackResult {
            kind: HookCallbackResultKind::HookCallbackResult,
            diagnostics: Some(serde_json::from_value(diagnostics).expect("diagnostics")),
            output: Some(serde_json::from_value(value).expect("a HookJSONOutput")),
        })
    }

    fn admitting(decision: HookRunAdmissionDecision) -> HookAdmission {
        Arc::new(move |_input| decision.clone())
    }

    fn new_runner(emit: HookEmitEvent, hooks: Vec<HookRegistration>) -> InMemoryHookRunner {
        create_in_memory_hook_runner(Some(HookRunnerOptions {
            emit_event: Some(emit),
            hooks: Some(hooks),
            ..HookRunnerOptions::default()
        }))
    }

    /// Each event as the probe prints it: `type<TAB>payload`, ids and times masked.
    fn shown_events(events: &Events) -> Vec<String> {
        lock(events)
            .iter()
            .map(|event| {
                let mut payload = event.payload.as_object().cloned().unwrap_or_default();
                for key in ["hookInvocationId", "hookRunId", "startedAt", "durationMs"] {
                    if payload.contains_key(key) {
                        payload.insert(key.into(), Value::String(format!("<{key}>")));
                    }
                }
                let descriptor = payload
                    .get("descriptor")
                    .map(|descriptor| descriptor.to_string())
                    .unwrap_or_default();
                if descriptor == VISIBLE {
                    payload.insert("descriptor".into(), json!("<V>"));
                } else if descriptor == INTERNAL {
                    payload.insert("descriptor".into(), json!("<I>"));
                }
                let type_ = serde_json::to_value(event.type_).unwrap_or(Value::Null);
                format!(
                    "{}\t{}",
                    type_.as_str().unwrap_or_default(),
                    Value::Object(payload)
                )
            })
            .collect()
    }

    fn expected(lines: &[&str]) -> Vec<String> {
        lines
            .iter()
            .map(|line| {
                line.replace(
                    "<IDS>",
                    r#""hookInvocationId":"<hookInvocationId>","hookRunId":"<hookRunId>""#,
                )
                .replace("<MASK>", MASK)
                .replace("<X4000>", &"x".repeat(4000))
            })
            .collect()
    }

    fn waited(latch: &Latch) -> bool {
        matches!(
            latch.wait_timeout(Duration::from_secs(10), &CancelToken::new()),
            Ok(true)
        )
    }

    fn wait_for(events: &Events, count: usize) {
        let deadline = Instant::now() + Duration::from_secs(10);
        while lock(events).len() < count && Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(2));
        }
    }

    fn payload_field(events: &Events, index: usize, key: &str) -> Value {
        lock(events)[index]
            .payload
            .get(key)
            .cloned()
            .unwrap_or(Value::Null)
    }

    #[test]
    fn groups_visible_hooks_under_one_invocation_with_one_terminal_event_each() {
        let (emit, events) = recorder(None);
        let second = HookRegistration {
            source: Some("s2".into()),
            matcher: Some("m".into()),
            ..registration(returning(output(
                json!({"continue": false, "reason": "blocked"}),
            )))
        };
        let runner = new_runner(
            emit,
            vec![
                with_descriptor(
                    registration(returning(HookCallbackReturn::Void)),
                    descriptor(VISIBLE),
                ),
                with_descriptor(second, descriptor(VISIBLE)),
            ],
        );
        let result = runner.run(&prompt_input(), None).expect("the run succeeds");
        assert_eq!(
            shown(&result),
            json!({"additionalContexts": [], "blockRequested": true, "stopReason": "blocked", "preventContinuation": true})
        );
        assert_eq!(
            shown_events(&events),
            expected(&[
                r#"hook_run_started	{"descriptor":"<V>","hookEventName":"UserPromptSubmit","hookIndex":0,"hookCount":2,<IDS>,"startedAt":"<startedAt>"}"#,
                r#"hook_run_completed	{"descriptor":"<V>","hookEventName":"UserPromptSubmit","hookIndex":0,"hookCount":2,<IDS>,"startedAt":"<startedAt>","durationMs":"<durationMs>","outcome":"success"}"#,
                r#"hook_run_started	{"descriptor":"<V>","hookEventName":"UserPromptSubmit","hookIndex":1,"hookCount":2,<IDS>,"hookSource":"s2","matcher":"m","startedAt":"<startedAt>"}"#,
                r#"hook_run_blocked	{"descriptor":"<V>","hookEventName":"UserPromptSubmit","hookIndex":1,"hookCount":2,<IDS>,"hookSource":"s2","matcher":"m","startedAt":"<startedAt>","durationMs":"<durationMs>","outcome":"blocked","blockReason":"blocked"}"#,
            ])
        );
        let invocations: Vec<Value> = (0..4)
            .map(|index| payload_field(&events, index, "hookInvocationId"))
            .collect();
        assert!(invocations.iter().all(|id| id == &invocations[0]));
        assert_eq!(
            payload_field(&events, 0, "hookRunId"),
            payload_field(&events, 1, "hookRunId")
        );
        assert_ne!(
            payload_field(&events, 1, "hookRunId"),
            payload_field(&events, 2, "hookRunId")
        );
        let started = &lock(&events)[0];
        assert_eq!(
            Some(&json!(started.timestamp)),
            started.payload.get("startedAt")
        );
    }

    #[test]
    fn distinguishes_timeout_and_cancellation_and_continues_after_a_failed_hook() {
        let (emit, events) = recorder(None);
        let callback_ended = Arc::new(Latch::new());
        let hanging: HookCallback = {
            let callback_ended = Arc::clone(&callback_ended);
            Arc::new(move |_input, context| {
                // `new Promise(() => {})`: the callback ends only when the timeout aborts it.
                if let Some(signal) = &context.signal {
                    signal.wait(Duration::from_secs(10));
                }
                callback_ended.set();
                Ok(HookCallbackReturn::Void)
            })
        };
        let later_ran = Arc::new(AtomicBool::new(false));
        let later: HookCallback = {
            let later_ran = Arc::clone(&later_ran);
            Arc::new(move |_input, _context| {
                later_ran.store(true, Ordering::SeqCst);
                Ok(output(json!({"additionalContext": "later"})))
            })
        };
        let runner = new_runner(
            emit,
            vec![
                HookRegistration {
                    timeout_ms: Some(1),
                    ..with_descriptor(registration(hanging), visible_with("timeoutMs", json!(1)))
                },
                registration(later),
            ],
        );
        let result = runner.run(&prompt_input(), None).expect("the run succeeds");
        assert!(later_ran.load(Ordering::SeqCst));
        assert_eq!(shown(&result), json!({"additionalContexts": ["later"]}));
        let timed = r#"{"clientVisible":true,"commandDisplay":"hook-command","executionMode":"foreground","executionType":"process","sourceKind":"user","sourcePath":"/cfg/config.json","timeoutMs":1}"#;
        assert_eq!(
            shown_events(&events),
            expected(&[
                &format!(
                    r#"hook_run_started	{{"descriptor":{timed},"hookEventName":"UserPromptSubmit","hookIndex":0,"hookCount":1,<IDS>,"startedAt":"<startedAt>"}}"#
                ),
                &format!(
                    r#"hook_run_failed	{{"descriptor":{timed},"hookEventName":"UserPromptSubmit","hookIndex":0,"hookCount":1,<IDS>,"startedAt":"<startedAt>","durationMs":"<durationMs>","errorCode":"TOOL_TIMEOUT","errorMessage":"Hook timed out after 1ms","outcome":"timed_out","stderrPreview":"Hook timed out after 1ms"}}"#
                ),
                r#"hook_run_started	{"descriptor":"<I>","hookEventName":"UserPromptSubmit","hookIndex":1,"hookCount":1,<IDS>,"startedAt":"<startedAt>"}"#,
                r#"hook_run_completed	{"descriptor":"<I>","hookEventName":"UserPromptSubmit","hookIndex":1,"hookCount":1,<IDS>,"startedAt":"<startedAt>","durationMs":"<durationMs>","outcome":"success"}"#,
            ])
        );
        assert!(waited(&callback_ended), "the aborted callback ended");

        let (emit, cancelled_events) = recorder(None);
        let called = Arc::new(AtomicBool::new(false));
        let callback: HookCallback = {
            let called = Arc::clone(&called);
            Arc::new(move |_input, _context| {
                called.store(true, Ordering::SeqCst);
                Ok(HookCallbackReturn::Void)
            })
        };
        let signal = CancelToken::new();
        signal.cancel(CancelReason::Other("user cancelled".into()));
        let cancelled_runner = new_runner(
            emit,
            vec![with_descriptor(registration(callback), descriptor(VISIBLE))],
        );
        let options = HookRunOptions {
            signal: Some(signal),
            ..HookRunOptions::default()
        };
        let result = cancelled_runner
            .run(&prompt_input(), Some(options))
            .expect("the run succeeds");
        assert_eq!(shown(&result), json!({"additionalContexts": []}));
        assert!(!called.load(Ordering::SeqCst));
        assert_eq!(
            shown_events(&cancelled_events),
            expected(&[
                r#"hook_run_started	{"descriptor":"<V>","hookEventName":"UserPromptSubmit","hookIndex":0,"hookCount":1,<IDS>,"startedAt":"<startedAt>"}"#,
                r#"hook_run_failed	{"descriptor":"<V>","hookEventName":"UserPromptSubmit","hookIndex":0,"hookCount":1,<IDS>,"startedAt":"<startedAt>","durationMs":"<durationMs>","errorCode":"TOOL_CANCELLED","errorMessage":"Hook execution cancelled","outcome":"cancelled","stderrPreview":"Hook execution cancelled"}"#,
            ])
        );
    }

    #[test]
    fn returns_immediately_for_async_hooks_and_emits_their_terminal_lifecycle_later() {
        let (emit, events) = recorder(None);
        let release = Arc::new(Latch::new());
        let callback: HookCallback = {
            let release = Arc::clone(&release);
            Arc::new(move |_input, _context| {
                waited(&release);
                Ok(output(json!({"continue": false})))
            })
        };
        let runner = new_runner(
            emit,
            vec![HookRegistration {
                async_: Some(true),
                ..with_descriptor(
                    registration(callback),
                    visible_with("executionMode", json!("background")),
                )
            }],
        );
        let result = runner.run(&prompt_input(), None).expect("the run succeeds");
        assert_eq!(shown(&result), json!({"additionalContexts": []}));
        let background = r#"{"clientVisible":true,"commandDisplay":"hook-command","executionMode":"background","executionType":"process","sourceKind":"user","sourcePath":"/cfg/config.json","timeoutMs":60000}"#;
        let started = format!(
            r#"hook_run_started	{{"descriptor":{background},"hookEventName":"UserPromptSubmit","hookIndex":0,"hookCount":1,<IDS>,"startedAt":"<startedAt>"}}"#
        );
        assert_eq!(shown_events(&events), expected(&[&started]));
        release.set();
        // The completed event is the background thread's last step: it proves the thread's end.
        wait_for(&events, 2);
        assert_eq!(
            shown_events(&events),
            expected(&[
                &started,
                &format!(
                    r#"hook_run_completed	{{"descriptor":{background},"hookEventName":"UserPromptSubmit","hookIndex":0,"hookCount":1,<IDS>,"startedAt":"<startedAt>","durationMs":"<durationMs>","outcome":"success"}}"#
                ),
            ])
        );

        let (emit, failing_events) = recorder(None);
        let failing = runner_with_async_failure(emit);
        failing
            .run(&prompt_input(), None)
            .expect("the run succeeds");
        wait_for(&failing_events, 2);
        let internal = r#"{"clientVisible":false,"commandDisplay":"Internal hook","executionMode":"background","executionType":"process","sourceKind":"internal","timeoutMs":60000}"#;
        assert_eq!(
            shown_events(&failing_events),
            expected(&[
                &format!(
                    r#"hook_run_started	{{"descriptor":{internal},"hookEventName":"UserPromptSubmit","hookIndex":0,"hookCount":0,<IDS>,"startedAt":"<startedAt>"}}"#
                ),
                &format!(
                    r#"hook_run_failed	{{"descriptor":{internal},"hookEventName":"UserPromptSubmit","hookIndex":0,"hookCount":0,<IDS>,"startedAt":"<startedAt>","durationMs":"<durationMs>","errorMessage":"bg boom","outcome":"failed","stderrPreview":"bg boom"}}"#
                ),
            ])
        );
    }

    fn runner_with_async_failure(emit: HookEmitEvent) -> InMemoryHookRunner {
        new_runner(
            emit,
            vec![HookRegistration {
                async_: Some(true),
                ..registration(Arc::new(|_input, _context| {
                    Err(RuntimeError::new("bg boom"))
                }))
            }],
        )
    }

    #[test]
    fn excludes_skip_lifecycle_admission_hooks_from_the_hook_count_and_emits_nothing_for_them() {
        let (emit, events) = recorder(None);
        let runner = new_runner(
            emit,
            vec![
                HookRegistration {
                    admission: Some(admitting(HookRunAdmissionDecision {
                        allowed: false,
                        reason_code: Some("workspace_hooks_feature_disabled".into()),
                        skip_lifecycle: Some(true),
                    })),
                    ..with_descriptor(
                        registration(returning(HookCallbackReturn::Void)),
                        descriptor(VISIBLE),
                    )
                },
                HookRegistration {
                    admission: Some(admitting(HookRunAdmissionDecision {
                        allowed: false,
                        reason_code: Some("workspace_hooks_pending_trust".into()),
                        skip_lifecycle: None,
                    })),
                    ..with_descriptor(
                        registration(returning(HookCallbackReturn::Void)),
                        descriptor(VISIBLE),
                    )
                },
                HookRegistration {
                    admission: Some(admitting(HookRunAdmissionDecision::default())),
                    ..registration(returning(HookCallbackReturn::Void))
                },
            ],
        );
        runner.run(&prompt_input(), None).expect("the run succeeds");
        assert_eq!(
            shown_events(&events),
            expected(&[
                r#"hook_run_blocked	{"descriptor":"<V>","hookEventName":"UserPromptSubmit","hookIndex":0,"hookCount":1,<IDS>,"startedAt":"<startedAt>","durationMs":"<durationMs>","errorCode":"workspace_hooks_pending_trust","outcome":"blocked","blockReason":"workspace_hooks_pending_trust"}"#,
                r#"hook_run_blocked	{"descriptor":"<I>","hookEventName":"UserPromptSubmit","hookIndex":1,"hookCount":1,<IDS>,"startedAt":"<startedAt>","durationMs":"<durationMs>","outcome":"blocked"}"#,
            ])
        );
        assert_eq!(payload_field(&events, 0, "durationMs"), json!(0));
    }

    /// A first hook that reports its start and waits to be released, and the latches.
    fn held_first_hook() -> (HookRegistration, Arc<Latch>, Arc<Latch>) {
        let started = Arc::new(Latch::new());
        let release = Arc::new(Latch::new());
        let callback: HookCallback = {
            let started = Arc::clone(&started);
            let release = Arc::clone(&release);
            Arc::new(move |_input, _context| {
                started.set();
                waited(&release);
                Ok(HookCallbackReturn::Void)
            })
        };
        (
            with_descriptor(registration(callback), descriptor(VISIBLE)),
            started,
            release,
        )
    }

    fn flipping_admission(denied: &Arc<AtomicBool>, reason_code: &'static str) -> HookAdmission {
        let denied = Arc::clone(denied);
        Arc::new(move |_input| {
            let denied = denied.load(Ordering::SeqCst);
            HookRunAdmissionDecision {
                allowed: !denied,
                reason_code: denied.then(|| reason_code.to_string()),
                skip_lifecycle: None,
            }
        })
    }

    fn events_of_hook(events: &Events, hook_index: i64) -> Vec<(SessionEventType, Value, Value)> {
        lock(events)
            .iter()
            .filter(|event| event.payload.get("hookIndex") == Some(&json!(hook_index)))
            .map(|event| {
                (
                    event.type_,
                    event
                        .payload
                        .get("errorCode")
                        .cloned()
                        .unwrap_or(Value::Null),
                    event
                        .payload
                        .get("blockReason")
                        .cloned()
                        .unwrap_or(Value::Null),
                )
            })
            .collect()
    }

    fn run_while_held(
        runner: InMemoryHookRunner,
        started: &Latch,
        release: &Latch,
        flip: impl FnOnce(),
    ) {
        let run = zc_rt::registry::spawn("t7-runner-dispatch-run", move || {
            runner.run(&prompt_input(), None).map(|_| ())
        });
        assert!(waited(started), "the first hook started");
        flip();
        release.set();
        let joined = run.join().expect("the run thread does not panic");
        assert!(joined.is_ok());
    }

    #[test]
    fn a_revoke_during_an_earlier_hook_blocks_the_later_hook_before_its_callback() {
        let (emit, events) = recorder(None);
        let (first, started, release) = held_first_hook();
        let denied = Arc::new(AtomicBool::new(false));
        let second_ran = Arc::new(AtomicBool::new(false));
        let second: HookCallback = {
            let second_ran = Arc::clone(&second_ran);
            Arc::new(move |_input, _context| {
                second_ran.store(true, Ordering::SeqCst);
                Ok(HookCallbackReturn::Void)
            })
        };
        let runner = new_runner(
            emit,
            vec![
                first,
                HookRegistration {
                    admission: Some(flipping_admission(&denied, "workspace_hooks_trust_revoked")),
                    ..with_descriptor(registration(second), descriptor(VISIBLE))
                },
            ],
        );
        run_while_held(runner, &started, &release, || {
            denied.store(true, Ordering::SeqCst)
        });
        assert!(!second_ran.load(Ordering::SeqCst));
        assert_eq!(
            events_of_hook(&events, 1),
            vec![(
                SessionEventType::HookRunBlocked,
                json!("workspace_hooks_trust_revoked"),
                json!("workspace_hooks_trust_revoked")
            )]
        );
    }

    #[test]
    fn a_policy_deny_during_an_earlier_hook_starts_no_async_task() {
        let (emit, events) = recorder(None);
        let (first, started, release) = held_first_hook();
        let denied = Arc::new(AtomicBool::new(false));
        let async_ran = Arc::new(AtomicBool::new(false));
        let callback: HookCallback = {
            let async_ran = Arc::clone(&async_ran);
            Arc::new(move |_input, _context| {
                async_ran.store(true, Ordering::SeqCst);
                Ok(HookCallbackReturn::Void)
            })
        };
        let runner = new_runner(
            emit,
            vec![
                first,
                HookRegistration {
                    admission: Some(flipping_admission(
                        &denied,
                        "workspace_hooks_blocked_by_policy",
                    )),
                    async_: Some(true),
                    ..with_descriptor(
                        registration(callback),
                        visible_with("executionMode", json!("background")),
                    )
                },
            ],
        );
        run_while_held(runner, &started, &release, || {
            denied.store(true, Ordering::SeqCst)
        });
        std::thread::sleep(Duration::from_millis(20));
        assert!(!async_ran.load(Ordering::SeqCst));
        assert_eq!(
            events_of_hook(&events, 1),
            vec![(
                SessionEventType::HookRunBlocked,
                json!("workspace_hooks_blocked_by_policy"),
                json!("workspace_hooks_blocked_by_policy")
            )]
        );
    }

    #[test]
    fn the_prescan_still_removes_skip_lifecycle_hooks_from_the_hook_count() {
        let (emit, events) = recorder(None);
        let runner = new_runner(
            emit,
            vec![
                HookRegistration {
                    admission: Some(admitting(HookRunAdmissionDecision {
                        allowed: false,
                        reason_code: None,
                        skip_lifecycle: Some(true),
                    })),
                    ..with_descriptor(
                        registration(returning(HookCallbackReturn::Void)),
                        descriptor(VISIBLE),
                    )
                },
                with_descriptor(
                    registration(returning(HookCallbackReturn::Void)),
                    descriptor(VISIBLE),
                ),
            ],
        );
        runner.run(&prompt_input(), None).expect("the run succeeds");
        let started: Vec<Value> = lock(&events)
            .iter()
            .filter(|event| event.type_ == SessionEventType::HookRunStarted)
            .map(|event| {
                event
                    .payload
                    .get("hookCount")
                    .cloned()
                    .unwrap_or(Value::Null)
            })
            .collect();
        assert_eq!(started, vec![json!(1)]);
    }

    #[test]
    fn diagnostics_failures_and_emit_errors_match_the_original() {
        let (emit, events) = recorder(None);
        let runner = new_runner(
            emit,
            vec![
                registration(returning(diagnosed(
                    json!({"continue": false, "reason": "r"}),
                    json!({"errorMessage": "  password=hunter2  ", "stderrPreview": "   ", "stdoutPreview": "x".repeat(4010)}),
                ))),
                registration(returning(diagnosed(
                    json!({"additionalContext": "ok"}),
                    json!({"errorMessage": "e"}),
                ))),
                registration(returning(diagnosed(
                    json!({"continue": false, "stopReason": "sr"}),
                    json!({"errorMessage": "  "}),
                ))),
            ],
        );
        let result = runner.run(&prompt_input(), None).expect("the run succeeds");
        assert_eq!(
            shown(&result),
            json!({"additionalContexts": ["ok"], "blockRequested": true, "stopReason": "sr", "preventContinuation": true})
        );
        assert_eq!(
            shown_events(&events),
            expected(&[
                r#"hook_run_started	{"descriptor":"<I>","hookEventName":"UserPromptSubmit","hookIndex":0,"hookCount":0,<IDS>,"startedAt":"<startedAt>"}"#,
                r#"hook_run_blocked	{"descriptor":"<I>","hookEventName":"UserPromptSubmit","hookIndex":0,"hookCount":0,<IDS>,"startedAt":"<startedAt>","durationMs":"<durationMs>","outcome":"blocked","blockReason":"r","errorMessage":"password=<MASK>","stdoutPreview":"<X4000>"}"#,
                r#"hook_run_started	{"descriptor":"<I>","hookEventName":"UserPromptSubmit","hookIndex":1,"hookCount":0,<IDS>,"startedAt":"<startedAt>"}"#,
                r#"hook_run_completed	{"descriptor":"<I>","hookEventName":"UserPromptSubmit","hookIndex":1,"hookCount":0,<IDS>,"startedAt":"<startedAt>","durationMs":"<durationMs>","outcome":"success"}"#,
                r#"hook_run_started	{"descriptor":"<I>","hookEventName":"UserPromptSubmit","hookIndex":2,"hookCount":0,<IDS>,"startedAt":"<startedAt>"}"#,
                r#"hook_run_blocked	{"descriptor":"<I>","hookEventName":"UserPromptSubmit","hookIndex":2,"hookCount":0,<IDS>,"startedAt":"<startedAt>","durationMs":"<durationMs>","outcome":"blocked","blockReason":"sr"}"#,
            ])
        );

        let (emit, events) = recorder(None);
        let core = create_core_error(
            CoreErrorType::ToolExecutionFailed,
            "Hook process failed",
            Some(CreateCoreErrorOptions {
                cause: Some(Arc::new(RuntimeError::new("why"))),
                ..CreateCoreErrorOptions::default()
            }),
        );
        let wrong_event = HookCallbackReturn::Output(HookJsonOutput {
            hook_specific_output: Some(HookSpecificOutput::Stop {
                additional_context: None,
            }),
            ..HookJsonOutput::default()
        });
        let runner = new_runner(
            emit,
            vec![
                HookRegistration {
                    source: Some("src".into()),
                    matcher: Some("mm".into()),
                    ..registration(Arc::new(|_input, _context| {
                        Err(RuntimeError::new("boom token=abc"))
                    }))
                },
                registration(Arc::new(move |_input, _context| {
                    Err(RuntimeError::from(core.clone()))
                })),
                registration(returning(wrong_event)),
            ],
        );
        let result = runner.run(&prompt_input(), None).expect("the run succeeds");
        assert_eq!(shown(&result), json!({"additionalContexts": []}));
        let src = r#"{"clientVisible":false,"commandDisplay":"src","executionMode":"foreground","executionType":"process","sourceKind":"internal","timeoutMs":60000}"#;
        assert_eq!(
            shown_events(&events),
            expected(&[
                &format!(
                    r#"hook_run_started	{{"descriptor":{src},"hookEventName":"UserPromptSubmit","hookIndex":0,"hookCount":0,<IDS>,"hookSource":"src","matcher":"mm","startedAt":"<startedAt>"}}"#
                ),
                &format!(
                    r#"hook_run_failed	{{"descriptor":{src},"hookEventName":"UserPromptSubmit","hookIndex":0,"hookCount":0,<IDS>,"hookSource":"src","matcher":"mm","startedAt":"<startedAt>","durationMs":"<durationMs>","errorMessage":"boom token=<MASK>","outcome":"failed","stderrPreview":"boom token=<MASK>"}}"#
                ),
                r#"hook_run_started	{"descriptor":"<I>","hookEventName":"UserPromptSubmit","hookIndex":1,"hookCount":0,<IDS>,"startedAt":"<startedAt>"}"#,
                r#"hook_run_failed	{"descriptor":"<I>","hookEventName":"UserPromptSubmit","hookIndex":1,"hookCount":0,<IDS>,"startedAt":"<startedAt>","durationMs":"<durationMs>","errorCode":"TOOL_EXECUTION_FAILED","errorMessage":"why","outcome":"failed","stderrPreview":"why"}"#,
                r#"hook_run_started	{"descriptor":"<I>","hookEventName":"UserPromptSubmit","hookIndex":2,"hookCount":0,<IDS>,"startedAt":"<startedAt>"}"#,
                r#"hook_run_failed	{"descriptor":"<I>","hookEventName":"UserPromptSubmit","hookIndex":2,"hookCount":0,<IDS>,"startedAt":"<startedAt>","durationMs":"<durationMs>","errorCode":"TOOL_EXECUTION_FAILED","errorMessage":"Hook returned wrong event name","outcome":"failed","stderrPreview":"Hook returned wrong event name"}"#,
            ])
        );

        let (emit, events) = recorder(Some(SessionEventType::HookRunCompleted));
        let runner_failing_completed = new_runner(
            emit,
            vec![registration(returning(HookCallbackReturn::Void))],
        );
        let result = runner_failing_completed
            .run(&prompt_input(), None)
            .expect("the run succeeds");
        assert_eq!(shown(&result), json!({"additionalContexts": []}));
        assert_eq!(
            shown_events(&events),
            expected(&[
                r#"hook_run_started	{"descriptor":"<I>","hookEventName":"UserPromptSubmit","hookIndex":0,"hookCount":0,<IDS>,"startedAt":"<startedAt>"}"#,
                r#"hook_run_completed	{"descriptor":"<I>","hookEventName":"UserPromptSubmit","hookIndex":0,"hookCount":0,<IDS>,"startedAt":"<startedAt>","durationMs":"<durationMs>","outcome":"success"}"#,
                r#"hook_run_failed	{"descriptor":"<I>","hookEventName":"UserPromptSubmit","hookIndex":0,"hookCount":0,<IDS>,"startedAt":"<startedAt>","durationMs":"<durationMs>","errorMessage":"emit failed","outcome":"failed","stderrPreview":"emit failed"}"#,
            ])
        );

        let (emit, events) = recorder(Some(SessionEventType::HookRunStarted));
        let runner_failing_started = new_runner(
            emit,
            vec![registration(returning(HookCallbackReturn::Void))],
        );
        let error = runner_failing_started
            .run(&prompt_input(), None)
            .expect_err("a failed started event rejects the run");
        assert_eq!(error.message(), "emit failed");
        assert_eq!(lock(&events).len(), 1);
    }

    #[test]
    fn tool_events_carry_the_request_and_the_tool() {
        let (emit, events) = recorder(None);
        let runner = new_runner(
            emit,
            vec![HookRegistration {
                event: HookEventName::PermissionRequest,
                ..registration(returning(output(json!({
                    "hookSpecificOutput": {"hookEventName": "PermissionRequest", "decision": {"behavior": "deny"}}
                }))))
            }],
        );
        let permission_input = input(json!({
            "agentName": "agent-a", "cwd": "/workspace", "hookEventName": "PermissionRequest",
            "mode": "build", "reason": "r", "requestId": "q1", "riskLevel": "low",
            "sessionId": "session-1", "timestamp": "2026-08-06T00:00:00.000Z",
            "toolCallId": "c1", "toolInput": {}, "toolName": "Bash", "traceId": "trace-1",
            "turnId": "turn-1"
        }));
        let result = runner
            .run(&permission_input, None)
            .expect("the run succeeds");
        assert_eq!(
            shown(&result),
            json!({"additionalContexts": [], "permissionRequestResult": {"behavior": "deny"}})
        );
        assert_eq!(
            shown_events(&events),
            expected(&[
                r#"hook_run_started	{"agentName":"agent-a","descriptor":"<I>","hookEventName":"PermissionRequest","hookIndex":0,"hookCount":0,<IDS>,"requestId":"q1","startedAt":"<startedAt>","toolCallId":"c1","toolName":"Bash"}"#,
                r#"hook_run_blocked	{"agentName":"agent-a","descriptor":"<I>","hookEventName":"PermissionRequest","hookIndex":0,"hookCount":0,<IDS>,"requestId":"q1","startedAt":"<startedAt>","toolCallId":"c1","toolName":"Bash","durationMs":"<durationMs>","outcome":"blocked","blockReason":"Hook blocked execution"}"#,
            ])
        );
    }
}
