//! Port of `apps/zcode-cli/packages/core/src/tool/executor/background-task-registry.ts`: how the
//! executor's background tracking writes a tool call's background task into the runtime task
//! registry (register, status updates, the claim and release of its completion notification,
//! removal).
//!
//! Differences:
//! - The functions take the registry (`deps.runtimeTaskRegistry`) instead of the executor's
//!   dependencies, and the current wall time `now_ms` where the original calls `new Date()`.
//! - A snapshot is the execution port's [`BackgroundExecutionSnapshot`] (the Bash path). The
//!   other snapshot kinds of the original (a subagent's, a workflow's, a workflow run's) are not
//!   ported with it: their tools are not ported; their fields (`description`, `name`, `output`)
//!   are therefore never present here.
//! - NOT PORTED: `runtimeTaskResultText` (a workflow run's serialized product via
//!   `serializeWorkflowArtifact`, `executor/workflow_artifact.rs`, an unported file of another
//!   lane): no workflow run is tracked here, so the entry's `resultText` is left as it is.

use serde_json::Value;
use zc_contracts::interfaces::execution_port::BackgroundExecutionSnapshot;
use zc_contracts::interfaces::subagent_port::SubagentTaskStatus;
use zc_contracts::tools::amend_workflow::AMEND_WORKFLOW_TOOL_NAME;
use zc_contracts::tools::create_workflow::CREATE_WORKFLOW_TOOL_NAME;
use zc_contracts::tools::resume_workflow_run::RESUME_WORKFLOW_RUN_TOOL_NAME;

use super::background_task_output::background_task_output_metadata;
use crate::runtime_task::registry::{
    RuntimeTaskRegistry, RuntimeTaskSnapshot, RuntimeTaskType, is_terminal_runtime_task,
};
use crate::tool::types::ExecutableToolCall;

/// `isDynamicWorkflowRunDispatchToolName`: CreateWorkflow (a new run), AmendWorkflow and
/// ResumeWorkflowRun (the same run's lifecycle) share snapshots, waits, cancel, notification and
/// registry handling.
pub fn is_dynamic_workflow_run_dispatch_tool_name(name: &str) -> bool {
    name == CREATE_WORKFLOW_TOOL_NAME
        || name == AMEND_WORKFLOW_TOOL_NAME
        || name == RESUME_WORKFLOW_RUN_TOOL_NAME
}

/// `registerRuntimeBackgroundTask`: registers the background task of `tool_call`, or re-registers
/// an existing entry.
///
/// A re-armed workflow run (a dispatch name re-using its run id on a terminal entry) resets the
/// settlement fields (notified, completedAt, error, exitCode, resultText, pid, stopInitiator)
/// and keeps the identity fields; any other re-registration (a tracker mounted late on the same
/// lifecycle) keeps both, so that the same terminal state is not notified twice. A new life goes
/// through `register` (stamped with the active branch generation), everything else through
/// `update`.
pub fn register_runtime_background_task(
    registry: Option<&dyn RuntimeTaskRegistry>,
    tool_call: &ExecutableToolCall,
    task_id: &str,
    output: &Value,
    turn_id: Option<&str>,
    now_ms: i64,
) {
    let Some(task_type) = runtime_task_type_for_tool_call(tool_call) else {
        return;
    };
    let Some(registry) = registry else {
        return;
    };
    let existing = registry.get(task_id);
    let description = runtime_task_description(tool_call, Some(output), None)
        .unwrap_or_else(|| default_runtime_task_description(task_type).to_string());
    let output_file = background_task_output_metadata(Some(output), None).output_file;
    let rearm = is_dynamic_workflow_run_dispatch_tool_name(&tool_call.name);
    let new_life = rearm
        && existing
            .as_ref()
            .is_some_and(|task| is_terminal_runtime_task(task.status));
    let base = existing
        .clone()
        .unwrap_or_else(|| RuntimeTaskSnapshot::new(task_id, task_type, now_ms));
    let next = RuntimeTaskSnapshot {
        agent_id: existing
            .as_ref()
            .map_or_else(|| task_id.to_string(), |task| task.agent_id.clone()),
        agent_type: existing.as_ref().map_or_else(
            || task_type.as_str().to_string(),
            |task| task.agent_type.clone(),
        ),
        description: existing
            .as_ref()
            .map_or(description, |task| task.description.clone()),
        is_backgrounded: Some(true),
        output_file: output_file.or_else(|| base.output_file.clone()),
        parent_tool_call_id: base
            .parent_tool_call_id
            .clone()
            .or_else(|| Some(tool_call.id.clone())),
        started_at: existing.as_ref().map_or(now_ms, |task| task.started_at),
        status: SubagentTaskStatus::Running,
        task_id: task_id.to_string(),
        task_type: Some(task_type),
        type_: task_type,
        turn_id: base.turn_id.clone().or_else(|| turn_id.map(str::to_string)),
        // The settlement fields: reset only when a run is re-armed.
        notified: Some(if rearm {
            false
        } else {
            base.notified.unwrap_or(false)
        }),
        completed_at: if rearm { None } else { base.completed_at },
        error: if rearm { None } else { base.error.clone() },
        exit_code: if rearm { None } else { base.exit_code },
        result_text: if rearm {
            None
        } else {
            base.result_text.clone()
        },
        pid: if rearm { None } else { base.pid },
        // Who stopped the previous life has nothing to do with the new one.
        stop_initiator: if rearm { None } else { base.stop_initiator },
        ..base
    };
    if existing.is_some() && !new_life {
        registry.update(task_id, &mut |_| next.clone());
        return;
    }
    // A first registration or a new life: drop the inherited branch generation, `register`
    // stamps the active one.
    registry.register(RuntimeTaskSnapshot {
        branch_generation: None,
        ..next
    });
}

/// `updateRuntimeBackgroundTask`: a non-terminal entry takes the status and the facts of
/// `snapshot`; a terminal entry stays as it is.
pub fn update_runtime_background_task(
    registry: Option<&dyn RuntimeTaskRegistry>,
    tool_call: &ExecutableToolCall,
    task_id: &str,
    status: &str,
    snapshot: Option<&BackgroundExecutionSnapshot>,
    now_ms: i64,
) {
    let Some(task_type) = runtime_task_type_for_tool_call(tool_call) else {
        return;
    };
    let Some(registry) = registry else {
        return;
    };
    let snapshot_value = snapshot.and_then(|snapshot| serde_json::to_value(snapshot).ok());
    registry.update(task_id, &mut |current| {
        if is_terminal_runtime_task(current.status) {
            return current.clone();
        }
        RuntimeTaskSnapshot {
            completed_at: runtime_task_completed_at(status, snapshot, now_ms)
                .or(current.completed_at),
            description: runtime_task_description(tool_call, None, snapshot_value.as_ref())
                .unwrap_or_else(|| current.description.clone()),
            error: runtime_task_error(snapshot).or_else(|| current.error.clone()),
            exit_code: runtime_task_exit_code(snapshot).or(current.exit_code),
            is_backgrounded: Some(true),
            output_file: background_task_output_metadata(snapshot_value.as_ref(), None)
                .output_file
                .or_else(|| current.output_file.clone()),
            pid: snapshot.and_then(|snapshot| snapshot.pid).or(current.pid),
            status: normalize_runtime_task_status(status),
            task_type: Some(task_type),
            type_: task_type,
            ..current.clone()
        }
    });
}

/// `claimRuntimeBackgroundTaskNotification`: marks the entry notified; `false` when another
/// path (a TaskOutput read of the terminal state) claimed it first. No entry: `true`.
pub fn claim_runtime_background_task_notification(
    registry: Option<&dyn RuntimeTaskRegistry>,
    tool_call: &ExecutableToolCall,
    task_id: &str,
) -> bool {
    let Some(registry) = registry.filter(|_| runtime_task_type_for_tool_call(tool_call).is_some())
    else {
        return true;
    };
    let mut claimed = false;
    let task = registry.update(task_id, &mut |current| {
        if current.notified == Some(true) {
            return current.clone();
        }
        claimed = true;
        RuntimeTaskSnapshot {
            notified: Some(true),
            ..current.clone()
        }
    });
    task.is_none() || claimed
}

/// `releaseRuntimeBackgroundTaskNotification`: undoes a claim whose notification could not be
/// queued.
pub fn release_runtime_background_task_notification(
    registry: Option<&dyn RuntimeTaskRegistry>,
    tool_call: &ExecutableToolCall,
    task_id: &str,
) {
    let Some(registry) = registry.filter(|_| runtime_task_type_for_tool_call(tool_call).is_some())
    else {
        return;
    };
    registry.update(task_id, &mut |current| {
        if current.notified == Some(true) {
            RuntimeTaskSnapshot {
                notified: Some(false),
                ..current.clone()
            }
        } else {
            current.clone()
        }
    });
}

/// `removeRuntimeBackgroundTask`.
pub fn remove_runtime_background_task(
    registry: Option<&dyn RuntimeTaskRegistry>,
    tool_call: &ExecutableToolCall,
    task_id: &str,
) {
    if let Some(registry) =
        registry.filter(|_| runtime_task_type_for_tool_call(tool_call).is_some())
    {
        registry.remove(task_id);
    }
}

/// `runtimeTaskTypeForToolCall`: Bash, the legacy Workflow tool and the workflow run dispatch
/// names have a registry entry; other tools have none.
pub(crate) fn runtime_task_type_for_tool_call(
    tool_call: &ExecutableToolCall,
) -> Option<RuntimeTaskType> {
    match tool_call.name.as_str() {
        "Bash" => Some(RuntimeTaskType::LocalBash),
        "Workflow" => Some(RuntimeTaskType::LocalWorkflow),
        name if is_dynamic_workflow_run_dispatch_tool_name(name) => {
            Some(RuntimeTaskType::LocalDynamicWorkflow)
        }
        _ => None,
    }
}

fn default_runtime_task_description(task_type: RuntimeTaskType) -> &'static str {
    match task_type {
        RuntimeTaskType::LocalBash => "Bash background command",
        RuntimeTaskType::LocalWorkflow => "Workflow background task",
        RuntimeTaskType::LocalDynamicWorkflow => "Dynamic workflow run",
        RuntimeTaskType::LocalAgent => "Agent background task",
        RuntimeTaskType::MonitorMcp => "Monitor background task",
    }
}

/// `normalizeRuntimeTaskStatus`: the tracker's word as a registry status.
pub(crate) fn normalize_runtime_task_status(status: &str) -> SubagentTaskStatus {
    match status {
        "running" => SubagentTaskStatus::Running,
        "completed" => SubagentTaskStatus::Completed,
        "cancelled" | "timed_out" => SubagentTaskStatus::Killed,
        "lost" => SubagentTaskStatus::Lost,
        _ => SubagentTaskStatus::Failed,
    }
}

/// `runtimeTaskDescription`: the snapshot's description or name, the launch output's name, then
/// the input's description, command, name or script path.
fn runtime_task_description(
    tool_call: &ExecutableToolCall,
    output: Option<&Value>,
    snapshot: Option<&Value>,
) -> Option<String> {
    let text = |record: Option<&Value>, key: &str| {
        record
            .and_then(|record| record.get(key))
            .and_then(Value::as_str)
            .map(str::to_string)
    };
    let input = Some(&tool_call.input).filter(|input| input.is_object());
    text(snapshot, "description")
        .or_else(|| text(snapshot, "name"))
        .or_else(|| text(output, "name"))
        .or_else(|| text(input, "description"))
        .or_else(|| text(input, "command"))
        .or_else(|| text(input, "name"))
        .or_else(|| text(input, "scriptPath"))
}

fn runtime_task_completed_at(
    status: &str,
    snapshot: Option<&BackgroundExecutionSnapshot>,
    now_ms: i64,
) -> Option<i64> {
    if status == "running" {
        return None;
    }
    Some(
        snapshot
            .and_then(|snapshot| snapshot.completed_at)
            .unwrap_or(now_ms),
    )
}

fn runtime_task_error(snapshot: Option<&BackgroundExecutionSnapshot>) -> Option<String> {
    snapshot
        .and_then(|snapshot| snapshot.error.as_ref())
        .map(|error| error.message.clone())
}

fn runtime_task_exit_code(snapshot: Option<&BackgroundExecutionSnapshot>) -> Option<i64> {
    snapshot
        .and_then(|snapshot| snapshot.result.as_ref())
        .and_then(|result| result.exit_code)
}
