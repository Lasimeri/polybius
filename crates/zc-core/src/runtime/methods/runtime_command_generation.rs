//! Port of `apps/zcode-cli/packages/core/src/runtime/methods/runtime-command-generation.ts`
//! (66 lines): the branch-generation checks that drop a rewound branch's commands and task
//! events.
//!
//! Differences from the TypeScript: the original's `this`/`runtime: AgentRuntimeInternal` is
//! `runtime: &AgentRuntime` (ruling on R-T5-15); the fields are read under one lock. The
//! command's `branchGeneration` is a `u64` in the command queue and an `i64` on the runtime:
//! the comparison widens both to `i128`, never truncates. A task snapshot without a branch
//! generation (`undefined` in the original) never equals the runtime's, as `===` there.

use serde_json::{Map, Value, json};
use zc_contracts::events::session_events::{SessionEvent, SessionEventType};

use crate::runtime::agent_runtime::AgentRuntime;
use crate::runtime::command_queue::RuntimeCommand;
use crate::runtime::deps::trace_log_context;

/// The command's `branchGeneration` for the three modes that carry one.
fn command_branch_generation(command: &RuntimeCommand) -> Option<u64> {
    match command {
        RuntimeCommand::TaskNotification(command) => Some(command.branch_generation),
        RuntimeCommand::SubagentMessage(command) => Some(command.branch_generation),
        RuntimeCommand::ControlOnlyTurn(command) => Some(command.branch_generation),
        RuntimeCommand::Prompt(_)
        | RuntimeCommand::TargetContinuation(_)
        | RuntimeCommand::TargetContinuationLoop(_) => None,
    }
}

/// `isStaleBranchRuntimeCommand(runtime, command)`.
pub fn is_stale_branch_runtime_command(runtime: &AgentRuntime, command: &RuntimeCommand) -> bool {
    let Some(command_generation) = command_branch_generation(command) else {
        return false;
    };
    let (current_generation, logger) = {
        let guard = runtime.lock();
        (guard.branch_generation, guard.logger.clone())
    };
    if i128::from(command_generation) == i128::from(current_generation) {
        return false;
    }
    // Rewind races background completion; even a queued command is checked again before
    // persistence and provider injection, and an old branch's result only leaves a log.
    if let Some(logger) = logger {
        let mode = match command {
            RuntimeCommand::TaskNotification(_) => "task-notification",
            RuntimeCommand::SubagentMessage(_) => "subagent-message",
            _ => "control-only-turn",
        };
        logger.debug(
            "Dropped queued stale-branch runtime command",
            Some(&trace_log_context(
                &command.base().trace_context,
                json!({
                    "branchGeneration": command_generation,
                    "commandId": command.id(),
                    "currentBranchGeneration": current_generation,
                    "event": "runtime.command.stale_branch_dropped",
                    "mode": mode,
                    "module": "core.runtime",
                }),
            )),
        );
    }
    true
}

/// `isStaleBranchRuntimeTaskEvent(runtime, event)`.
pub fn is_stale_branch_runtime_task_event(runtime: &AgentRuntime, event: &SessionEvent) -> bool {
    if event.type_ != SessionEventType::BackgroundTaskUpdated
        && event.type_ != SessionEventType::BackgroundTaskCompleted
        && event.type_ != SessionEventType::SubagentMessage
        && event.type_ != SessionEventType::SubagentStopped
    {
        return false;
    }
    let empty = Map::new();
    let payload = match &event.payload {
        Value::Object(map) => map,
        _ => &empty,
    };
    let task_id = match (payload.get("taskId"), payload.get("agentId")) {
        (Some(Value::String(task_id)), _) => Some(task_id.as_str()),
        (_, Some(Value::String(agent_id))) => Some(agent_id.as_str()),
        _ => None,
    };
    // `if (!taskId) return false`: the empty string is falsy too.
    let Some(task_id) = task_id.filter(|task_id| !task_id.is_empty()) else {
        return false;
    };
    let (registry, current_generation, logger) = {
        let guard = runtime.lock();
        (
            guard.runtime_task_registry.clone(),
            guard.branch_generation,
            guard.logger.clone(),
        )
    };
    let Some(task) = registry.get(task_id) else {
        return false;
    };
    if task.branch_generation == Some(current_generation) {
        return false;
    }
    if let Some(logger) = logger {
        let mut fields = Map::new();
        if let Some(branch_generation) = task.branch_generation {
            fields.insert("branchGeneration".to_string(), json!(branch_generation));
        }
        fields.insert(
            "currentBranchGeneration".to_string(),
            json!(current_generation),
        );
        fields.insert(
            "event".to_string(),
            json!("runtime.task_event.stale_branch_dropped"),
        );
        fields.insert("eventType".to_string(), json!(event.type_.as_str()));
        fields.insert("module".to_string(), json!("core.runtime"));
        fields.insert("taskId".to_string(), json!(task_id));
        let context = serde_json::from_value(Value::Object(fields)).ok();
        logger.debug("Dropped stale-branch runtime task event", context.as_ref());
    }
    true
}
