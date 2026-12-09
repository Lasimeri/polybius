//! Port of `apps/zcode-cli/packages/core/src/runtime/methods/dynamic-workflow-blocked-reminder.ts`
//! (166 lines): the reminder "a run still owes a decision while the main agent idles", the
//! runtime's host side and wiring (docs/dynamic-workflow/transcript-and-notifications.md,
//! "Reminding an idle main agent").
//!
//! The rules (the idle clock, two reminders, who gives a new pair) live in the clock of
//! runtime-task/workflow-blocked-reminder.ts; this file does two things: (1) it wires the four
//! things the clock needs to the runtime: the live runs come from the task registry, the open
//! set from the port snapshot (`pendingQuestions` and the `waiting` `holes`, the same projection
//! GetWorkflowRun reads), idleness from the command queue, and delivery takes the existing
//! background notification entry (the same queue, ledger, branch fence and discard on close; no
//! new delivery path); (2) each wiring point keeps one line at the caller: the command start and
//! a run's open-set events have a function here; the queue draining (the idle edge) and a user
//! steer call the clock directly, in runtime-command-queue.ts and steering.ts.
//!
//! Unlike `run-stalled`: a stall is the run's own fact, found by the driver's clock and written
//! to the journal; "idle" here is a fact of the parent session that neither the run nor the
//! journal knows, so it is no run event and is not restored after a restart (the process gone,
//! a running run settles as interrupted, and resume makes every open decision appear again with
//! its own notification).
//!
//! Compiles (ninth run): `note_workflow_reminder_command_started` (the command queue's drain),
//! `note_workflow_reminder_run_event`; seventeenth run: `create_workflow_blocked_reminder` (the
//! constructor's callee) and the three helpers only it reaches, in `mod unverified`.
//!
//! Mapping (lanes/t5/STATUS.md section 2): the clock is built in the constructor and kept by the
//! runtime, so its closures hold the runtime's `Weak` (the original captures `runtime`); a
//! closure whose runtime is gone answers as an idle runtime with no runs. `readOpen` is a
//! blocking read of the port. `logger?.warn?.(...)` is the logger's `warn` (the Rust logger
//! always has it). The `Set` of event types is a slice searched in place.

use std::sync::Arc;

use zc_contracts::events::session_events::DynamicWorkflowRunProgressPayload;

use crate::runtime::agent_runtime::AgentRuntime;
use crate::runtime::command_queue::RuntimeCommand;
use crate::runtime_task::workflow_blocked_reminder::WorkflowBlockedReminderClock;

/// The four events that change a run's open set (the engine's `RunEvent.type`).
const OPEN_SET_EVENT_TYPES: [&str; 4] = [
    "escalation-raised",
    "escalation-resolved",
    "hole-reached",
    "hole-filled",
];

// `create_workflow_blocked_reminder` and the three helpers only it reaches (un-gated in the
// seventeenth run).
pub use unverified::create_workflow_blocked_reminder;

mod unverified {
    use std::sync::Weak;

    use zc_contracts::interfaces::dynamic_workflow_run_hole_port::DynamicWorkflowRunHoleState;
    use zc_contracts::interfaces::subagent_port::SubagentTaskStatus;
    use zc_json::value::json;
    use zc_rt::Clock;
    use zc_shared::zcode_protocol_v4::workflow_row_meta::{
        BackgroundResultOriginMeta, BackgroundResultSource as BackgroundSource, WorkflowBlockedMeta,
    };

    use super::*;
    use crate::runtime::methods::background_notifications::{
        BackgroundTaskNotificationInput, enqueue_background_task_notification,
    };
    use crate::runtime::methods::runtime_command_queue::has_active_or_queued_turn_work;
    use crate::runtime::types::RuntimeError;
    use crate::runtime_task::registry::RuntimeTaskType;
    use crate::runtime_task::workflow_blocked_reminder::{
        WorkflowBlockedReminder, WorkflowBlockedReminderHost, WorkflowBlockedReminderReadError,
        WorkflowOpenDecisions,
    };
    use crate::runtime_task::workflow_notification_copy::{
        FormatWorkflowBlockedNotificationInput, format_workflow_blocked_notification,
    };

    /// The type of a workflow run in the task registry (`"local_dynamic_workflow"`).
    const WORKFLOW_RUN_TASK_TYPE: RuntimeTaskType = RuntimeTaskType::LocalDynamicWorkflow;
    /// The registry's status word for "still running" (`"running"`).
    const RUNNING_TASK_STATUS: SubagentTaskStatus = SubagentTaskStatus::Running;

    /// Builds this runtime's reminder clock (called once in the constructor). `clock` gives the
    /// clock's defaults of `now` and `setTimer` (the original's host leaves both out).
    pub fn create_workflow_blocked_reminder(
        runtime: Weak<AgentRuntime>,
        clock: Arc<dyn Clock>,
    ) -> WorkflowBlockedReminderClock {
        let idle_runtime = runtime.clone();
        let runs_runtime = runtime.clone();
        let error_runtime = runtime.clone();
        let read_runtime = runtime.clone();
        let host = WorkflowBlockedReminderHost {
            is_idle: Box::new(move || {
                let Some(runtime) = idle_runtime.upgrade() else {
                    return true;
                };
                let shutting_down = runtime.lock().shutting_down;
                !shutting_down && !has_active_or_queued_turn_work(&runtime)
            }),
            live_run_ids: Box::new(move || {
                runs_runtime
                    .upgrade()
                    .map(|runtime| live_workflow_run_ids(&runtime))
                    .unwrap_or_default()
            }),
            on_read_error: Some(Box::new(
                move |run_id: &str, error: &(dyn std::error::Error + Send + Sync)| {
                    let Some(runtime) = error_runtime.upgrade() else {
                        return;
                    };
                    let logger = runtime.lock().logger.clone();
                    if let Some(logger) = logger {
                        logger.warn(
                            "Dynamic workflow blocked reminder: snapshot read failed",
                            Some(
                                &serde_json::from_value(json!({
                                    "errorMessage": error.to_string(),
                                    "event": "dynamic_workflow.blocked.snapshot_failed",
                                    "module": "core.runtime",
                                    "runId": run_id,
                                }))
                                .unwrap_or_default(),
                            ),
                        );
                    }
                },
            )),
            read_open: Box::new(move |run_id: &str| match read_runtime.upgrade() {
                Some(runtime) => read_open_decisions(&runtime, run_id)
                    .map_err(|error| Box::new(error) as WorkflowBlockedReminderReadError),
                None => Ok(None),
            }),
            remind: Box::new(move |reminder: WorkflowBlockedReminder| {
                if let Some(runtime) = runtime.upgrade() {
                    enqueue_blocked_reminder(&runtime, reminder);
                }
            }),
            now: None,
            set_timer: None,
        };
        WorkflowBlockedReminderClock::new(host, None, clock)
    }

    /// The workflow runs of this session still running. The registry is per runtime, so every
    /// run seen here was started by this session; a run on a branch removed by a rewind does
    /// not count: the entry's branch fence drops its notifications, and reminding it would only
    /// spend a count for nothing.
    fn live_workflow_run_ids(runtime: &AgentRuntime) -> Vec<String> {
        let (registry, branch_generation) = {
            let internal = runtime.lock();
            (
                internal.runtime_task_registry.clone(),
                internal.branch_generation,
            )
        };
        let mut live = Vec::new();
        for (_, task) in registry.all() {
            if task.type_ != WORKFLOW_RUN_TASK_TYPE || task.status != RUNNING_TASK_STATUS {
                continue;
            }
            if task.branch_generation.unwrap_or(branch_generation) != branch_generation {
                continue;
            }
            live.push(task.task_id.clone());
        }
        live
    }

    /// `readOpenDecisions(runtime, runId)`.
    fn read_open_decisions(
        runtime: &AgentRuntime,
        run_id: &str,
    ) -> Result<Option<WorkflowOpenDecisions>, RuntimeError> {
        let port = runtime.lock().dynamic_workflow_run_port.clone();
        let Some(port) = port else {
            return Ok(None);
        };
        let Some(snapshot) = port.get_task(run_id)? else {
            return Ok(None);
        };
        let questions = snapshot.pending_questions.clone().unwrap_or_default();
        let holes: Vec<_> = snapshot
            .holes
            .clone()
            .unwrap_or_default()
            .into_iter()
            .filter(|hole| hole.state == DynamicWorkflowRunHoleState::Waiting)
            .collect();
        if questions.len() + holes.len() == 0 {
            return Ok(None);
        }
        Ok(Some(WorkflowOpenDecisions {
            questions,
            holes,
            draft_path: snapshot.script_path.clone(),
        }))
    }

    /// `enqueueBlockedReminder(runtime, reminder)`.
    fn enqueue_blocked_reminder(runtime: &AgentRuntime, reminder: WorkflowBlockedReminder) {
        let WorkflowBlockedReminder {
            run_id,
            open,
            now,
            ordinal,
            total,
        } = reminder;
        let (registry, logger, root_trace_context) = {
            let internal = runtime.lock();
            (
                internal.runtime_task_registry.clone(),
                internal.logger.clone(),
                internal.root_trace_context.clone(),
            )
        };
        // The display name's fallback chain is the one of every other run notification: the
        // registry entry's description, then the run id.
        let run_label = registry
            .get(&run_id)
            .map(|task| task.description)
            .unwrap_or_else(|| run_id.clone());
        let since_ms = open
            .questions
            .iter()
            .map(|question| now - question.asked_at)
            .chain(
                open.holes
                    .iter()
                    .map(|hole| hole.since.map_or(0, |since| now - since)),
            )
            .fold(0, i64::max);
        // Kept in production too: each stalled run gets at most two in one idle stretch, and when
        // something goes wrong the log must show "it was reminded".
        if let Some(logger) = &logger {
            logger.info(
                "Dynamic workflow blocked reminder sent",
                Some(
                    &serde_json::from_value(json!({
                        "event": "dynamic_workflow.blocked.reminder_sent",
                        "holes": open.holes.len(),
                        "module": "core.runtime",
                        "ordinal": ordinal,
                        "questions": open.questions.len(),
                        "runId": run_id,
                        "sinceMs": since_ms,
                    }))
                    .unwrap_or_default(),
                ),
            );
        }
        let text = format_workflow_blocked_notification(FormatWorkflowBlockedNotificationInput {
            run_label: run_label.clone(),
            run_id: run_id.clone(),
            ordinal,
            total,
            now,
            questions: open.questions.clone(),
            holes: open.holes.clone(),
            draft_path: open.draft_path.clone(),
        });
        enqueue_background_task_notification(
            runtime,
            BackgroundTaskNotificationInput {
                origin_meta: Some(BackgroundResultOriginMeta {
                    background_source: BackgroundSource::Workflow,
                    title: run_label,
                    // workId is the runId: the same display anchor as the run's other
                    // notifications.
                    work_id: run_id.clone(),
                    // The payload carries only the counts and the longest wait: each decision's text
                    // is on its own notification row and is not repeated here. It takes its own key
                    // and not a kind of `workflowNotification`: that union is a closed set on the
                    // wire, and one more member would make a client that does not know it reject the
                    // whole frame (the contracts' WorkflowBlockedMeta says why).
                    workflow_blocked: Some(WorkflowBlockedMeta {
                        questions: open.questions.len() as u64,
                        holes: open.holes.len() as u64,
                        since_ms: since_ms as u64,
                    }),
                    workflow_notification: None,
                }),
                // The taskId lets the notification inherit the run's branchGeneration (the fencing
                // of late notifications).
                task_id: Some(run_id),
                text,
                tool_name: None,
                trace_context: root_trace_context,
            },
        );
    }
}

/// The command queue starts a command (or a batch of notifications): the clock stops. A
/// prompt with a synthetic source (reminder injections, goal continuation, ...) is not the
/// user speaking; a prompt without a source is the one the user typed, and it gives every
/// run a new pair of reminders.
pub fn note_workflow_reminder_command_started(runtime: &AgentRuntime, command: &RuntimeCommand) {
    let clock = runtime.lock().workflow_blocked_reminder.clone();
    let Some(clock) = clock else {
        return;
    };
    clock.session_busy();
    if let RuntimeCommand::Prompt(prompt) = command
        && prompt
            .options
            .as_ref()
            .is_none_or(|options| options.input_source.is_none())
    {
        clock.user_spoke();
    }
}

/// A run progress event: the four that change the open set give that run a new pair of
/// reminders; the others are ignored.
pub fn note_workflow_reminder_run_event(
    runtime: &AgentRuntime,
    payload: &DynamicWorkflowRunProgressPayload,
) {
    if !OPEN_SET_EVENT_TYPES.contains(&payload.event_type.as_str()) {
        return;
    }
    let clock: Option<Arc<WorkflowBlockedReminderClock>> =
        runtime.lock().workflow_blocked_reminder.clone();
    if let Some(clock) = clock {
        clock.open_set_changed(&payload.run_id);
    }
}
