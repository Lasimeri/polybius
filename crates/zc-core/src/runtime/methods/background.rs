//! Port of `apps/zcode-cli/packages/core/src/runtime/methods/background.ts` (484 lines): the
//! session's background tasks (query, cancel, stop dispatch by task type, the Bash payload).
//!
//! Compiled and tested now: the re-exports of the stop types, [`build_background_task_payload`]
//! and the pure helpers. The original's `buildBackgroundTaskPayload` is a runtime method whose
//! `this` it never reads; here it is a free function without the runtime (the trait method of
//! internal_turn_methods.rs delegates to it). The private helpers are `pub` so that they compile
//! and are tested before their gated callers do.
//!
//! Every runtime function compiles (eighth run): `has_running_background_tasks`,
//! `cancel_background_task`, `stop_background_task`, `resolve_background_stop_target`,
//! `stop_local_agent_background_task`, `stop_local_bash_background_task`,
//! `cancel_running_runtime_background_tasks`. A runtime method's call of another is the callee
//! file's free function (ruling on R-T5-15): `events::{create_event, append_event}`,
//! `message_persistence::rebuild_projection`. Their test waits on `AgentRuntime::new`.
//!
//! Mapping (lanes/t5/STATUS.md section 2): `this` is `&AgentRuntime`; ports and the registry are
//! copied out under the lock and called with it released; `new Date()` is the wall clock in
//! milliseconds; a rejected port promise is `Err`.

use zc_contracts::interfaces::execution_port::{
    BackgroundExecutionSnapshot, BackgroundExecutionStatus,
};
use zc_contracts::interfaces::session_port::{
    BackgroundTaskInfo, BackgroundTaskInfoStatus, BackgroundTaskKind,
};

use crate::runtime::internal_turn_methods::BackgroundTaskPayloadOverrides;
use crate::runtime_task::registry::{
    RuntimeTaskSnapshot, RuntimeTaskType, is_terminal_runtime_task,
};

use super::background_stop_types::{
    RuntimeBackgroundStopFailureReason, RuntimeBackgroundStopStatus, RuntimeBackgroundStopTarget,
    TypedRuntimeBackgroundStopTarget,
};
pub use super::background_stop_types::{RuntimeBackgroundStopOptions, RuntimeBackgroundStopResult};

use zc_contracts::events::session_events::SessionEventType;
use zc_contracts::interfaces::execution_port::ExecutionOptionalMethod;
use zc_contracts::interfaces::session_port::BackgroundTaskCancelResult;
use zc_contracts::interfaces::session_store_port::SessionTaskType;
use zc_contracts::interfaces::subagent_port::SubagentOptionalMethod;
use zc_contracts::interfaces::subagent_port::SubagentTaskStatus;
use zc_contracts::tracing::tracer::TraceContext;
use zc_json::value::json;
use zc_rt::{CancelToken, Clock, SystemClock};

use crate::runtime::agent_runtime::AgentRuntime;
use crate::runtime::deps::trace_log_context;
use crate::runtime::internal_turn_methods::{
    CancelBackgroundTaskOptions, CancelRunningRuntimeBackgroundTasksInput,
};
use crate::runtime::methods::background_stop_dynamic_workflow::stop_dynamic_workflow_background_task;
use crate::runtime::methods::events::{append_event, create_event};
use crate::runtime::methods::message_persistence::rebuild_projection;
use crate::runtime::types::RuntimeError;
use crate::runtime_task::registry::has_running_background_runtime_task;

/// The synchronous authoritative query of the session's resident pool.
///
/// The protocol layer's activeAbortController covers only the foreground turn; background
/// Bash/Agent/Workflow have left the foreground turn but the current runtime must still receive
/// their terminal states and wake-up notifications. The reclaim decision must read the runtime
/// task registry directly, never guess from the protocol projection or the UI state.
pub fn has_running_background_tasks(runtime: &AgentRuntime) -> bool {
    let registry = runtime.lock().runtime_task_registry.clone();
    has_running_background_runtime_task(registry.as_ref())
}

/// `cancelBackgroundTask(taskId, options = {})`.
pub fn cancel_background_task(
    runtime: &AgentRuntime,
    task_id: &str,
    options: Option<CancelBackgroundTaskOptions>,
) -> Result<BackgroundTaskCancelResult, RuntimeError> {
    let options = options.unwrap_or_default();
    // cancelBackgroundTask is called only by the GUI and the background panel (v4
    // cancelBackgroundWork): this is the user's hand.
    let result = stop_background_task(
        runtime,
        task_id,
        RuntimeBackgroundStopOptions {
            initiator: Some(super::background_stop_types::RuntimeBackgroundStopInitiator::User),
            strict: None,
            trace_context: options.trace_context,
        },
    )?;
    let (already_terminal, status) = match &result {
        RuntimeBackgroundStopResult::Failed { reason, status, .. } => {
            return Ok(BackgroundTaskCancelResult {
                cancelled: false,
                reason: Some(reason.as_str().to_string()),
                snapshot: None,
                status: to_background_task_info_status(*status)
                    .unwrap_or(BackgroundTaskInfoStatus::Lost),
                task_id: task_id.to_string(),
            });
        }
        RuntimeBackgroundStopResult::Ok {
            already_terminal,
            status,
            ..
        } => (*already_terminal, *status),
    };
    let projection = rebuild_projection(runtime)?;
    let status =
        to_background_task_info_status(Some(status)).unwrap_or(BackgroundTaskInfoStatus::Lost);
    Ok(BackgroundTaskCancelResult {
        cancelled: status == BackgroundTaskInfoStatus::Cancelled,
        reason: already_terminal
            .unwrap_or(false)
            .then(|| "background_task_not_running".to_string()),
        snapshot: projection
            .background_tasks
            .into_iter()
            .find(|task| task.task_id == task_id),
        status,
        task_id: task_id.to_string(),
    })
}

/// `stopBackgroundTask(taskId, options)`.
pub fn stop_background_task(
    runtime: &AgentRuntime,
    task_id: &str,
    options: RuntimeBackgroundStopOptions,
) -> Result<RuntimeBackgroundStopResult, RuntimeError> {
    let trace_context = options
        .trace_context
        .clone()
        .unwrap_or_else(|| runtime.lock().root_trace_context.clone());
    let Some(target) = resolve_background_stop_target(runtime, task_id)? else {
        return Ok(RuntimeBackgroundStopResult::Failed {
            reason: RuntimeBackgroundStopFailureReason::BackgroundTaskNotFound,
            status: None,
            task_id: task_id.to_string(),
            type_: None,
        });
    };
    let Some(target) = is_typed_background_stop_target(target.clone()) else {
        return Ok(unsupported_background_stop_result(&target));
    };

    if is_terminal_background_stop_target(&target) {
        if options.strict == Some(true) {
            return Ok(RuntimeBackgroundStopResult::Failed {
                reason: RuntimeBackgroundStopFailureReason::BackgroundTaskNotRunning,
                status: target.current_status,
                task_id: task_id.to_string(),
                type_: Some(target.task_type),
            });
        }
        return Ok(RuntimeBackgroundStopResult::Ok {
            already_terminal: Some(true),
            command: command_from_runtime_task(
                target.registry_task.as_ref(),
                target.existing.as_ref(),
            ),
            status: target
                .current_status
                .unwrap_or(RuntimeBackgroundStopStatus::Lost),
            task_id: task_id.to_string(),
            type_: target.task_type,
        });
    }

    if target.task_type == RuntimeTaskType::LocalAgent {
        return stop_local_agent_background_task(runtime, &target);
    }

    if target.task_type == RuntimeTaskType::LocalBash {
        return stop_local_bash_background_task(runtime, &target, &trace_context);
    }

    if target.task_type == RuntimeTaskType::LocalDynamicWorkflow {
        return stop_dynamic_workflow_background_task(
            runtime,
            &target,
            |target| unsupported_background_stop_result(target),
            options.initiator,
        );
    }

    Ok(unsupported_background_stop_result(&target))
}

/// `resolveBackgroundStopTarget(taskId)`.
fn resolve_background_stop_target(
    runtime: &AgentRuntime,
    task_id: &str,
) -> Result<Option<RuntimeBackgroundStopTarget>, RuntimeError> {
    let registry = runtime.lock().runtime_task_registry.clone();
    let registry_task = registry.get(task_id);
    let projection = rebuild_projection(runtime)?;
    let existing = projection
        .background_tasks
        .into_iter()
        .find(|task| task.task_id == task_id)
        .or_else(|| {
            registry_task
                .as_ref()
                .map(background_info_from_runtime_task)
        });
    if registry_task.is_none() && existing.is_none() {
        return Ok(None);
    }

    let task_type = registry_task
        .as_ref()
        .map(|task| task.type_)
        .or_else(|| runtime_task_type_from_background_info(existing.as_ref()));
    Ok(Some(RuntimeBackgroundStopTarget {
        current_status: registry_task
            .as_ref()
            .map(|task| RuntimeBackgroundStopStatus::from(task.status))
            .or_else(|| existing.as_ref().map(|task| task.status.into())),
        existing,
        registry_task,
        task_id: task_id.to_string(),
        task_type,
    }))
}

/// `isTerminalBackgroundStopTarget(target)`.
pub fn is_terminal_background_stop_target(target: &RuntimeBackgroundStopTarget) -> bool {
    target
        .registry_task
        .as_ref()
        .is_some_and(|task| is_terminal_runtime_task(task.status))
        || is_terminal_background_task_info_status(target.existing.as_ref().map(|task| task.status))
}

/// `isTypedBackgroundStopTarget(target)`: the type guard is a conversion that succeeds when the
/// task type is known.
pub fn is_typed_background_stop_target(
    target: RuntimeBackgroundStopTarget,
) -> Option<TypedRuntimeBackgroundStopTarget> {
    let task_type = target.task_type?;
    Some(TypedRuntimeBackgroundStopTarget { target, task_type })
}

/// `unsupportedBackgroundStopResult(target)`.
pub fn unsupported_background_stop_result(
    target: &RuntimeBackgroundStopTarget,
) -> RuntimeBackgroundStopResult {
    RuntimeBackgroundStopResult::Failed {
        reason: RuntimeBackgroundStopFailureReason::BackgroundTaskCancelNotSupported,
        status: target.current_status,
        task_id: target.task_id.clone(),
        type_: target.task_type,
    }
}

/// `stopLocalAgentBackgroundTask(target)`.
fn stop_local_agent_background_task(
    runtime: &AgentRuntime,
    target: &TypedRuntimeBackgroundStopTarget,
) -> Result<RuntimeBackgroundStopResult, RuntimeError> {
    let subagent_port = runtime.lock().subagent_port.clone();
    let Some(subagent_port) =
        subagent_port.filter(|port| port.implements(SubagentOptionalMethod::StopTask))
    else {
        return Ok(unsupported_background_stop_result(target));
    };
    let Some(snapshot) = subagent_port.stop_task(&target.task_id, &CancelToken::new())? else {
        return Ok(RuntimeBackgroundStopResult::Failed {
            reason: RuntimeBackgroundStopFailureReason::BackgroundTaskNotFound,
            status: Some(RuntimeBackgroundStopStatus::Lost),
            task_id: target.task_id.clone(),
            type_: Some(target.task_type),
        });
    };
    Ok(RuntimeBackgroundStopResult::Ok {
        already_terminal: None,
        command: command_from_runtime_task(target.registry_task.as_ref(), target.existing.as_ref()),
        status: snapshot.status.into(),
        task_id: target.task_id.clone(),
        type_: RuntimeTaskType::LocalAgent,
    })
}

/// `stopLocalBashBackgroundTask(target, traceContext)`.
fn stop_local_bash_background_task(
    runtime: &AgentRuntime,
    target: &TypedRuntimeBackgroundStopTarget,
    trace_context: &TraceContext,
) -> Result<RuntimeBackgroundStopResult, RuntimeError> {
    let (execution_port, registry) = {
        let internal = runtime.lock();
        (
            internal.execution_port.clone(),
            internal.runtime_task_registry.clone(),
        )
    };
    let Some(execution_port) = execution_port
        .filter(|port| port.implements(ExecutionOptionalMethod::CancelBackgroundTask))
    else {
        return Ok(unsupported_background_stop_result(target));
    };

    let cancel_requested_at = SystemClock::new().wall_ms();
    if target.existing.as_ref().map(|task| task.status) == Some(BackgroundTaskInfoStatus::Running) {
        let payload = build_background_task_payload(
            &target.task_id,
            target.existing.as_ref(),
            None,
            BackgroundTaskPayloadOverrides {
                cancel_requested_at: Some(cancel_requested_at),
                cancellable: Some(false),
                completed_at: None,
                status: Some(BackgroundTaskInfoStatus::Running),
            },
        );
        let event = create_event(
            runtime,
            SessionEventType::BackgroundTaskUpdated,
            payload_value(&payload),
            trace_context,
        );
        append_event(runtime, event, trace_context)?;
    }

    let Some(snapshot) = execution_port.cancel_background_task(&target.task_id)? else {
        let completed_at = SystemClock::new().wall_ms();
        if target.registry_task.is_some() {
            registry.update(&target.task_id, &mut |current| {
                if is_terminal_runtime_task(current.status) {
                    current.clone()
                } else {
                    let mut next = current.clone();
                    next.completed_at = Some(completed_at);
                    next.is_backgrounded = Some(true);
                    next.status = SubagentTaskStatus::Lost;
                    next
                }
            });
        }
        let payload = build_background_task_payload(
            &target.task_id,
            target.existing.as_ref(),
            None,
            BackgroundTaskPayloadOverrides {
                cancel_requested_at: Some(cancel_requested_at),
                cancellable: Some(false),
                completed_at: Some(completed_at),
                status: Some(BackgroundTaskInfoStatus::Lost),
            },
        );
        let event = create_event(
            runtime,
            SessionEventType::BackgroundTaskCompleted,
            payload_value(&payload),
            trace_context,
        );
        append_event(runtime, event, trace_context)?;
        return Ok(RuntimeBackgroundStopResult::Failed {
            reason: RuntimeBackgroundStopFailureReason::BackgroundTaskNotFound,
            status: Some(RuntimeBackgroundStopStatus::Lost),
            task_id: target.task_id.clone(),
            type_: Some(RuntimeTaskType::LocalBash),
        });
    };

    let status = if snapshot.status == BackgroundExecutionStatus::Running {
        BackgroundTaskInfoStatus::Cancelled
    } else {
        background_info_status_from_execution(snapshot.status)
    };
    if target.registry_task.is_none() {
        let payload = build_background_task_payload(
            &target.task_id,
            target.existing.as_ref(),
            Some(&snapshot),
            BackgroundTaskPayloadOverrides {
                cancel_requested_at: Some(cancel_requested_at),
                cancellable: Some(false),
                completed_at: Some(
                    snapshot
                        .completed_at
                        .unwrap_or_else(|| SystemClock::new().wall_ms()),
                ),
                status: Some(status),
            },
        );
        let event = create_event(
            runtime,
            SessionEventType::BackgroundTaskCompleted,
            payload_value(&payload),
            trace_context,
        );
        append_event(runtime, event, trace_context)?;
    }
    Ok(RuntimeBackgroundStopResult::Ok {
        already_terminal: None,
        command: command_from_runtime_task(target.registry_task.as_ref(), target.existing.as_ref()),
        status: status.into(),
        task_id: target.task_id.clone(),
        type_: RuntimeTaskType::LocalBash,
    })
}

/// The event payload of a background task info (its JSON object).
fn payload_value(payload: &BackgroundTaskInfo) -> serde_json::Value {
    serde_json::to_value(payload).expect("BackgroundTaskInfo serializes: plain data")
}

/// `cancelRunningRuntimeBackgroundTasks(input)`.
pub fn cancel_running_runtime_background_tasks(
    runtime: &AgentRuntime,
    input: CancelRunningRuntimeBackgroundTasksInput,
) -> Result<(), RuntimeError> {
    let (task_type, root_trace_context, registry, logger) = {
        let internal = runtime.lock();
        (
            internal.config.task_type,
            internal.root_trace_context.clone(),
            internal.runtime_task_registry.clone(),
            internal.logger.clone(),
        )
    };
    if task_type != Some(SessionTaskType::SubagentChild) {
        return Ok(());
    }
    let trace_context = input.trace_context.unwrap_or(root_trace_context);
    let tasks: Vec<RuntimeTaskSnapshot> = registry
        .all()
        .into_iter()
        .map(|(_, task)| task)
        .filter(|task| {
            task.type_ == RuntimeTaskType::LocalBash
                && task.is_backgrounded == Some(true)
                && task.status == SubagentTaskStatus::Running
        })
        .collect();

    for task in tasks {
        if let Some(logger) = &logger {
            logger.info(
                "Cancelling subagent background task during runtime cleanup",
                Some(&trace_log_context(
                    &trace_context,
                    json!({
                        "event": "runtime.background_task.cleanup_cancel",
                        "module": "core.runtime",
                        "reason": "subagent_cancelled",
                        "taskId": task.task_id,
                    }),
                )),
            );
        }
        stop_background_task(
            runtime,
            &task.task_id,
            RuntimeBackgroundStopOptions {
                initiator: None,
                strict: None,
                trace_context: Some(trace_context.clone()),
            },
        )?;
    }
    Ok(())
}

/// `a || b || c` over optional strings: the first non-empty one, else the last operand.
fn or_truthy(values: [Option<&String>; 3]) -> Option<String> {
    values
        .iter()
        .flatten()
        .find(|value| !value.is_empty())
        .map(|value| (*value).clone())
        .or_else(|| values[2].cloned())
}

/// `BackgroundExecutionSnapshot["status"]` read as a `BackgroundTaskInfoStatus` (the same
/// literals; the original casts).
pub fn background_info_status_from_execution(
    status: BackgroundExecutionStatus,
) -> BackgroundTaskInfoStatus {
    match status {
        BackgroundExecutionStatus::Running => BackgroundTaskInfoStatus::Running,
        BackgroundExecutionStatus::Completed => BackgroundTaskInfoStatus::Completed,
        BackgroundExecutionStatus::Failed => BackgroundTaskInfoStatus::Failed,
        BackgroundExecutionStatus::TimedOut => BackgroundTaskInfoStatus::TimedOut,
        BackgroundExecutionStatus::Cancelled => BackgroundTaskInfoStatus::Cancelled,
        BackgroundExecutionStatus::SpawnError => BackgroundTaskInfoStatus::SpawnError,
    }
}

/// `buildBackgroundTaskPayload(taskId, existing, snapshot, overrides = {})`.
pub fn build_background_task_payload(
    task_id: &str,
    existing: Option<&BackgroundTaskInfo>,
    snapshot: Option<&BackgroundExecutionSnapshot>,
    overrides: BackgroundTaskPayloadOverrides,
) -> BackgroundTaskInfo {
    let result = snapshot.and_then(|snapshot| snapshot.result.as_ref());
    let stdout_bytes = result
        .map(|result| result.stdout.bytes)
        .or_else(|| snapshot.and_then(|snapshot| snapshot.stdout_bytes))
        .or_else(|| existing.and_then(|existing| existing.stdout_bytes));
    let stderr_bytes = result
        .map(|result| result.stderr.bytes)
        .or_else(|| snapshot.and_then(|snapshot| snapshot.stderr_bytes))
        .or_else(|| existing.and_then(|existing| existing.stderr_bytes));
    let stdout_tail = or_truthy([
        result.map(|result| &result.stdout.text),
        snapshot.and_then(|snapshot| snapshot.stdout_tail.as_ref()),
        existing.and_then(|existing| existing.stdout_tail.as_ref()),
    ]);
    let stderr_tail = or_truthy([
        result.map(|result| &result.stderr.text),
        snapshot.and_then(|snapshot| snapshot.stderr_tail.as_ref()),
        existing.and_then(|existing| existing.stderr_tail.as_ref()),
    ]);
    let stdout_persisted_output_path = snapshot
        .and_then(|snapshot| snapshot.stdout_persisted_output_path.clone())
        .or_else(|| result.and_then(|result| result.stdout.artifact_path.clone()))
        .or_else(|| existing.and_then(|existing| existing.stdout_persisted_output_path.clone()));
    let stderr_persisted_output_path = snapshot
        .and_then(|snapshot| snapshot.stderr_persisted_output_path.clone())
        .or_else(|| result.and_then(|result| result.stderr.artifact_path.clone()))
        .or_else(|| existing.and_then(|existing| existing.stderr_persisted_output_path.clone()));
    let output_bytes = if stdout_bytes.is_none() && stderr_bytes.is_none() {
        existing.and_then(|existing| existing.output_bytes)
    } else {
        Some(stdout_bytes.unwrap_or(0) + stderr_bytes.unwrap_or(0))
    };
    let output_path = snapshot
        .and_then(|snapshot| snapshot.output_path.clone())
        .or_else(|| stdout_persisted_output_path.clone())
        .or_else(|| stderr_persisted_output_path.clone())
        .or_else(|| existing.and_then(|existing| existing.output_path.clone()));
    // `a || b || c || d` over booleans whose last two may be undefined: the first true, else
    // the last operand.
    let output_truncated = match result {
        None => existing.and_then(|existing| existing.output_truncated),
        Some(result) => {
            if result.stdout.truncated
                || result.stderr.truncated
                || result.stdout.artifact_truncated == Some(true)
                || result.stderr.artifact_truncated == Some(true)
            {
                Some(true)
            } else {
                result.stderr.artifact_truncated
            }
        }
    };
    let status = overrides.status.unwrap_or_else(|| {
        snapshot
            .map(|snapshot| background_info_status_from_execution(snapshot.status))
            .or_else(|| existing.map(|existing| existing.status))
            .unwrap_or(BackgroundTaskInfoStatus::Lost)
    });

    BackgroundTaskInfo {
        task_id: task_id.to_string(),
        tool_call_id: existing.and_then(|existing| existing.tool_call_id.clone()),
        tool_name: existing.and_then(|existing| existing.tool_name.clone()),
        // This builder serves only the local Bash stop/update; the Agent terminal state comes
        // from the subagent runner.
        task_kind: Some(BackgroundTaskKind::Bash),
        child_session_id: None,
        blocked: existing.and_then(|existing| existing.blocked),
        blocked_reason: existing.and_then(|existing| existing.blocked_reason.clone()),
        cancellable: Some(
            overrides
                .cancellable
                .unwrap_or(status == BackgroundTaskInfoStatus::Running && snapshot.is_some()),
        ),
        cancel_requested_at: overrides
            .cancel_requested_at
            .or_else(|| existing.and_then(|existing| existing.cancel_requested_at)),
        command: existing.and_then(|existing| existing.command.clone()),
        description: existing.and_then(|existing| existing.description.clone()),
        status,
        pid: snapshot
            .and_then(|snapshot| snapshot.pid)
            .or_else(|| result.and_then(|result| result.pid))
            .or_else(|| existing.and_then(|existing| existing.pid)),
        started_at: snapshot
            .map(|snapshot| snapshot.started_at)
            .or_else(|| result.map(|result| result.started_at))
            .or_else(|| existing.and_then(|existing| existing.started_at)),
        completed_at: overrides
            .completed_at
            .or_else(|| snapshot.and_then(|snapshot| snapshot.completed_at))
            .or_else(|| existing.and_then(|existing| existing.completed_at)),
        output_path,
        stderr_persisted_output_path,
        stdout_persisted_output_path,
        output_bytes,
        output_truncated,
        output_tail: stdout_tail
            .clone()
            .or_else(|| stderr_tail.clone())
            .or_else(|| existing.and_then(|existing| existing.output_tail.clone())),
        stderr_bytes,
        stderr_tail,
        stdout_bytes,
        stdout_tail,
        terminal_id: Some(
            existing
                .and_then(|existing| existing.terminal_id.clone())
                .unwrap_or_else(|| task_id.to_string()),
        ),
    }
}

/// `backgroundInfoFromRuntimeTask(task)`.
pub fn background_info_from_runtime_task(task: &RuntimeTaskSnapshot) -> BackgroundTaskInfo {
    BackgroundTaskInfo {
        task_id: task.task_id.clone(),
        tool_call_id: task.parent_tool_call_id.as_ref().map(|id| id.to_string()),
        tool_name: Some(tool_name_from_runtime_task_type(task.type_).to_string()),
        task_kind: None,
        child_session_id: None,
        blocked: None,
        blocked_reason: None,
        cancellable: Some(
            task.status == zc_contracts::interfaces::subagent_port::SubagentTaskStatus::Running,
        ),
        cancel_requested_at: None,
        command: command_from_runtime_task(Some(task), None),
        description: Some(task.description.clone()),
        status: to_background_task_info_status(Some(task.status.into()))
            .unwrap_or(BackgroundTaskInfoStatus::Lost),
        pid: task.pid,
        started_at: Some(task.started_at),
        completed_at: task.completed_at,
        output_path: task.output_file.clone(),
        stderr_persisted_output_path: None,
        stdout_persisted_output_path: None,
        output_bytes: None,
        output_truncated: None,
        output_tail: None,
        stderr_bytes: None,
        stderr_tail: None,
        stdout_bytes: None,
        stdout_tail: None,
        terminal_id: Some(task.task_id.clone()),
    }
}

/// `commandFromRuntimeTask(task, existing)`.
pub fn command_from_runtime_task(
    task: Option<&RuntimeTaskSnapshot>,
    existing: Option<&BackgroundTaskInfo>,
) -> Option<String> {
    // TaskStop returns the short description for local_agent; an old projection's command may
    // already hold the whole prompt, so the runtime task must be read before existing.command.
    if let Some(task) = task.filter(|task| task.type_ == RuntimeTaskType::LocalAgent) {
        return Some(task.description.clone());
    }
    if task.is_none()
        && existing.and_then(|existing| existing.tool_name.as_deref()) == Some("Agent")
    {
        return existing.and_then(|existing| existing.description.clone());
    }
    if let Some(command) = existing
        .and_then(|existing| existing.command.as_ref())
        .filter(|command| !command.is_empty())
    {
        return Some(command.clone());
    }
    if let Some(task) = task.filter(|task| task.type_ == RuntimeTaskType::LocalBash) {
        if !task.description.is_empty() {
            return Some(task.description.clone());
        }
        return task.prompt.clone();
    }
    task.and_then(|task| task.prompt.clone())
}

/// `runtimeTaskTypeFromBackgroundInfo(task)`.
pub fn runtime_task_type_from_background_info(
    task: Option<&BackgroundTaskInfo>,
) -> Option<RuntimeTaskType> {
    match task.and_then(|task| task.tool_name.as_deref()) {
        Some("Bash") => Some(RuntimeTaskType::LocalBash),
        Some("Agent") => Some(RuntimeTaskType::LocalAgent),
        Some("Workflow") => Some(RuntimeTaskType::LocalWorkflow),
        Some("CreateWorkflow") | Some("AmendWorkflow") => {
            Some(RuntimeTaskType::LocalDynamicWorkflow)
        }
        _ => None,
    }
}

/// `toolNameFromRuntimeTaskType(type)`.
pub fn tool_name_from_runtime_task_type(type_: RuntimeTaskType) -> &'static str {
    match type_ {
        RuntimeTaskType::LocalAgent => "Agent",
        RuntimeTaskType::LocalBash => "Bash",
        RuntimeTaskType::LocalWorkflow => "Workflow",
        RuntimeTaskType::LocalDynamicWorkflow => "CreateWorkflow",
        RuntimeTaskType::MonitorMcp => "Monitor",
    }
}

/// `isTerminalBackgroundTaskInfoStatus(status)`.
pub fn is_terminal_background_task_info_status(status: Option<BackgroundTaskInfoStatus>) -> bool {
    status.is_some_and(|status| status != BackgroundTaskInfoStatus::Running)
}

/// `toBackgroundTaskInfoStatus(status)`.
pub fn to_background_task_info_status(
    status: Option<RuntimeBackgroundStopStatus>,
) -> Option<BackgroundTaskInfoStatus> {
    match status? {
        RuntimeBackgroundStopStatus::Cancelled
        | RuntimeBackgroundStopStatus::Killed
        | RuntimeBackgroundStopStatus::Stopped => Some(BackgroundTaskInfoStatus::Cancelled),
        RuntimeBackgroundStopStatus::Completed => Some(BackgroundTaskInfoStatus::Completed),
        RuntimeBackgroundStopStatus::Failed => Some(BackgroundTaskInfoStatus::Failed),
        RuntimeBackgroundStopStatus::Lost => Some(BackgroundTaskInfoStatus::Lost),
        RuntimeBackgroundStopStatus::Running => Some(BackgroundTaskInfoStatus::Running),
        RuntimeBackgroundStopStatus::SpawnError => Some(BackgroundTaskInfoStatus::SpawnError),
        RuntimeBackgroundStopStatus::TimedOut => Some(BackgroundTaskInfoStatus::TimedOut),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const EXISTING: &str = r#"{"taskId":"task-1","toolCallId":"call-1","toolName":"Bash","taskKind":"bash","cancellable":true,"command":"sleep 9","description":"sleeper","status":"running","pid":41,"startedAt":"1970-01-01T00:00:01.000Z","outputPath":"/out/existing.log","outputBytes":7,"outputTail":"old tail","stdoutTail":"","terminalId":"term-1"}"#;

    fn overrides(
        cancel_requested_at: Option<i64>,
        cancellable: Option<bool>,
        completed_at: Option<i64>,
        status: Option<BackgroundTaskInfoStatus>,
    ) -> BackgroundTaskPayloadOverrides {
        BackgroundTaskPayloadOverrides {
            cancel_requested_at,
            cancellable,
            completed_at,
            status,
        }
    }

    /// Every row of `lanes/t5/run5_probe.ts` ("payload ..."): the inputs are the probe's printed
    /// inputs, the expected JSON its printed output (same key order).
    #[test]
    fn build_background_task_payload_matches_the_original() {
        let cases = [
            (
                "existing cancel request",
                "task-1",
                Some(EXISTING),
                None,
                overrides(
                    Some(3000),
                    Some(false),
                    None,
                    Some(BackgroundTaskInfoStatus::Running),
                ),
                r#"{"taskId":"task-1","toolCallId":"call-1","toolName":"Bash","taskKind":"bash","cancellable":false,"cancelRequestedAt":"1970-01-01T00:00:03.000Z","command":"sleep 9","description":"sleeper","status":"running","pid":41,"startedAt":"1970-01-01T00:00:01.000Z","outputPath":"/out/existing.log","outputBytes":7,"outputTail":"","stdoutTail":"","terminalId":"term-1"}"#,
            ),
            (
                "nothing",
                "task-1",
                None,
                None,
                overrides(None, None, None, None),
                r#"{"taskId":"task-1","taskKind":"bash","cancellable":false,"status":"lost","terminalId":"task-1"}"#,
            ),
            (
                "running snapshot",
                "task-2",
                None,
                Some(
                    r#"{"taskId":"task-2","status":"running","startedAt":"1970-01-01T00:00:04.000Z","pid":44,"stdoutBytes":3,"stdoutTail":"abc"}"#,
                ),
                overrides(None, None, None, None),
                r#"{"taskId":"task-2","taskKind":"bash","cancellable":true,"status":"running","pid":44,"startedAt":"1970-01-01T00:00:04.000Z","outputBytes":3,"outputTail":"abc","stdoutBytes":3,"stdoutTail":"abc","terminalId":"task-2"}"#,
            ),
            (
                "result falsy tails",
                "task-1",
                Some(EXISTING),
                Some(
                    r#"{"taskId":"task-1","status":"completed","startedAt":"1970-01-01T00:00:02.000Z","completedAt":"1970-01-01T00:00:02.005Z","result":{"status":"completed","exitCode":0,"stdout":{"text":"","bytes":0,"truncated":false,"artifactPath":"/out/stdout.log"},"stderr":{"text":"err","bytes":3,"truncated":false},"durationMs":5,"timedOut":false,"cancelled":false,"startedAt":"1970-01-01T00:00:02.000Z","completedAt":"1970-01-01T00:00:02.005Z","pid":43}}"#,
                ),
                overrides(
                    None,
                    Some(false),
                    Some(5000),
                    Some(BackgroundTaskInfoStatus::Cancelled),
                ),
                r#"{"taskId":"task-1","toolCallId":"call-1","toolName":"Bash","taskKind":"bash","cancellable":false,"command":"sleep 9","description":"sleeper","status":"cancelled","pid":43,"startedAt":"1970-01-01T00:00:02.000Z","completedAt":"1970-01-01T00:00:05.000Z","outputPath":"/out/stdout.log","stdoutPersistedOutputPath":"/out/stdout.log","outputBytes":3,"outputTail":"","stderrBytes":3,"stderrTail":"err","stdoutBytes":0,"stdoutTail":"","terminalId":"term-1"}"#,
            ),
            (
                "result artifact false",
                "task-3",
                None,
                Some(
                    r#"{"taskId":"task-3","status":"failed","startedAt":"1970-01-01T00:00:02.000Z","stderrPersistedOutputPath":"/out/stderr.log","result":{"status":"completed","exitCode":0,"stdout":{"text":"o","bytes":1,"truncated":false,"artifactTruncated":true},"stderr":{"text":"","bytes":0,"truncated":false,"artifactTruncated":false},"durationMs":5,"timedOut":false,"cancelled":false,"startedAt":"1970-01-01T00:00:02.000Z","completedAt":"1970-01-01T00:00:02.005Z","pid":43}}"#,
                ),
                overrides(None, None, None, None),
                r#"{"taskId":"task-3","taskKind":"bash","cancellable":false,"status":"failed","pid":43,"startedAt":"1970-01-01T00:00:02.000Z","outputPath":"/out/stderr.log","stderrPersistedOutputPath":"/out/stderr.log","outputBytes":1,"outputTruncated":true,"outputTail":"o","stderrBytes":0,"stdoutBytes":1,"stdoutTail":"o","terminalId":"task-3"}"#,
            ),
            (
                "result not truncated",
                "task-4",
                None,
                Some(
                    r#"{"taskId":"task-4","status":"completed","startedAt":"1970-01-01T00:00:02.000Z","result":{"status":"completed","exitCode":0,"stdout":{"text":"o","bytes":1,"truncated":false},"stderr":{"text":"e","bytes":1,"truncated":false,"artifactTruncated":false},"durationMs":5,"timedOut":false,"cancelled":false,"startedAt":"1970-01-01T00:00:02.000Z","completedAt":"1970-01-01T00:00:02.005Z","pid":43}}"#,
                ),
                overrides(None, None, None, None),
                r#"{"taskId":"task-4","taskKind":"bash","cancellable":false,"status":"completed","pid":43,"startedAt":"1970-01-01T00:00:02.000Z","outputBytes":2,"outputTruncated":false,"outputTail":"o","stderrBytes":1,"stderrTail":"e","stdoutBytes":1,"stdoutTail":"o","terminalId":"task-4"}"#,
            ),
        ];
        for (name, task_id, existing, snapshot, overrides, expected) in cases {
            let existing: Option<BackgroundTaskInfo> =
                existing.map(|json| serde_json::from_str(json).expect("probe input parses"));
            let snapshot: Option<BackgroundExecutionSnapshot> =
                snapshot.map(|json| serde_json::from_str(json).expect("probe input parses"));
            let payload = build_background_task_payload(
                task_id,
                existing.as_ref(),
                snapshot.as_ref(),
                overrides,
            );
            assert_eq!(
                serde_json::to_string(&payload).expect("serializes"),
                expected,
                "{name}"
            );
        }
    }
}

/// Tests over the runtime; values pinned by `lanes/t5/runtime_tests_probe.ts` (2026-12-08,
/// row `background.has_running_background_tasks`).
#[cfg(test)]
mod runtime_tests {
    use super::*;
    use crate::runtime::agent_runtime::test_support::test_runtime;
    use crate::runtime::types::AgentRuntimeConfig;

    #[test]
    fn a_new_runtime_has_no_running_background_task() {
        let runtime = test_runtime(AgentRuntimeConfig::default());
        assert!(!has_running_background_tasks(&runtime));
    }
}
