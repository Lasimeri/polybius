//! Port of `apps/zcode-cli/packages/core/src/hooks/configured-runner-callback.ts` (245 lines):
//! the callback of a configured `command` or `process` hook. It writes the compatible stdin,
//! runs the hook through the execution port, and turns the execution result into the hook's
//! JSON output (exit code 0), a block (exit code 2) or a thrown error.
//!
//! Differences: the inline `execution` parameter type is [`ConfiguredHookExecution`]. The
//! callback is a blocking closure; `{ signal: context.signal }` is the execution port's cancel
//! token (a fresh one when the context has none). A rejected port call is the `RuntimeError`
//! of its `PortError` (cancel stays cancel); a failed stdin directory or its cleanup is a
//! thrown `Error` with the operating system's message (the `finally` cleanup error replaces
//! the result, as a throwing `finally` does). `new Error(message)` as the cause of the core
//! error is a `RuntimeError` holding that message. `HookJSONOutputSchema.safeParse` is
//! `zc_schema::zod3::safe_parse` of the contracts schema (zod 3, so `error.errors` are zod 3
//! issues) followed by the typed decode; `JSON.parse` is `serde_json` (it refuses a lone
//! surrogate escape, which JSON.parse accepts).

use std::sync::Arc;

use serde_json::{Map, Value};
use zc_contracts::errors::{CoreErrorType, CreateCoreErrorOptions, create_core_error};
use zc_contracts::hooks::{
    HookConfig, HookDecision, HookEventName, HookInput, HookJsonOutput, HookPermissionDecision,
    HookShell, HookSpecificOutput, PermissionRequestHookDecision, hook_json_output_schema,
};
use zc_contracts::interfaces::execution_port::{
    ExecutionCommand, ExecutionOutputLimit, ExecutionPersistOutput, ExecutionRequest,
    ExecutionResult, ExecutionRunOptions, ExecutionShell, ExecutionStatus, ExecutionStdin,
};
use zc_contracts::interfaces::session_port::PortError;
use zc_contracts::tracing::tracer::TraceContext;
use zc_rt::CancelToken;

use super::configured_runner_input::{
    create_compatible_hook_stdin, create_plugin_env_overlay, expand_plugin_variables,
};
use super::types::{
    ConfiguredHookRunnerOptions, HookCallback, HookCallbackContext, HookCallbackDiagnostics,
    HookCallbackResult, HookCallbackResultKind, HookCallbackReturn,
};
use crate::runtime::types::RuntimeError;

/// The `execution` parameter of [`create_configured_hook_callback`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ConfiguredHookExecution {
    /// The output byte limit.
    pub max_output_bytes: i64,
    /// The timeout.
    pub timeout_ms: i64,
}

/// `createConfiguredHookCallback(options, event, hook, matcherIndex, hookIndex, execution)`.
pub fn create_configured_hook_callback(
    options: &ConfiguredHookRunnerOptions,
    event: HookEventName,
    hook: &HookConfig,
    matcher_index: usize,
    hook_index: usize,
    execution: ConfiguredHookExecution,
) -> HookCallback {
    let options = options.clone();
    match hook {
        HookConfig::Command(hook) => {
            let hook = hook.clone();
            Arc::new(move |input: &HookInput, context: &HookCallbackContext| {
                let stdin = create_compatible_hook_stdin(input).map_err(io_error)?;
                let result = (|| -> Result<HookCallbackReturn, RuntimeError> {
                    let command = ExecutionCommand::Shell {
                        command: expand_plugin_variables(
                            &hook.command,
                            hook.plugin.as_ref(),
                            input,
                            &(options.get_working_directory)(),
                        )
                        .map_err(|error| RuntimeError::from(*error))?,
                        shell: hook.shell.as_ref().map(execution_shell),
                        shell_profile: None,
                        shell_override: None,
                    };
                    let request = ExecutionRequest {
                        cwd: Some(input_cwd(input, &options)),
                        env: Some(create_plugin_env_overlay(
                            hook.plugin.as_ref(),
                            input,
                            &(options.get_working_directory)(),
                        )),
                        stdin: Some(ExecutionStdin::Text(stdin.value.clone())),
                        timeout_ms: Some(execution.timeout_ms),
                        output_limit: Some(output_limit(execution)),
                        trace: Some(hook_trace(input, event, hook_index, matcher_index)),
                        ..ExecutionRequest::new(command)
                    };
                    let result = options
                        .execution_port
                        .run(
                            &request,
                            &ExecutionRunOptions::default(),
                            context.signal.as_ref().unwrap_or(&CancelToken::new()),
                        )
                        .map_err(port_error)?;
                    process_hook_execution_result(input, &result, event)
                })();
                match stdin.cleanup() {
                    Ok(()) => result,
                    Err(error) => Err(io_error(error)),
                }
            })
        }
        HookConfig::Process(hook) => {
            let hook = hook.clone();
            Arc::new(move |input: &HookInput, context: &HookCallbackContext| {
                let stdin = create_compatible_hook_stdin(input).map_err(io_error)?;
                let result = (|| -> Result<HookCallbackReturn, RuntimeError> {
                    let file = expand_plugin_variables(
                        &hook.command,
                        hook.plugin.as_ref(),
                        input,
                        &(options.get_working_directory)(),
                    )
                    .map_err(|error| RuntimeError::from(*error))?;
                    let args = hook
                        .args
                        .iter()
                        .flatten()
                        .map(|arg| {
                            expand_plugin_variables(
                                arg,
                                hook.plugin.as_ref(),
                                input,
                                &(options.get_working_directory)(),
                            )
                            .map_err(|error| RuntimeError::from(*error))
                        })
                        .collect::<Result<Vec<String>, RuntimeError>>()?;
                    let command = ExecutionCommand::Argv {
                        file,
                        args: Some(args),
                    };
                    let request = ExecutionRequest {
                        cwd: Some(input_cwd(input, &options)),
                        env: Some(create_plugin_env_overlay(
                            hook.plugin.as_ref(),
                            input,
                            &(options.get_working_directory)(),
                        )),
                        stdin: Some(ExecutionStdin::Text(stdin.value.clone())),
                        timeout_ms: Some(execution.timeout_ms),
                        output_limit: Some(output_limit(execution)),
                        trace: Some(hook_trace(input, event, hook_index, matcher_index)),
                        ..ExecutionRequest::new(command)
                    };
                    let result = options
                        .execution_port
                        .run(
                            &request,
                            &ExecutionRunOptions::default(),
                            context.signal.as_ref().unwrap_or(&CancelToken::new()),
                        )
                        .map_err(port_error)?;
                    process_hook_execution_result(input, &result, event)
                })();
                match stdin.cleanup() {
                    Ok(()) => result,
                    Err(error) => Err(io_error(error)),
                }
            })
        }
    }
}

/// `input.cwd || options.getWorkingDirectory()`.
fn input_cwd(input: &HookInput, options: &ConfiguredHookRunnerOptions) -> String {
    let cwd = &input.base().cwd;
    if cwd.is_empty() {
        (options.get_working_directory)()
    } else {
        cwd.clone()
    }
}

/// The `outputLimit` of both requests.
fn output_limit(execution: ConfiguredHookExecution) -> ExecutionOutputLimit {
    ExecutionOutputLimit {
        max_buffer_bytes: Some(execution.max_output_bytes),
        max_inline_bytes: Some(execution.max_output_bytes),
        persist_output: Some(ExecutionPersistOutput::None),
        ..ExecutionOutputLimit::default()
    }
}

/// The `trace` of both requests.
fn hook_trace(
    input: &HookInput,
    event: HookEventName,
    hook_index: usize,
    matcher_index: usize,
) -> TraceContext {
    let base = input.base();
    let mut attributes = Map::new();
    attributes.insert("hookEventName".into(), Value::String(event.as_str().into()));
    attributes.insert("hookIndex".into(), Value::from(hook_index));
    attributes.insert("matcherIndex".into(), Value::from(matcher_index));
    TraceContext {
        session_id: Some(base.session_id.clone()),
        turn_id: base.turn_id.clone(),
        attributes: Some(attributes),
        ..TraceContext::new(base.trace_id.clone())
    }
}

/// `hook.shell` as the execution command's shell.
fn execution_shell(shell: &HookShell) -> ExecutionShell {
    match shell {
        HookShell::Default => ExecutionShell::Default,
        HookShell::Path(path) => ExecutionShell::Path(path.clone()),
    }
}

/// A rejected port call as the thrown error.
fn port_error(error: PortError) -> RuntimeError {
    match error {
        PortError::Cancelled(reason) => RuntimeError::Cancelled(reason),
        PortError::Failed { name, message } => RuntimeError::named(name, message),
        other => RuntimeError::new(other.to_string()),
    }
}

/// A failed temporary directory as the thrown error.
fn io_error(error: std::io::Error) -> RuntimeError {
    RuntimeError::new(error.to_string())
}

fn process_hook_execution_result(
    input: &HookInput,
    result: &ExecutionResult,
    event: HookEventName,
) -> Result<HookCallbackReturn, RuntimeError> {
    if result.status == ExecutionStatus::Completed && result.exit_code.unwrap_or(0) == 0 {
        return Ok(attach_hook_diagnostics(
            parse_hook_stdout(&result.stdout.text, event)?,
            result,
        ));
    }

    if result.exit_code == Some(2) {
        return Ok(attach_hook_diagnostics(
            Some(create_exit_code_block_output(input, result)),
            result,
        ));
    }

    let status = status_text(result.status);
    let message = result
        .error
        .as_ref()
        .map(|error| error.message.clone())
        .or_else(|| trim_for_preview(&result.stderr.text, None))
        .unwrap_or_else(|| format!("Hook process exited with status {status}"));
    let mut context = Map::new();
    if let Some(exit_code) = result.exit_code {
        context.insert("exitCode".into(), Value::from(exit_code));
    }
    context.insert("hookEventName".into(), Value::String(event.as_str().into()));
    context.insert("status".into(), Value::String(status));
    if let Some(stderr_preview) = trim_for_preview(&result.stderr.text, None) {
        context.insert("stderrPreview".into(), Value::String(stderr_preview));
    }
    if let Some(stdout_preview) = trim_for_preview(&result.stdout.text, None) {
        context.insert("stdoutPreview".into(), Value::String(stdout_preview));
    }
    Err(RuntimeError::from(create_core_error(
        CoreErrorType::ToolExecutionFailed,
        "Hook process failed",
        Some(CreateCoreErrorOptions {
            context: Some(context),
            cause: Some(Arc::new(RuntimeError::new(message))),
            recoverable: Some(true),
            ..CreateCoreErrorOptions::default()
        }),
    )))
}

/// The wire string of an execution status.
fn status_text(status: ExecutionStatus) -> String {
    match serde_json::to_value(status) {
        Ok(Value::String(text)) => text,
        _ => String::new(),
    }
}

fn attach_hook_diagnostics(
    output: Option<HookJsonOutput>,
    result: &ExecutionResult,
) -> HookCallbackReturn {
    let stderr_preview = trim_for_preview(&result.stderr.text, None);
    let stdout_preview = if result.exit_code == Some(2) {
        trim_for_preview(&result.stdout.text, None)
    } else {
        None
    };
    if stderr_preview.is_none() && stdout_preview.is_none() {
        return match output {
            Some(output) => HookCallbackReturn::Output(output),
            None => HookCallbackReturn::Void,
        };
    }
    HookCallbackReturn::Result(HookCallbackResult {
        kind: HookCallbackResultKind::HookCallbackResult,
        output,
        diagnostics: Some(HookCallbackDiagnostics {
            error_message: stderr_preview.clone(),
            stderr_preview,
            stdout_preview,
        }),
    })
}

fn parse_hook_stdout(
    stdout: &str,
    event: HookEventName,
) -> Result<Option<HookJsonOutput>, RuntimeError> {
    let trimmed = stdout.trim_matches(zc_json::number::is_js_whitespace);
    if trimmed.is_empty() || !trimmed.starts_with('{') {
        return Ok(None);
    }

    let parsed: Value = match serde_json::from_str(trimmed) {
        Ok(parsed) => parsed,
        // Non-JSON stdout is diagnostic text: a hook that prints a log line must not make
        // the current action fail.
        Err(_) => return Ok(None),
    };

    let validation = zc_schema::zod3::safe_parse(&hook_json_output_schema(), &parsed);
    let issues = match validation.into_result() {
        Ok(data) => match zc_schema::typed::from_value::<HookJsonOutput>(data) {
            Ok(output) => return Ok(Some(output)),
            Err(error) => error.issues_json(),
        },
        Err(error) => error.issues_json(),
    };
    let errors = match issues {
        Value::Array(issues) => Value::Array(issues.into_iter().take(20).collect()),
        other => other,
    };
    let mut context = Map::new();
    context.insert("errors".into(), errors);
    context.insert("hookEventName".into(), Value::String(event.as_str().into()));
    Err(RuntimeError::from(create_core_error(
        CoreErrorType::ToolExecutionFailed,
        "Hook stdout failed HookJSONOutput schema validation",
        Some(CreateCoreErrorOptions {
            context: Some(context),
            recoverable: Some(true),
            ..CreateCoreErrorOptions::default()
        }),
    )))
}

fn create_exit_code_block_output(input: &HookInput, result: &ExecutionResult) -> HookJsonOutput {
    let reason = trim_for_preview(&result.stderr.text, None)
        .or_else(|| trim_for_preview(&result.stdout.text, None))
        .unwrap_or_else(|| "Hook blocked execution".to_string());

    if input.hook_event_name() == HookEventName::PreToolUse {
        return HookJsonOutput {
            continue_: Some(false),
            reason: Some(reason.clone()),
            hook_specific_output: Some(HookSpecificOutput::PreToolUse {
                additional_context: None,
                permission_decision: Some(HookPermissionDecision::Deny),
                permission_decision_reason: Some(reason),
                updated_input: None,
            }),
            ..HookJsonOutput::default()
        };
    }

    if input.hook_event_name() == HookEventName::PermissionRequest {
        return HookJsonOutput {
            continue_: Some(false),
            reason: Some(reason.clone()),
            hook_specific_output: Some(HookSpecificOutput::PermissionRequest {
                decision: Some(PermissionRequestHookDecision::Deny {
                    interrupt: None,
                    message: Some(reason),
                }),
            }),
            ..HookJsonOutput::default()
        };
    }

    if input.hook_event_name() == HookEventName::Stop {
        return HookJsonOutput {
            decision: Some(HookDecision::Block),
            reason: Some(reason),
            ..HookJsonOutput::default()
        };
    }

    HookJsonOutput {
        continue_: Some(false),
        reason: Some(reason),
        ..HookJsonOutput::default()
    }
}

fn trim_for_preview(value: &str, max_length: Option<usize>) -> Option<String> {
    let max_length = max_length.unwrap_or(4000);
    let trimmed = value.trim_matches(zc_json::number::is_js_whitespace);
    if trimmed.is_empty() {
        return None;
    }
    if zc_json::utf16::len(trimmed) <= max_length {
        return Some(trimmed.to_string());
    }
    Some(format!(
        "{}...",
        zc_json::utf16::slice(trimmed, 0, max_length as i64)
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use std::sync::Mutex;
    use zc_contracts::events::session_events::{SessionEvent, SessionEventType};
    use zc_contracts::hooks::HookInput;

    use crate::hooks::output::tests::shown;
    use crate::hooks::runner::create_in_memory_hook_runner;
    use crate::hooks::types::{HookEmitEvent, HookRegistration, HookRunnerOptions};

    // Pinned by lanes/t7/batch4_probe.ts (section "configured callback"): the probe runs the
    // original callback against a fake execution port and prints what it returns or throws.
    // The request the callback builds is printed by the probe too but not compared here:
    // building it writes the stdin transcript under the system temporary directory.

    fn input(event: &str) -> HookInput {
        let mut value = json!({
            "cwd": "/workspace", "hookEventName": event, "mode": "build",
            "sessionId": "session-1", "timestamp": "2026-08-06T00:00:00.000Z",
            "traceId": "trace-1", "turnId": "turn-1"
        });
        let extra = match event {
            "PreToolUse" => {
                json!({"riskLevel": "low", "toolCallId": "c1", "toolInput": {}, "toolName": "Bash"})
            }
            "PermissionRequest" => {
                json!({"reason": "r", "requestId": "q1", "riskLevel": "low", "toolCallId": "c1", "toolInput": {}, "toolName": "Bash"})
            }
            "Stop" => json!({"responsePreview": "", "stopHookActive": false, "toolCallCount": 0}),
            _ => json!({"prompt": "hello"}),
        };
        if let (Value::Object(target), Value::Object(extra)) = (&mut value, extra) {
            target.extend(extra);
        }
        serde_json::from_value(value).expect("the test input is a HookInput")
    }

    fn execution(
        status: &str,
        exit_code: Option<i64>,
        stdout: &str,
        stderr: &str,
    ) -> ExecutionResult {
        let stream = |text: &str| json!({"text": text, "bytes": text.len(), "truncated": false});
        let mut value = json!({
            "status": status, "stdout": stream(stdout), "stderr": stream(stderr),
            "durationMs": 1, "timedOut": false, "cancelled": false,
            "startedAt": "2026-08-06T00:00:00.000Z", "completedAt": "2026-08-06T00:00:00.000Z"
        });
        if let (Some(exit_code), Value::Object(map)) = (exit_code, &mut value) {
            map.insert("exitCode".into(), json!(exit_code));
        }
        serde_json::from_value(value).expect("the test result is an ExecutionResult")
    }

    /// What the probe prints: the returned value, or `[type, message, context, cause, recoverable]`.
    fn outcome(event: &str, result: &ExecutionResult) -> Value {
        let event_name: HookEventName =
            serde_json::from_value(json!(event)).expect("a hook event name");
        match process_hook_execution_result(&input(event), result, event_name) {
            Ok(HookCallbackReturn::Output(output)) => json!(output),
            Ok(HookCallbackReturn::Result(result)) => json!(result),
            Ok(HookCallbackReturn::Void) => Value::Null,
            Err(RuntimeError::Thrown(thrown)) => match thrown.core {
                Some(core) => json!([
                    core.type_,
                    core.message,
                    core.context,
                    core.cause.map(|cause| cause.to_string()),
                    core.recoverable
                ]),
                None => json!(["thrown", thrown.message]),
            },
            Err(RuntimeError::Cancelled(reason)) => json!(["cancelled", reason.to_string()]),
        }
    }

    #[test]
    fn execution_results_match_the_original() {
        let denied = |event: &str, output: Value| {
            (
                event.to_string(),
                execution("failed", Some(2), " out ", " denied! "),
                json!({"kind": "hookCallbackResult", "output": output, "diagnostics": {"errorMessage": "denied!", "stderrPreview": "denied!", "stdoutPreview": "out"}}),
            )
        };
        let mut spawn_error = execution("spawn_error", None, "", "");
        spawn_error.error = Some(
            serde_json::from_value(json!({"type": "spawn_error", "message": "spawn failed"}))
                .expect("an execution failure"),
        );
        let long = "e".repeat(4001);
        let cases = [
            (
                "UserPromptSubmit".to_string(),
                execution(
                    "completed",
                    Some(0),
                    r#" {"continue":false,"reason":"x"} "#,
                    " warn ",
                ),
                json!({"kind": "hookCallbackResult", "output": {"continue": false, "reason": "x"}, "diagnostics": {"errorMessage": "warn", "stderrPreview": "warn"}}),
            ),
            (
                "UserPromptSubmit".into(),
                execution("completed", Some(0), "log line", ""),
                Value::Null,
            ),
            (
                "UserPromptSubmit".into(),
                execution("completed", Some(0), "{broken", ""),
                Value::Null,
            ),
            (
                "UserPromptSubmit".into(),
                execution(
                    "completed",
                    Some(0),
                    r#"{"continue":"no","decision":"maybe"}"#,
                    "",
                ),
                json!(["tool_execution_failed", "Hook stdout failed HookJSONOutput schema validation", {"errors": [{"code": "invalid_type", "expected": "boolean", "received": "string", "path": ["continue"], "message": "Expected boolean, received string"}, {"received": "maybe", "code": "invalid_enum_value", "options": ["approve", "block"], "path": ["decision"], "message": "Invalid enum value. Expected 'approve' | 'block', received 'maybe'"}], "hookEventName": "UserPromptSubmit"}, null, true]),
            ),
            (
                "UserPromptSubmit".into(),
                execution("completed", None, r#"{"systemMessage":"m"}"#, ""),
                json!({"systemMessage": "m"}),
            ),
            denied(
                "PreToolUse",
                json!({"continue": false, "reason": "denied!", "hookSpecificOutput": {"hookEventName": "PreToolUse", "permissionDecision": "deny", "permissionDecisionReason": "denied!"}}),
            ),
            denied(
                "PermissionRequest",
                json!({"continue": false, "reason": "denied!", "hookSpecificOutput": {"hookEventName": "PermissionRequest", "decision": {"behavior": "deny", "message": "denied!"}}}),
            ),
            denied("Stop", json!({"decision": "block", "reason": "denied!"})),
            denied(
                "UserPromptSubmit",
                json!({"continue": false, "reason": "denied!"}),
            ),
            (
                "UserPromptSubmit".into(),
                execution("completed", Some(2), "", ""),
                json!({"continue": false, "reason": "Hook blocked execution"}),
            ),
            (
                "Stop".into(),
                execution("completed", Some(2), "only out", ""),
                json!({"kind": "hookCallbackResult", "output": {"decision": "block", "reason": "only out"}, "diagnostics": {"stdoutPreview": "only out"}}),
            ),
            (
                "UserPromptSubmit".into(),
                execution("failed", Some(1), " so ", " bad "),
                json!(["tool_execution_failed", "Hook process failed", {"exitCode": 1, "hookEventName": "UserPromptSubmit", "status": "failed", "stderrPreview": "bad", "stdoutPreview": "so"}, "bad", true]),
            ),
            (
                "UserPromptSubmit".into(),
                spawn_error,
                json!(["tool_execution_failed", "Hook process failed", {"hookEventName": "UserPromptSubmit", "status": "spawn_error"}, "spawn failed", true]),
            ),
            (
                "UserPromptSubmit".into(),
                execution("timed_out", None, "", ""),
                json!(["tool_execution_failed", "Hook process failed", {"hookEventName": "UserPromptSubmit", "status": "timed_out"}, "Hook process exited with status timed_out", true]),
            ),
            (
                "UserPromptSubmit".into(),
                execution("completed", Some(0), "", &long),
                json!({"kind": "hookCallbackResult", "diagnostics": {"errorMessage": format!("{}...", "e".repeat(4000)), "stderrPreview": format!("{}...", "e".repeat(4000))}}),
            ),
        ];
        for (event, result, expected) in cases {
            assert_eq!(outcome(&event, &result), expected, "{event} {result:?}");
        }
    }

    /// tests/hook-runner-lifecycle.test.ts "carries stderr diagnostics when a configured hook
    /// returns a generic block reason": the callback's result for that execution, run by the
    /// runner.
    #[test]
    fn carries_stderr_diagnostics_when_a_configured_hook_returns_a_generic_block_reason() {
        let stderr =
            "python3: can't open file '/workspace/a.py': [Errno 2] No such file or directory";
        let stdout = json!({
            "continue": false,
            "reason": "hooks_prompt_block",
            "hookSpecificOutput": {"hookEventName": "UserPromptSubmit"}
        })
        .to_string();
        let returned = process_hook_execution_result(
            &input("UserPromptSubmit"),
            &execution("completed", Some(0), &stdout, stderr),
            HookEventName::UserPromptSubmit,
        )
        .expect("a completed hook returns its output");
        let events: Arc<Mutex<Vec<SessionEvent>>> = Arc::default();
        let sink = Arc::clone(&events);
        let emit: HookEmitEvent = Arc::new(move |event| {
            sink.lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner())
                .push(event);
            Ok(())
        });
        let runner = create_in_memory_hook_runner(Some(HookRunnerOptions {
            emit_event: Some(emit),
            hooks: Some(vec![HookRegistration {
                admission: None,
                async_: None,
                callback: Arc::new(move |_input, _context| Ok(returned.clone())),
                descriptor: None,
                event: HookEventName::UserPromptSubmit,
                matcher: None,
                source: None,
                source_kind: None,
                timeout_ms: None,
            }]),
            ..HookRunnerOptions::default()
        }));
        let result = runner
            .run(&input("UserPromptSubmit"), None)
            .expect("the run succeeds");
        assert_eq!(shown(&result)["stopReason"], json!("hooks_prompt_block"));
        let events = events
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        let blocked = events
            .iter()
            .find(|event| event.type_ == SessionEventType::HookRunBlocked)
            .expect("the hook blocked");
        assert_eq!(blocked.payload["blockReason"], json!("hooks_prompt_block"));
        assert_eq!(blocked.payload["errorMessage"], json!(stderr));
        assert_eq!(blocked.payload["stderrPreview"], json!(stderr));
    }
}
