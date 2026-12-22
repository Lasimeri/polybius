//! Port of `apps/zcode-cli/packages/core/src/tool/handlers/task-output.ts`: the TaskOutput tool,
//! which reads a background task from the runtime task registry (at once, or waiting up to
//! `timeout` ms for it to end), and how its result reads for the model.
//!
//! Differences:
//! - The registry is found through
//!   [`crate::tool::handlers::bash_background_lifecycle::runtime_task_ports`] (the seam described
//!   there), not as `context.runtimeTaskRegistry`. `validateInput` gets no registry
//!   (`ToolInputValidationContext` has none), so it checks only the empty id; the handler
//!   answers an unknown id with the same failure (`No task found with ID: <id>`, code 2).
//! - The wait polls every 100 ms with `zc_rt`'s system clock and the call's cancel token.
//! - NOT PORTED: `formatPersistedModelContent` (`ToolEntry` has no field for it; the screen does
//!   not persist large results) and the entry's `outputSchema` beyond the declaration.
//! - `truncateTaskOutput` reads `TASK_MAX_OUTPUT_LENGTH` only in [`format_task_output_model_content`];
//!   the functions below take the value as a parameter.

use std::sync::Arc;
use std::time::Duration;

use serde_json::{Map, Value, json};
use zc_contracts::errors::index::{CoreErrorType, CreateCoreErrorOptions, create_core_error};
use zc_contracts::events::session_events::{SessionEvent, SessionEventType};
use zc_contracts::interfaces::session_port::RiskLevel;
use zc_contracts::interfaces::subagent_port::SubagentTaskStatus;
use zc_contracts::model::index::ModelMessageContent;
use zc_contracts::tools::contract::{
    NoToolTimeoutPolicy, ToolCancellationCleanup, ToolCancellationPolicy, ToolContractDeclaration,
    ToolDenyPriority, ToolPermissionPatternSource, ToolPermissionSpec, ToolResultArtifactRetention,
    ToolResultBudget, ToolResultBudgetArtifact, ToolResultBudgetPreview, ToolResultBudgetStrategy,
    ToolResultPreviewDirection, ToolSideEffectScope, ToolTimeoutPolicy, ToolTracePolicy,
    ToolTraceRecording, True,
};
use zc_contracts::tools::task_output::{
    TASK_OUTPUT_ALIASES, TASK_OUTPUT_PROVIDER_DESCRIPTION, TASK_OUTPUT_TOOL_NAME, TaskOutputInput,
    TaskOutputResult, TaskOutputRetrievalStatus, TaskOutputTask, task_output_input_json_schema,
    task_output_input_schema, task_output_result_json_schema, task_output_result_schema,
};
use zc_json::number::is_js_whitespace;
use zc_json::utf16;
use zc_rt::Clock;
use zc_rt::clock::SystemClock;

use super::bash_background_lifecycle::runtime_task_ports;
use super::task_output_projection::{project_task, throw_if_aborted};
use crate::runtime_task::registry::{RuntimeTaskRegistry, RuntimeTaskSnapshot};
use crate::tool::types::{
    ToolEntry, ToolError, ToolExecutionContext, ToolHandlerFailure, ToolInputValidationContext,
    ToolInputValidationResult, ToolMetadata,
};

const TASK_OUTPUT_DEFAULT_LENGTH: usize = 32_000;
const TASK_OUTPUT_MAX_LENGTH: usize = 160_000;
const TASK_OUTPUT_PERSIST_THRESHOLD_CHARS: usize = 100_000;
const TASK_OUTPUT_RESULT_BUDGET_BYTES: i64 = 400_000;
const TASK_OUTPUT_POLL_INTERVAL: Duration = Duration::from_millis(100);
const TASK_ID_REQUIRED: i64 = 1;
const TASK_NOT_FOUND: i64 = 2;

/// `taskOutputHandler`.
pub fn task_output_handler(
    input: &Value,
    context: &ToolExecutionContext,
) -> Result<Value, ToolError> {
    let parsed = zc_schema::zod3::parse(&task_output_input_schema(), input)
        .map_err(|error| tool_failed(&error.to_string()))?;
    let parsed: TaskOutputInput =
        serde_json::from_value(parsed).map_err(|error| tool_failed(&error.to_string()))?;
    let registry = runtime_task_ports(context).map(|ports| ports.registry);
    if let Some(failure) = task_output_input_failure(&parsed, registry.as_deref()) {
        return failure_value(failure);
    }
    let Some(registry) = registry else {
        return Err(require_runtime_task_registry(context));
    };
    let Some(initial) = registry.get(&parsed.task_id) else {
        return failure_value(task_output_failure(
            TASK_NOT_FOUND,
            format!("No task found with ID: {}", parsed.task_id),
        ));
    };
    if !parsed.block {
        if is_task_active(initial.status) {
            return result_value(
                TaskOutputRetrievalStatus::NotReady,
                Some(project_task(&initial, context)?),
            );
        }
        let projected = project_task(&initial, context)?;
        // `notified` claims that the result was delivered; it is written only after the
        // projection, and after a last look at the cancel token, so that a failed or cancelled
        // read does not swallow the completion notification.
        throw_if_aborted(&context.cancel)?;
        mark_task_notified(&initial, registry.as_ref());
        return result_value(TaskOutputRetrievalStatus::Success, Some(projected));
    }
    emit_waiting_progress(context);
    let clock = SystemClock::new();
    let Some(task) = wait_for_task(
        &parsed.task_id,
        parsed.timeout,
        registry.as_ref(),
        context,
        &clock,
    )?
    else {
        return result_value(TaskOutputRetrievalStatus::Timeout, None);
    };
    if is_task_active(task.status) {
        return result_value(
            TaskOutputRetrievalStatus::Timeout,
            Some(project_task(&task, context)?),
        );
    }
    let projected = project_task(&task, context)?;
    throw_if_aborted(&context.cancel)?;
    mark_task_notified(&task, registry.as_ref());
    result_value(TaskOutputRetrievalStatus::Success, Some(projected))
}

/// `taskOutputToolEntry`.
pub fn task_output_tool_entry() -> ToolEntry {
    ToolEntry {
        declaration: ToolContractDeclaration {
            capability: "read output/logs from a background task".to_string(),
            execution_mode: None,
            provider_native: None,
            input_schema: task_output_input_json_schema(),
            output_schema: task_output_result_json_schema(),
            strict: None,
            requires_user_interaction: None,
            permission: ToolPermissionSpec {
                permission: "taskOutput".to_string(),
                reason: "TaskOutput reads a background task from the current runtime".to_string(),
                risk_level: RiskLevel::Low,
                side_effect_scope: ToolSideEffectScope::None,
                needs_approval: false,
                pattern_sources: vec![
                    ToolPermissionPatternSource::ToolName,
                    ToolPermissionPatternSource::Input,
                ],
                always_allow_pattern_sources: Some(vec![ToolPermissionPatternSource::ToolName]),
                deny_priority: ToolDenyPriority::BeforeAsk,
                always_ask: None,
                ask_options: None,
            },
            result_budget: ToolResultBudget {
                max_inline_bytes: TASK_OUTPUT_RESULT_BUDGET_BYTES,
                max_model_bytes: TASK_OUTPUT_RESULT_BUDGET_BYTES,
                strategy: ToolResultBudgetStrategy::Artifact,
                preview: Some(ToolResultBudgetPreview {
                    max_bytes: Some(TASK_OUTPUT_RESULT_BUDGET_BYTES),
                    max_lines: None,
                    direction: Some(ToolResultPreviewDirection::Head),
                }),
                artifact: Some(ToolResultBudgetArtifact {
                    enabled: true,
                    retention: Some(ToolResultArtifactRetention::Session),
                }),
            },
            timeout: ToolTimeoutPolicy::None(NoToolTimeoutPolicy {}),
            cancellation: ToolCancellationPolicy {
                supported: true,
                cleanup: ToolCancellationCleanup::None,
                user_visible_message: "TaskOutput was cancelled while waiting for the task"
                    .to_string(),
            },
            trace: ToolTracePolicy {
                required: True,
                propagate_to_adapters: false,
                record_input: ToolTraceRecording::Summary,
                record_output: ToolTraceRecording::Summary,
            },
        },
        aliases: TASK_OUTPUT_ALIASES
            .iter()
            .map(|alias| alias.to_string())
            .collect(),
        max_model_chars: Some(TASK_OUTPUT_PERSIST_THRESHOLD_CHARS),
        metadata: ToolMetadata {
            should_defer: Some(true),
            always_load: None,
            search_hint: Some("read output/logs from a background task".to_string()),
            name: TASK_OUTPUT_TOOL_NAME.to_string(),
            description: Some(TASK_OUTPUT_PROVIDER_DESCRIPTION.to_string()),
            model_instructions: None,
            allowed_in_plan_mode: None,
            read_only: true,
            destructive: false,
            concurrent_safe: true,
            requires_user_interaction: None,
            timeout_ms: None,
            max_output_bytes: Some(TASK_OUTPUT_RESULT_BUDGET_BYTES),
            side_effect_scope: ToolSideEffectScope::None,
            risk_level: RiskLevel::Low,
            needs_approval: false,
            provider_visible: None,
            stop_turn_on_success: None,
            mcp_presentation: None,
        },
        handler: Arc::new(task_output_handler),
        resolve_model_contract: None,
        validate_input: Some(Arc::new(validate_task_output_input)),
        format_model_content: Some(Arc::new(|output: &Value| {
            ModelMessageContent::Text(format_task_output_model_content(output))
        })),
        resolve_timeout_budget_ms: None,
        runtime_input_schema: Some(task_output_input_schema()),
        runtime_output_schema: Some(task_output_result_schema()),
        retain_execution: None,
        model_content_protection: None,
        result_artifact_content_type: Some("text/plain".to_string()),
        permission_capability_group: None,
        resolve_input: None,
        apply_input_adjustments: None,
        format_persisted_model_content: None,
        resolve_permission_capability: None,
        resolve_permission_rule_policy: None,
        prepare_approval: None,
    }
}

fn task_output_failure(error_code: i64, message: String) -> ToolHandlerFailure {
    ToolHandlerFailure {
        result: false,
        error_code,
        message,
    }
}

fn failure_value(failure: ToolHandlerFailure) -> Result<Value, ToolError> {
    serde_json::to_value(failure).map_err(|error| tool_failed(&error.to_string()))
}

fn validate_task_output_input(
    input: &Value,
    _context: &ToolInputValidationContext,
) -> ToolInputValidationResult {
    let parsed = zc_schema::zod3::parse(&task_output_input_schema(), input)
        .ok()
        .and_then(|parsed| serde_json::from_value::<TaskOutputInput>(parsed).ok());
    match parsed.and_then(|parsed| task_output_input_failure(&parsed, None)) {
        Some(failure) => ToolInputValidationResult::Invalid(failure),
        None => ToolInputValidationResult::Valid,
    }
}

/// `getTaskOutputInputFailure`.
fn task_output_input_failure(
    input: &TaskOutputInput,
    registry: Option<&dyn RuntimeTaskRegistry>,
) -> Option<ToolHandlerFailure> {
    if input.task_id.is_empty() {
        return Some(task_output_failure(
            TASK_ID_REQUIRED,
            "Task ID is required".to_string(),
        ));
    }
    if let Some(registry) = registry
        && registry.get(&input.task_id).is_none()
    {
        return Some(task_output_failure(
            TASK_NOT_FOUND,
            format!("No task found with ID: {}", input.task_id),
        ));
    }
    None
}

/// `formatTaskOutputModelContent` with `TASK_MAX_OUTPUT_LENGTH` from the environment.
pub fn format_task_output_model_content(output: &Value) -> String {
    let configured = std::env::var("TASK_MAX_OUTPUT_LENGTH").ok();
    format_task_output_model_content_with(output, configured.as_deref())
}

/// `formatTaskOutputModelContent`: the retrieval status, then the task's id, type, status, exit
/// code, output (cut to its tail when a file holds the whole) and error, as blocks.
pub fn format_task_output_model_content_with(output: &Value, configured: Option<&str>) -> String {
    let parsed = zc_schema::zod3::parse(&task_output_result_schema(), output)
        .ok()
        .and_then(|parsed| serde_json::from_value::<TaskOutputResult>(parsed).ok());
    let Some(parsed) = parsed else {
        return String::new();
    };
    let status = match parsed.retrieval_status {
        TaskOutputRetrievalStatus::Success => "success",
        TaskOutputRetrievalStatus::NotReady => "not_ready",
        TaskOutputRetrievalStatus::Timeout => "timeout",
    };
    let mut blocks = vec![format!("<retrieval_status>{status}</retrieval_status>")];
    if let Some(task) = &parsed.task {
        blocks.push(format!("<task_id>{}</task_id>", task.task_id));
        blocks.push(format!("<task_type>{}</task_type>", task.task_type));
        blocks.push(format!("<status>{}</status>", task.status));
        if let zc_json::Maybe::Value(code) = task.exit_code {
            blocks.push(format!("<exit_code>{code}</exit_code>"));
        }
        if !task.output.trim_matches(is_js_whitespace).is_empty() {
            // Without a real file the task id is no readable path: no "Full output" pointer;
            // the outer large-result handling takes the text as it is.
            let content = match task.output_file.as_deref().filter(|file| !file.is_empty()) {
                Some(file) => truncate_task_output(&task.output, file, configured),
                None => task.output.clone(),
            };
            blocks.push(format!(
                "<output>\n{}\n</output>",
                content.trim_end_matches(is_js_whitespace)
            ));
        }
        if let Some(error) = task.error.as_deref().filter(|error| !error.is_empty()) {
            blocks.push(format!("<error>{error}</error>"));
        }
    }
    blocks.join("\n\n")
}

/// `truncateTaskOutput`: the output's tail behind `[Truncated. Full output: <path>]`.
pub fn truncate_task_output(output: &str, output_path: &str, configured: Option<&str>) -> String {
    let max_length = resolve_task_output_length(configured);
    if utf16::len(output) <= max_length {
        return output.to_string();
    }
    let prefix = format!("[Truncated. Full output: {output_path}]\n\n");
    let tail_length = max_length as i64 - utf16::len(&prefix) as i64;
    format!("{prefix}{}", utf16::slice_from(output, -tail_length))
}

/// `resolveTaskOutputLength`: `TASK_MAX_OUTPUT_LENGTH` (`parseInt`), at most 160,000; 32,000
/// when unset, not a number, or not positive.
pub fn resolve_task_output_length(configured: Option<&str>) -> usize {
    let Some(configured) = configured.filter(|value| !value.is_empty()) else {
        return TASK_OUTPUT_DEFAULT_LENGTH;
    };
    let parsed = zc_json::number::parse_int(configured, 10);
    if parsed.is_nan() || parsed <= 0.0 {
        return TASK_OUTPUT_DEFAULT_LENGTH;
    }
    (parsed.min(TASK_OUTPUT_MAX_LENGTH as f64)) as usize
}

/// `waitForTask`: polls until the task ends, is gone, or `timeout_ms` passed.
fn wait_for_task(
    task_id: &str,
    timeout_ms: f64,
    registry: &dyn RuntimeTaskRegistry,
    context: &ToolExecutionContext,
    clock: &dyn Clock,
) -> Result<Option<RuntimeTaskSnapshot>, ToolError> {
    let started_at = clock.now_ms() as f64;
    while (clock.now_ms() as f64) - started_at < timeout_ms {
        throw_if_aborted(&context.cancel)?;
        let Some(task) = registry.get(task_id) else {
            return Ok(None);
        };
        if !is_task_active(task.status) {
            return Ok(Some(task));
        }
        if clock
            .sleep(TASK_OUTPUT_POLL_INTERVAL, &context.cancel)
            .is_err()
        {
            throw_if_aborted(&context.cancel)?;
        }
    }
    Ok(registry.get(task_id))
}

/// `isTaskActive` (`running` or `pending`; a registry status is never `pending`).
fn is_task_active(status: SubagentTaskStatus) -> bool {
    status == SubagentTaskStatus::Running
}

/// `markTaskNotified`: the completion counts as delivered.
fn mark_task_notified(task: &RuntimeTaskSnapshot, registry: &dyn RuntimeTaskRegistry) {
    registry.update(&task.task_id, &mut |current| {
        if current.notified == Some(true) {
            current.clone()
        } else {
            RuntimeTaskSnapshot {
                notified: Some(true),
                ..current.clone()
            }
        }
    });
}

/// `emitWaitingProgress`: a `tool_call_progress` at 0 ms, so the row shows the wait.
fn emit_waiting_progress(context: &ToolExecutionContext) {
    let Some(emit_event) = &context.emit_event else {
        return;
    };
    emit_event(SessionEvent {
        id: zc_libs::ids::uuid_v4(),
        session_id: context.session_id.clone(),
        turn_id: context.turn_id.clone(),
        type_: SessionEventType::ToolCallProgress,
        timestamp: SystemClock::new().wall_ms(),
        trace_id: context.trace_id.clone(),
        sequence_number: 0,
        payload: json!({
            "toolCallId": context.tool_call_id,
            "toolName": TASK_OUTPUT_TOOL_NAME,
            "elapsedMs": 0,
        }),
    });
}

fn result_value(
    retrieval_status: TaskOutputRetrievalStatus,
    task: Option<TaskOutputTask>,
) -> Result<Value, ToolError> {
    serde_json::to_value(TaskOutputResult {
        retrieval_status,
        task,
    })
    .map_err(|error| tool_failed(&error.to_string()))
}

fn tool_failed(message: &str) -> ToolError {
    Box::new(create_core_error(
        CoreErrorType::ToolExecutionFailed,
        message,
        None,
    ))
}

/// `requireRuntimeTaskRegistry`'s error.
fn require_runtime_task_registry(context: &ToolExecutionContext) -> ToolError {
    let mut error_context = Map::new();
    error_context.insert(
        "toolCallId".to_string(),
        Value::from(context.tool_call_id.clone()),
    );
    error_context.insert("toolName".to_string(), Value::from(TASK_OUTPUT_TOOL_NAME));
    Box::new(create_core_error(
        CoreErrorType::ConfigurationError,
        "Runtime task registry is not configured for TaskOutput",
        Some(CreateCoreErrorOptions {
            context: Some(error_context),
            recoverable: Some(false),
            ..CreateCoreErrorOptions::default()
        }),
    ))
}

#[cfg(test)]
mod tests {
    //! Expected values printed by the original (`./x js lanes/t2/task_tools_probe.ts`, lines
    //! `outputLength`, `truncate`, `model.*`, `validate.*`, `output.*`, `notified.*`, `event.*`);
    //! the handler also runs end to end on the screen's adapter in
    //! crates/polybius/tests/bash_tool.rs.
    use super::*;
    use crate::runtime_task::registry::{InMemoryRuntimeTaskRegistry, RuntimeTaskType};
    use crate::tool::handlers::bash_background_lifecycle::{
        BashBackgroundLifecycleExecutionPort, BashBackgroundLifecycleMode,
        BashBackgroundLifecycleResult, RuntimeTaskPorts,
    };
    use std::collections::HashMap;
    use std::path::PathBuf;
    use std::sync::Mutex;
    use zc_contracts::interfaces::execution_port::{
        BackgroundExecutionSnapshot, ExecutionOptionalMethod, ExecutionPort, ExecutionRequest,
        ExecutionResult, ExecutionRunOptions,
    };
    use zc_contracts::interfaces::session_port::PortError;
    use zc_rt::{CancelReason, CancelToken};

    /// The probe's fake execution port: canned snapshots, and the registry as the seam.
    struct FakePort {
        snapshots: HashMap<String, BackgroundExecutionSnapshot>,
        registry: Arc<InMemoryRuntimeTaskRegistry>,
    }

    impl ExecutionPort for FakePort {
        fn implements(&self, method: ExecutionOptionalMethod) -> bool {
            method == ExecutionOptionalMethod::GetBackgroundTask
        }
        fn run(
            &self,
            _request: &ExecutionRequest,
            _options: &ExecutionRunOptions,
            _cancel: &CancelToken,
        ) -> Result<ExecutionResult, PortError> {
            Err(PortError::Unsupported { method: "run" })
        }
        fn get_background_task(
            &self,
            task_id: &str,
        ) -> Result<Option<BackgroundExecutionSnapshot>, PortError> {
            Ok(self.snapshots.get(task_id).cloned())
        }
    }

    impl BashBackgroundLifecycleExecutionPort for FakePort {
        fn run_bash_with_background_lifecycle(
            &self,
            _request: &ExecutionRequest,
            _mode: BashBackgroundLifecycleMode,
            _options: &ExecutionRunOptions,
            _cancel: &CancelToken,
        ) -> Result<BashBackgroundLifecycleResult, PortError> {
            Err(PortError::Unsupported { method: "run" })
        }
        fn runtime_task_ports(&self) -> Option<RuntimeTaskPorts> {
            Some(RuntimeTaskPorts {
                registry: self.registry.clone(),
                background_task_control: None,
                tracker: None,
            })
        }
    }

    fn stream(text: &str) -> Value {
        json!({"text": text, "bytes": text.len(), "truncated": false})
    }

    fn snapshot(id: &str, status: &str, extra: Value) -> BackgroundExecutionSnapshot {
        let mut value =
            json!({"taskId": id, "status": status, "startedAt": "1970-01-01T00:00:00.000Z"});
        for (key, field) in extra.as_object().unwrap() {
            value[key] = field.clone();
        }
        serde_json::from_value(value).unwrap()
    }

    fn result(exit_code: i64, stdout: &str, stderr: &str) -> Value {
        json!({"status": "completed", "exitCode": exit_code, "stdout": stream(stdout),
            "stderr": stream(stderr), "durationMs": 1, "timedOut": false, "cancelled": false,
            "startedAt": "1970-01-01T00:00:00.000Z", "completedAt": "1970-01-01T00:00:00.000Z"})
    }

    #[test]
    fn the_handler_reads_tasks_as_the_original() {
        let dir: PathBuf = std::env::current_exe()
            .unwrap()
            .parent()
            .unwrap()
            .join(format!("task-output-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = |name: &str| dir.join(name).display().to_string();
        let mut run_log = "r".repeat(29_998).into_bytes();
        run_log.extend("\u{e9}tail-not-read".as_bytes());
        std::fs::write(file("run.log"), run_log).unwrap();
        std::fs::write(file("done.log"), "done output\n").unwrap();
        std::fs::write(file("err.log"), "err output\n").unwrap();
        let mut big = b"HEAD".to_vec();
        big.resize(9 * 1024 * 1024 - 4, b'a');
        big.extend(b"TAIL");
        std::fs::write(file("big.log"), big).unwrap();

        let registry = Arc::new(InMemoryRuntimeTaskRegistry::new());
        let register = |id: &str, status: SubagentTaskStatus, output: &str, exit: Option<i64>| {
            registry.register(RuntimeTaskSnapshot {
                agent_id: id.to_string(),
                agent_type: "local_bash".to_string(),
                description: format!("desc {id}"),
                status,
                output_file: Some(file(output)),
                exit_code: exit,
                ..RuntimeTaskSnapshot::new(id, RuntimeTaskType::LocalBash, 0)
            });
        };
        use SubagentTaskStatus::{Completed, Failed, Running};
        register("t_run", Running, "run.log", None);
        register("t_done", Completed, "done.log", Some(4));
        register("t_same", Failed, "done.log", None);
        register("t_nosnap", Completed, "big.log", Some(1));
        register("t_nofile", Completed, "missing.log", None);
        register("t_wait", Running, "done.log", None);
        register("t_abort", Running, "run.log", None);
        let snapshots = HashMap::from([
            (
                "t_run".to_string(),
                snapshot(
                    "t_run",
                    "running",
                    json!({"outputPath": file("run.log"), "stdoutTail": "ignored"}),
                ),
            ),
            (
                "t_done".to_string(),
                snapshot(
                    "t_done",
                    "completed",
                    json!({"outputPath": file("done.log"),
                    "stderrPersistedOutputPath": file("err.log"), "result": result(0, "x", "y")}),
                ),
            ),
            (
                "t_same".to_string(),
                snapshot(
                    "t_same",
                    "failed",
                    json!({"outputPath": file("done.log"),
                    "stderrPersistedOutputPath": file("done.log")}),
                ),
            ),
            (
                "t_nofile".to_string(),
                snapshot(
                    "t_nofile",
                    "completed",
                    json!({"stdoutTail": "tail out",
                    "stderrTail": "tail err", "result": result(0, "full out", "")}),
                ),
            ),
        ]);
        let port = Arc::new(FakePort {
            snapshots,
            registry: registry.clone(),
        });
        let events: Arc<Mutex<Vec<Value>>> = Arc::default();
        let context = |id: &str, cancel: CancelToken| {
            let mut context = ToolExecutionContext::new(id, "s", "/", "/", cancel);
            context.execution_port = Some(port.clone());
            context.bash_background_lifecycle = Some(port.clone());
            let sink = Arc::clone(&events);
            context.emit_event = Some(Arc::new(move |event: SessionEvent| {
                sink.lock()
                    .unwrap()
                    .push(json!([event.type_, event.payload]));
            }));
            context
        };
        let call = |id: &str, input: Value| {
            task_output_handler(&input, &context(id, CancelToken::new())).unwrap()
        };
        let task = |status: &str, id: &str, extra: Value| {
            let mut task = json!({"task_id": id, "task_type": "local_bash", "status": status,
                "description": format!("desc {id}")});
            for (key, field) in extra.as_object().unwrap() {
                task[key] = field.clone();
            }
            task
        };
        // parse.defaults {"task_id":"a","block":true,"timeout":30000} (R13, fixed by the
        // coordinator in zc-schema).
        assert_eq!(
            zc_schema::zod3::parse(&task_output_input_schema(), &json!({"task_id": "a"}))
                .map_err(|error| error.to_string()),
            Ok(json!({"task_id": "a", "block": true, "timeout": 30000}))
        );
        // output.missing, validate.empty
        assert_eq!(
            call("missing", json!({"task_id": "zz", "block": false})),
            json!({"result": false, "errorCode": 2, "message": "No task found with ID: zz"})
        );
        assert_eq!(
            validate_task_output_input(
                &json!({"task_id": "", "block": true}),
                &ToolInputValidationContext::default()
            ),
            ToolInputValidationResult::Invalid(task_output_failure(
                1,
                "Task ID is required".to_string()
            ))
        );
        // output.t_run: the first 30,000 bytes of a running task's file; notified.t_run null.
        let running = format!("{}\u{e9}", "r".repeat(29_998));
        let running_task = task(
            "running",
            "t_run",
            json!({"output": running, "exitCode": null,
            "outputFile": file("run.log")}),
        );
        assert_eq!(
            call("t_run", json!({"task_id": "t_run", "block": false})),
            json!({"retrieval_status": "not_ready", "task": running_task})
        );
        assert_eq!(registry.get("t_run").unwrap().notified, None);
        // output.t_done, notified.t_done true
        assert_eq!(
            call("t_done", json!({"task_id": "t_done", "block": false})),
            json!({"retrieval_status": "success", "task": task("completed", "t_done",
                json!({"output": "done output\n\nerr output\n", "exitCode": 0}))})
        );
        assert_eq!(registry.get("t_done").unwrap().notified, Some(true));
        // output.t_same
        assert_eq!(
            call("t_same", json!({"task_id": "t_same", "block": false})),
            json!({"retrieval_status": "success", "task": task("failed", "t_same",
                json!({"output": "done output\n", "exitCode": null, "outputFile": file("done.log")}))})
        );
        // output.t_nosnap: 8388643 units, "[1024KB of earlier output omitted]\naaa...aTAIL"
        let nosnap = call("t_nosnap", json!({"task_id": "t_nosnap", "block": false}));
        let output = nosnap["task"]["output"].as_str().unwrap();
        assert_eq!(utf16::len(output), 8_388_643);
        assert!(
            output.starts_with("[1024KB of earlier output omitted]\naaa")
                && output.ends_with("aTAIL")
        );
        assert_eq!(
            (&nosnap["task"]["exitCode"], &nosnap["task"]["outputFile"]),
            (&json!(1), &json!(file("big.log")))
        );
        // output.t_nofile
        assert_eq!(
            call("t_nofile", json!({"task_id": "t_nofile", "block": false})),
            json!({"retrieval_status": "success", "task": task("completed", "t_nofile",
                json!({"output": "full out", "exitCode": 0}))})
        );
        // output.t_run_timeout
        assert_eq!(
            call(
                "t_run_timeout",
                json!({"task_id": "t_run", "block": true, "timeout": 250})
            ),
            json!({"retrieval_status": "timeout", "task": running_task})
        );
        // output.t_wait, notified.t_wait true
        let waited = std::thread::scope(|scope| {
            scope.spawn(|| {
                std::thread::sleep(Duration::from_millis(250));
                registry.update("t_wait", &mut |t| RuntimeTaskSnapshot {
                    status: Completed,
                    exit_code: Some(0),
                    ..t.clone()
                });
            });
            call(
                "t_wait",
                json!({"task_id": "t_wait", "block": true, "timeout": 5000}),
            )
        });
        assert_eq!(
            waited,
            json!({"retrieval_status": "success", "task": task("completed", "t_wait",
                json!({"output": "done output\n", "exitCode": 0, "outputFile": file("done.log")}))})
        );
        assert_eq!(registry.get("t_wait").unwrap().notified, Some(true));
        // output.t_run_abort: "Task output wait aborted"
        let cancel = CancelToken::new();
        let aborted = std::thread::scope(|scope| {
            scope.spawn(|| {
                std::thread::sleep(Duration::from_millis(150));
                cancel.cancel(CancelReason::User);
            });
            task_output_handler(
                &json!({"task_id": "t_abort", "block": true, "timeout": 5000}),
                &context("t_run_abort", cancel.clone()),
            )
        });
        assert_eq!(aborted.unwrap_err().message, "Task output wait aborted");
        // output.t_run_removed
        let removed = std::thread::scope(|scope| {
            scope.spawn(|| {
                std::thread::sleep(Duration::from_millis(150));
                registry.remove("t_run");
            });
            call(
                "t_run_removed",
                json!({"task_id": "t_run", "block": true, "timeout": 5000}),
            )
        });
        assert_eq!(
            removed,
            json!({"retrieval_status": "timeout", "task": null})
        );
        // event.t_*: one progress event per waiting call.
        let events = events.lock().unwrap();
        assert_eq!(events.len(), 4);
        assert_eq!(
            events[1],
            json!(["tool_call_progress", {"toolCallId": "t_wait", "toolName": "TaskOutput", "elapsedMs": 0}])
        );
    }

    #[test]
    fn output_lengths_and_truncation_equal_the_original() {
        let configured = [
            None,
            Some(""),
            Some("abc"),
            Some("0"),
            Some("-5"),
            Some("100"),
            Some("200000"),
            Some("12.7"),
            Some(" 50"),
            Some("7x"),
        ];
        let got: Vec<usize> = configured
            .iter()
            .map(|value| resolve_task_output_length(*value))
            .collect();
        assert_eq!(
            got,
            [32000, 32000, 32000, 32000, 32000, 100, 160000, 12, 50, 7]
        );
        assert_eq!(
            truncate_task_output(&format!("{}END", "x".repeat(100)), "/o/f", Some("60")),
            format!("[Truncated. Full output: /o/f]\n\n{}END", "x".repeat(25))
        );
        assert_eq!(truncate_task_output("short", "/o/f", Some("60")), "short");
        let astral = "\u{1d11e}";
        assert_eq!(
            truncate_task_output(&format!("a{}", astral.repeat(40)), "/o/f", Some("40")),
            format!("[Truncated. Full output: /o/f]\n\n{}", astral.repeat(4))
        );
    }

    #[test]
    fn model_content_equals_the_original() {
        let task = |extra: Value| {
            let mut task = json!({"task_id": "exec_1", "task_type": "local_bash",
                "status": "completed", "description": "d", "output": ""});
            for (key, value) in extra.as_object().unwrap() {
                task[key] = value.clone();
            }
            task
        };
        let head = "<retrieval_status>success</retrieval_status>\n\n<task_id>exec_1</task_id>\n\n<task_type>local_bash</task_type>\n\n";
        let cases = [
            (
                json!({"retrieval_status": "not_ready", "task": task(json!({"status": "running", "output": "partial\n", "exitCode": null}))}),
                "<retrieval_status>not_ready</retrieval_status>\n\n<task_id>exec_1</task_id>\n\n<task_type>local_bash</task_type>\n\n<status>running</status>\n\n<output>\npartial\n</output>".to_string(),
            ),
            (
                json!({"retrieval_status": "success", "task": task(json!({"output": "hello  \n\n", "exitCode": 0, "outputFile": "/o/x.log"}))}),
                format!("{head}<status>completed</status>\n\n<exit_code>0</exit_code>\n\n<output>\nhello\n</output>"),
            ),
            (
                json!({"retrieval_status": "success", "task": task(json!({"output": " \n\t", "exitCode": 2}))}),
                format!("{head}<status>completed</status>\n\n<exit_code>2</exit_code>"),
            ),
            (
                json!({"retrieval_status": "success", "task": task(json!({"status": "failed", "error": "boom"}))}),
                format!("{head}<status>failed</status>\n\n<error>boom</error>"),
            ),
            (
                json!({"retrieval_status": "timeout", "task": null}),
                "<retrieval_status>timeout</retrieval_status>".to_string(),
            ),
        ];
        for (output, expected) in cases {
            assert_eq!(
                format_task_output_model_content_with(&output, None),
                expected
            );
        }
        // model.long 32154 / model.longNoFile 40159 (UTF-16 lengths), both ending in TAIL.
        for (file, length) in [(Some("/o/l.log"), 32_154), (None, 40_159)] {
            let mut task = task(json!({"output": format!("{}TAIL\n", "y".repeat(40_000))}));
            if let Some(file) = file {
                task["outputFile"] = json!(file);
            } else {
                task["output"] = json!(format!("{}TAIL", "y".repeat(40_000)));
            }
            let text = format_task_output_model_content_with(
                &json!({"retrieval_status": "success", "task": task}),
                None,
            );
            assert_eq!(utf16::len(&text), length);
            assert!(text.ends_with("TAIL\n</output>"));
        }
    }
}
