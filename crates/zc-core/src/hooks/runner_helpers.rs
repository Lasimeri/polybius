//! Port of `apps/zcode-cli/packages/core/src/hooks/runner-helpers.ts` (108 lines): admission,
//! matchers, the abort link, the timeout and cancel errors, the failure outcome, the error
//! message and the descriptor of a hook registration.
//!
//! Differences: `HOOK_TIMEOUT_ABORT_REASON` (a JavaScript `Symbol("hook-timeout")`) is the text
//! of `CancelReason::Other` the runner aborts a timed-out hook with. The admission closure
//! cannot throw by its Rust type; a panic in it fails closed exactly as the TypeScript `catch`
//! does (same warning, same decision). The errors are `RuntimeError` values: `isCoreError` is
//! "a thrown error carrying a core error", and `error.cause` is the thrown error's cause or the
//! core error's own cause. `linkAbortSignal` returns the unlink function as a boxed closure.

use std::collections::HashSet;

use serde_json::{Map, Value};
use zc_contracts::errors::{CoreError, CoreErrorType, CreateCoreErrorOptions, create_core_error};
use zc_contracts::hooks::{
    HookExecutionDescriptor, HookExecutionMode, HookExecutionType, HookInput, HookOutcome,
    HookSourceKind,
};
use zc_contracts::logging::logger::{LogContext, Logger};
use zc_rt::{CancelReason, CancelToken};

use super::output::matches_hook_matcher;
use super::types::{
    HookRegistration, HookRegistrationDescriptor, HookRunAdmissionDecision, HookRunOptions,
};
use crate::runtime::types::RuntimeError;

/// `HOOK_TIMEOUT_ABORT_REASON`: the reason (`CancelReason::Other`) a timed-out hook is aborted
/// with.
pub const HOOK_TIMEOUT_ABORT_REASON: &str = "hook-timeout";

/// `resolveHookRunAdmission(hook, input, logger?)`.
pub fn resolve_hook_run_admission(
    hook: &HookRegistration,
    input: &HookInput,
    logger: Option<&dyn Logger>,
) -> HookRunAdmissionDecision {
    let Some(admission) = &hook.admission else {
        return HookRunAdmissionDecision {
            allowed: true,
            ..HookRunAdmissionDecision::default()
        };
    };
    match std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| admission(input))) {
        Ok(decision) => decision,
        Err(panic) => {
            hook_admission_failed_closed(hook.source.as_deref(), input, logger, panic_text(&*panic))
        }
    }
}

/// The `catch` of `resolveHookRunAdmission`: the warning and the closed decision. Rust only:
/// an admission whose source reports a failure as a value (the workspace dispatch gate of
/// `hooks/configured_runner.rs`) closes through the same path.
pub(crate) fn hook_admission_failed_closed(
    source: Option<&str>,
    input: &HookInput,
    logger: Option<&dyn Logger>,
    error: String,
) -> HookRunAdmissionDecision {
    // When the security gate itself fails, no process or background task may start.
    if let Some(logger) = logger {
        let mut extra = Map::new();
        extra.insert("error".into(), Value::String(error));
        extra.insert(
            "hookEventName".into(),
            serde_json::to_value(input.hook_event_name()).unwrap_or(Value::Null),
        );
        if let Some(source) = source {
            extra.insert("source".into(), Value::String(source.to_string()));
        }
        logger.warn(
            "Hook admission gate failed closed",
            Some(&LogContext {
                event: Some("hook.admission.failed_closed".into()),
                module: Some("core.hooks".into()),
                extra,
                ..LogContext::default()
            }),
        );
    }
    HookRunAdmissionDecision {
        allowed: false,
        reason_code: Some("workspace_hooks_blocked_untrusted".into()),
        skip_lifecycle: None,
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

/// `matchesAnyHookMatcher(options, matcher)`.
pub fn matches_any_hook_matcher(options: &HookRunOptions, matcher: Option<&str>) -> bool {
    let Some(matcher) = matcher.filter(|matcher| !matcher.is_empty()) else {
        return true;
    };
    let mut match_values: Vec<&str> = options
        .match_values
        .iter()
        .flatten()
        .map(String::as_str)
        .collect();
    if let Some(match_value) = options
        .match_value
        .as_deref()
        .filter(|value| !value.is_empty())
    {
        match_values.push(match_value);
    }

    if match_values.is_empty() {
        return true;
    }
    let mut seen = HashSet::new();
    match_values
        .into_iter()
        .filter(|match_value| seen.insert(*match_value))
        .any(|match_value| matches_hook_matcher(Some(match_value), Some(matcher)))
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

/// `createHookTimeoutError(timeoutMs)`.
pub fn create_hook_timeout_error(timeout_ms: i64) -> CoreError {
    create_core_error(
        CoreErrorType::ToolTimeout,
        &format!("Hook timed out after {timeout_ms}ms"),
        Some(CreateCoreErrorOptions {
            recoverable: Some(true),
            ..CreateCoreErrorOptions::default()
        }),
    )
}

/// `createHookCancelledError()`.
pub fn create_hook_cancelled_error() -> CoreError {
    create_core_error(
        CoreErrorType::ToolCancelled,
        "Hook execution cancelled",
        Some(CreateCoreErrorOptions {
            recoverable: Some(true),
            ..CreateCoreErrorOptions::default()
        }),
    )
}

fn core_of(error: &RuntimeError) -> Option<&CoreError> {
    match error {
        RuntimeError::Thrown(thrown) => thrown.core.as_deref(),
        RuntimeError::Cancelled(_) => None,
    }
}

/// `resolveHookFailureOutcome(error)`.
pub fn resolve_hook_failure_outcome(error: &RuntimeError) -> HookOutcome {
    let Some(core) = core_of(error) else {
        return HookOutcome::Failed;
    };
    match core.type_ {
        CoreErrorType::ToolTimeout => HookOutcome::TimedOut,
        CoreErrorType::ToolCancelled => HookOutcome::Cancelled,
        _ => HookOutcome::Failed,
    }
}

/// `readHookErrorMessage(error)`.
pub fn read_hook_error_message(error: &RuntimeError) -> String {
    if let (Some(core), RuntimeError::Thrown(thrown)) = (core_of(error), error) {
        let cause = thrown
            .cause
            .as_ref()
            .map(|cause| cause.message())
            .or_else(|| core.cause.as_ref().map(|cause| cause.to_string()));
        if let Some(cause) = cause {
            return if cause.is_empty() {
                error.message()
            } else {
                cause
            };
        }
    }
    error.message()
}

/// `resolveHookDescriptor(hook, defaultTimeoutMs, input)`.
pub fn resolve_hook_descriptor(
    hook: &HookRegistration,
    default_timeout_ms: i64,
    input: &HookInput,
) -> HookExecutionDescriptor {
    match &hook.descriptor {
        Some(HookRegistrationDescriptor::Function(descriptor)) => descriptor(input),
        Some(HookRegistrationDescriptor::Value(descriptor)) => descriptor.clone(),
        None => HookExecutionDescriptor {
            client_visible: false,
            command_display: hook
                .source
                .clone()
                .unwrap_or_else(|| "Internal hook".to_string()),
            execution_mode: if hook.async_ == Some(true) {
                HookExecutionMode::Background
            } else {
                HookExecutionMode::Foreground
            },
            execution_type: HookExecutionType::Process,
            source_kind: HookSourceKind::Internal,
            source_path: None,
            plugin_id: None,
            plugin_name: None,
            status_message: None,
            timeout_ms: hook.timeout_ms.unwrap_or(default_timeout_ms),
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::hooks::types::{HookCallbackReturn, HookRunAdmissionDecision};
    use serde_json::json;
    use std::sync::{Arc, Mutex};
    use zc_contracts::hooks::HookEventName;

    fn stop_input() -> HookInput {
        serde_json::from_value(json!({
            "hookEventName": "Stop", "cwd": "", "mode": "build", "sessionId": "s",
            "timestamp": "2026-01-01T00:00:00.000Z", "traceId": "t", "responsePreview": "",
            "stopHookActive": false, "toolCallCount": 0
        }))
        .expect("the test input is a HookInput")
    }

    fn registration() -> HookRegistration {
        HookRegistration {
            admission: None,
            async_: None,
            callback: Arc::new(|_input, _context| Ok(HookCallbackReturn::Void)),
            descriptor: None,
            event: HookEventName::Stop,
            matcher: None,
            source: None,
            source_kind: None,
            timeout_ms: None,
        }
    }

    #[derive(Default)]
    struct Recorder {
        warnings: Mutex<Vec<(String, Option<LogContext>)>>,
    }

    impl Logger for Recorder {
        fn debug(&self, _message: &str, _context: Option<&LogContext>) {}
        fn info(&self, _message: &str, _context: Option<&LogContext>) {}
        fn warn(&self, message: &str, context: Option<&LogContext>) {
            self.warnings
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner())
                .push((message.to_string(), context.cloned()));
        }
        fn error(
            &self,
            _message: &str,
            _error: Option<&(dyn std::error::Error + 'static)>,
            _context: Option<&LogContext>,
        ) {
        }
        fn child(&self, _context: &LogContext) -> Arc<dyn Logger> {
            Arc::new(Recorder::default())
        }
    }

    #[test]
    fn helpers_match_the_original() {
        // Pinned by lanes/t7/batch3_probe.ts ("# runner helpers").
        assert_eq!(
            resolve_hook_run_admission(&registration(), &stop_input(), None),
            HookRunAdmissionDecision {
                allowed: true,
                ..HookRunAdmissionDecision::default()
            }
        );
        let recorder = Recorder::default();
        let failing = HookRegistration {
            admission: Some(Arc::new(|_input| panic!("gate broke"))),
            source: Some("src".into()),
            ..registration()
        };
        assert_eq!(
            resolve_hook_run_admission(&failing, &stop_input(), Some(&recorder)),
            HookRunAdmissionDecision {
                allowed: false,
                reason_code: Some("workspace_hooks_blocked_untrusted".into()),
                skip_lifecycle: None,
            }
        );
        let warnings = recorder
            .warnings
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .clone();
        assert_eq!(warnings.len(), 1);
        assert_eq!(warnings[0].0, "Hook admission gate failed closed");
        assert_eq!(
            warnings[0].1.as_ref().map(|context| json!(context)),
            Some(
                json!({"error":"gate broke","event":"hook.admission.failed_closed",
                "hookEventName":"Stop","module":"core.hooks","source":"src"})
            )
        );

        let with = |values: Option<Vec<&str>>, value: Option<&str>| HookRunOptions {
            match_values: values.map(|values| values.into_iter().map(String::from).collect()),
            match_value: value.map(String::from),
            signal: None,
        };
        assert_eq!(
            [
                matches_any_hook_matcher(&with(None, None), Some("Write")),
                matches_any_hook_matcher(&with(Some(vec!["Read"]), Some("Write")), Some("Write")),
                matches_any_hook_matcher(&with(Some(vec!["Read"]), None), Some("Write")),
                matches_any_hook_matcher(&with(None, Some("Edit")), None),
            ],
            [true, true, false, true]
        );

        let timeout = create_hook_timeout_error(1500);
        assert_eq!(
            (
                timeout.type_.as_str(),
                timeout.message.as_str(),
                timeout.recoverable
            ),
            ("tool_timeout", "Hook timed out after 1500ms", true)
        );
        let cancelled = create_hook_cancelled_error();
        assert_eq!(
            (
                cancelled.type_.as_str(),
                cancelled.message.as_str(),
                cancelled.recoverable
            ),
            ("tool_cancelled", "Hook execution cancelled", true)
        );
        let failed = RuntimeError::from(create_core_error(
            CoreErrorType::ToolExecutionFailed,
            "x",
            None,
        ));
        assert_eq!(
            [
                resolve_hook_failure_outcome(&RuntimeError::from(timeout)),
                resolve_hook_failure_outcome(&RuntimeError::from(cancelled)),
                resolve_hook_failure_outcome(&RuntimeError::new("x")),
                resolve_hook_failure_outcome(&failed),
            ],
            [
                HookOutcome::TimedOut,
                HookOutcome::Cancelled,
                HookOutcome::Failed,
                HookOutcome::Failed
            ]
        );

        let background = HookRegistration {
            async_: Some(true),
            ..registration()
        };
        assert_eq!(
            json!(resolve_hook_descriptor(&background, 30000, &stop_input())),
            json!({"clientVisible":false,"commandDisplay":"Internal hook",
                "executionMode":"background","executionType":"process","sourceKind":"internal",
                "timeoutMs":30000})
        );
        let sourced = HookRegistration {
            source: Some("builtin.x".into()),
            timeout_ms: Some(5),
            ..registration()
        };
        assert_eq!(
            json!(resolve_hook_descriptor(&sourced, 30000, &stop_input())),
            json!({"clientVisible":false,"commandDisplay":"builtin.x",
                "executionMode":"foreground","executionType":"process","sourceKind":"internal",
                "timeoutMs":5})
        );
    }

    #[test]
    fn the_error_message_prefers_a_non_empty_cause() {
        // readHookErrorMessage: `error.cause.message || error.message` for a core error.
        let plain = RuntimeError::new("plain");
        assert_eq!(read_hook_error_message(&plain), "plain");
        let core = RuntimeError::from(create_hook_cancelled_error());
        assert_eq!(read_hook_error_message(&core), "Hook execution cancelled");
    }
}
