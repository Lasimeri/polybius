//! Port of `apps/zcode-cli/packages/core/src/runtime/methods/runtime-command-queue.ts` (497
//! lines): the runtime's side of the command queue (enqueue, the drain, the foreground
//! execution of one command, the foreground promotion lease).
//!
//! Differences from the TypeScript:
//! - `void this.drainRuntimeCommandQueue()` (a fire-and-forget promise) runs the drain on a
//!   named thread of `zc_rt::registry` that holds a `Weak` of the runtime (lanes/t5/STATUS.md
//!   section 2, rule 6); the drain's own `await this.drainRuntimeCommandQueue()` is a direct
//!   call on the draining thread.
//! - `beginForegroundExecution` stores the state in the runtime and returns a
//!   [`ForegroundExecution`] handle (its controller and id): the state holds the parent-abort
//!   disposer, which is a `Box<dyn FnMut>` and cannot be shared. `finishForegroundExecution`
//!   compares by `foregroundExecutionId` (a unique command id) where the original compares the
//!   object; when another execution replaced the state, the replaced state was dropped and its
//!   listener with it, which is what `disposeParentAbort` does.
//! - `controller.abort(new Error(reason))` is `CancelReason::Other(reason)`.
//! - `RuntimeCommandMode` has no wire accessor in `command_queue.rs`; `mode_wire` here gives
//!   the string the original logs.

use serde_json::json;
use zc_contracts::interfaces::session_store_port::{MessageVisibility, SyntheticUserMessageSource};
use zc_rt::clock::{Clock, SystemClock};
use zc_rt::{CancelReason, CancelToken};
use zc_shared::zcode_protocol_v4::workflow_row_meta::BackgroundResultSource;

use crate::runtime::command_queue::{
    RuntimeCommand, RuntimeCommandBase, RuntimeCommandMode, TaskNotificationRuntimeCommand,
};
use crate::runtime::deps::trace_log_context;
use crate::runtime::helpers::turn_errors::create_turn_cancelled_error;
use crate::runtime::methods::background_notifications::{
    persist_background_task_notification_batch, should_suppress_task_notification_runtime_command,
};
use crate::runtime::methods::control_only_turn::run_control_only_turn_command;
use crate::runtime::methods::dynamic_workflow_blocked_reminder::note_workflow_reminder_command_started;
use crate::runtime::methods::runtime_command_generation::is_stale_branch_runtime_command;
use crate::runtime::methods::steering::release_turn_start;
use crate::runtime::methods::subagent_messages::on_runtime::persist_subagent_message_command;
use crate::runtime::methods::target::execute_target_continuation_command;
use crate::runtime::methods::target_continuation_loop::{
    RunActiveTargetContinuationLoopOptions, run_active_target_continuation_loop,
};
use crate::runtime::methods::turn::execute_turn_command;
use crate::runtime::off_peak::runtime::refresh_off_peak_work;
use crate::runtime::types::{
    ActiveForegroundExecutionState, ActiveTargetLoopTrigger, ContinueActiveTargetLoopOptions,
    ExecuteTurnOptions, ExecuteTurnOptionsBase, RuntimeError, TurnResult,
};

use crate::runtime::agent_runtime::AgentRuntime;
use crate::runtime::internal_methods::AcquireForegroundPromotionLeaseOptions;
use crate::runtime::types::{
    AcquireForegroundPromotionLeaseResult, ForegroundPromotionLeaseMode,
    ForegroundPromotionLeaseState, StopActiveForegroundExecutionOptions,
    StopActiveForegroundExecutionResult,
};

/// `enqueueRuntimeCommand(command)`.
pub fn enqueue_runtime_command(runtime: &AgentRuntime, mut command: RuntimeCommand) {
    let source_task_id = match &command {
        RuntimeCommand::TaskNotification(command) => command.task_id.clone(),
        RuntimeCommand::SubagentMessage(command) => Some(command.agent_id.clone()),
        _ => None,
    };
    {
        let mut internal = runtime.lock();
        let task = source_task_id
            .as_deref()
            .filter(|id| !id.is_empty())
            .and_then(|id| internal.runtime_task_registry.get(id));
        // A task card's cancel seals the late notifications of that execution; the chat Stop
        // does not set this mark and keeps the original wake-up behaviour.
        if task
            .as_ref()
            .is_some_and(|task| task.off_peak_cancelled == Some(true))
        {
            return;
        }
        let off_peak_execution_id = task
            .and_then(|task| task.off_peak_execution_id)
            .filter(|id| !id.is_empty());
        if let Some(off_peak_execution_id) = off_peak_execution_id {
            command_base_mut(&mut command).off_peak_execution_id = Some(off_peak_execution_id);
        }
        internal.runtime_command_queue.enqueue(command.clone());
        if let RuntimeCommand::TaskNotification(notification) = &command {
            let logger = internal.logger.clone();
            let queue_size = internal.runtime_command_queue.size();
            drop(internal);
            if let Some(logger) = logger {
                logger.info(
                    "Background task notification enqueued into runtime command queue",
                    Some(&trace_log_context(
                        &notification.base.trace_context,
                        json!({
                            "commandId": notification.base.id,
                            "event": "background_task.notification.runtime_enqueued",
                            "module": "core.runtime",
                            "queueSize": queue_size,
                        }),
                    )),
                );
            }
        }
    }
    spawn_drain_runtime_command_queue(runtime);
}

/// `void this.drainRuntimeCommandQueue()`: the drain on its own named thread.
fn spawn_drain_runtime_command_queue(runtime: &AgentRuntime) {
    let weak = runtime.weak();
    drop(zc_rt::registry::spawn("runtime-command-drain", move || {
        if let Some(runtime) = weak.upgrade() {
            // A rejected drain is an unhandled rejection in the original: nobody awaits it.
            drop(drain_runtime_command_queue(&runtime));
        }
    }));
}

/// The wire value of a `RuntimeCommandMode` (the string the original logs).
fn mode_wire(mode: RuntimeCommandMode) -> &'static str {
    match mode {
        RuntimeCommandMode::Prompt => "prompt",
        RuntimeCommandMode::TargetContinuation => "target-continuation",
        RuntimeCommandMode::TargetContinuationLoop => "target-continuation-loop",
        RuntimeCommandMode::TaskNotification => "task-notification",
        RuntimeCommandMode::SubagentMessage => "subagent-message",
        RuntimeCommandMode::ControlOnlyTurn => "control-only-turn",
    }
}

/// The mutable base fields of any command (`{ ...command, offPeakExecutionId }`).
fn command_base_mut(command: &mut RuntimeCommand) -> &mut RuntimeCommandBase {
    match command {
        RuntimeCommand::Prompt(command) => &mut command.base,
        RuntimeCommand::TargetContinuation(command) => &mut command.base,
        RuntimeCommand::TargetContinuationLoop(command) => &mut command.base,
        RuntimeCommand::TaskNotification(command) => &mut command.base,
        RuntimeCommand::SubagentMessage(command) => &mut command.base,
        RuntimeCommand::ControlOnlyTurn(command) => &mut command.base,
    }
}

/// `drainRuntimeCommandQueue()`.
pub fn drain_runtime_command_queue(runtime: &AgentRuntime) -> Result<(), RuntimeError> {
    {
        let mut internal = runtime.lock();
        if internal.runtime_command_drain_active {
            return Ok(());
        }
        internal.runtime_command_drain_active = true;
    }
    let drained = (|| -> Result<(), RuntimeError> {
        // A batch of background notifications is merged into one model turn, so that not
        // every notification starts its own request.
        loop {
            let commands = dequeue_next_runnable_batch(runtime);
            let Some(first_command) = commands.first().cloned() else {
                break;
            };
            note_workflow_reminder_command_started(runtime, &first_command);
            if first_command.mode() == RuntimeCommandMode::TaskNotification {
                let notification_commands: Vec<TaskNotificationRuntimeCommand> = commands
                    .iter()
                    .filter_map(|command| match command {
                        RuntimeCommand::TaskNotification(command) => Some((**command).clone()),
                        _ => None,
                    })
                    .collect();
                if notification_commands.len() != commands.len() {
                    return Err(RuntimeError::new(
                        "Runtime command queue returned a mixed task-notification batch",
                    ));
                }
                run_task_notification_batch(runtime, &notification_commands);
                continue;
            }
            if commands.len() != 1 {
                return Err(RuntimeError::new(format!(
                    "Runtime command queue returned an unsupported {} batch",
                    mode_wire(first_command.mode())
                )));
            }
            run_runtime_command(runtime, first_command);
        }
        Ok(())
    })();
    runtime.lock().runtime_command_drain_active = false;
    refresh_off_peak_work(runtime);
    drained?;

    let pending_without_lease = {
        let internal = runtime.lock();
        internal.runtime_command_queue.has_pending()
            && internal.foreground_promotion_lease.is_none()
    };
    if pending_without_lease {
        return drain_runtime_command_queue(runtime);
    }
    // The idle edge: the queue is drained and no turn runs, waits or is reserved (a held
    // promotion lease or a reserved prompt not yet enqueued does not count: that turn comes
    // here again when it drains). The reminder clock of "a run still owes a decision"
    // starts here.
    if !has_active_or_queued_turn_work(runtime) {
        let clock = runtime.lock().workflow_blocked_reminder.clone();
        if let Some(clock) = clock {
            clock.session_idle();
        }
    }
    Ok(())
}

/// `dequeueNextRunnableBatch()`.
fn dequeue_next_runnable_batch(runtime: &AgentRuntime) -> Vec<RuntimeCommand> {
    let mut internal = runtime.lock();
    let Some(lease) = internal.foreground_promotion_lease.clone() else {
        return internal.runtime_command_queue.dequeue_next_batch();
    };

    let promoted_command_id = internal
        .runtime_command_queue
        .snapshot()
        .into_iter()
        .find(|command| runtime_command_input_id(command) == Some(lease.promoted_input_id.as_str()))
        .map(|command| command.id().clone());
    let Some(promoted_command_id) = promoted_command_id else {
        return Vec::new();
    };
    let Some(removed_promoted_command) = internal
        .runtime_command_queue
        .remove_by_id(&promoted_command_id)
    else {
        return Vec::new();
    };

    // sendQueuedNow used to have no Core scheduling ownership between Stop A and the enqueue
    // of the promoted command, and notification B was dequeued first. The dequeue of the
    // matching command and the consumption of the lease must be one synchronous step.
    internal.foreground_promotion_lease = None;
    vec![removed_promoted_command]
}

/// `runtimeCommandInputId(command)`.
fn runtime_command_input_id(command: &RuntimeCommand) -> Option<&str> {
    match command {
        RuntimeCommand::Prompt(command) => command
            .options
            .as_ref()
            .and_then(|options| options.base.input_id.as_deref()),
        RuntimeCommand::TargetContinuation(command) => command.options.input_id.as_deref(),
        RuntimeCommand::TargetContinuationLoop(command) => command.options.base.input_id.as_deref(),
        _ => None,
    }
}

/// `hasActiveOrQueuedTurnWork()`.
pub fn has_active_or_queued_turn_work(runtime: &AgentRuntime) -> bool {
    let internal = runtime.lock();
    internal.foreground_promotion_lease.is_some()
        || internal.active_foreground_execution.is_some()
        || internal.runtime_command_drain_active
        || internal.runtime_command_queue.has_pending()
        || internal.active_turn.is_some()
        || internal.active_turn_start_reservation.is_some()
}

/// `acquireForegroundPromotionLease(options)`.
pub fn acquire_foreground_promotion_lease(
    runtime: &AgentRuntime,
    options: AcquireForegroundPromotionLeaseOptions,
) -> AcquireForegroundPromotionLeaseResult {
    let mut internal = runtime.lock();
    if let Some(existing) = &internal.foreground_promotion_lease {
        return if existing.lease_id == options.lease_id {
            AcquireForegroundPromotionLeaseResult::Acquired {
                lease_id: existing.lease_id.clone(),
            }
        } else {
            AcquireForegroundPromotionLeaseResult::Conflict {
                lease_id: existing.lease_id.clone(),
            }
        };
    }
    if options.mode == ForegroundPromotionLeaseMode::IdleOnly
        && (internal.active_foreground_execution.is_some()
            || internal.runtime_command_drain_active
            || internal.runtime_command_queue.has_pending()
            || internal.active_turn.is_some()
            || internal.active_turn_start_reservation.is_some())
    {
        return AcquireForegroundPromotionLeaseResult::Busy;
    }
    internal.foreground_promotion_lease = Some(ForegroundPromotionLeaseState {
        lease_id: options.lease_id.clone(),
        promoted_input_id: options.promoted_input_id,
    });
    AcquireForegroundPromotionLeaseResult::Acquired {
        lease_id: options.lease_id,
    }
}

/// `releaseForegroundPromotionLease(leaseId)`.
pub fn release_foreground_promotion_lease(runtime: &AgentRuntime, lease_id: &str) -> bool {
    {
        let mut internal = runtime.lock();
        if internal
            .foreground_promotion_lease
            .as_ref()
            .map(|lease| lease.lease_id.as_str())
            != Some(lease_id)
        {
            return false;
        }
        internal.foreground_promotion_lease = None;
    }
    // When the start failed, B may already wait behind the lease; the release must resume the
    // drain itself and not wait for the next enqueue.
    spawn_drain_runtime_command_queue(runtime);
    true
}

/// `runPostCommandActiveTargetLoop(command, abortSignal)`.
fn run_post_command_active_target_loop(
    runtime: &AgentRuntime,
    command: &RuntimeCommand,
    abort_signal: &CancelToken,
) -> Result<Option<Option<TurnResult>>, RuntimeError> {
    if let RuntimeCommand::Prompt(prompt) = command
        && prompt
            .options
            .as_ref()
            .and_then(|options| options.base.continue_active_target_after_turn)
            == Some(true)
    {
        let options = prompt
            .options
            .as_ref()
            .expect("checked above: options is present");
        return run_active_target_continuation_loop(
            runtime,
            RunActiveTargetContinuationLoopOptions {
                base: ContinueActiveTargetLoopOptions {
                    abort_signal: Some(abort_signal.clone()),
                    input_id: options.base.input_id.clone(),
                    intent: None,
                    trace_context: Some(
                        options
                            .base
                            .trace_context
                            .clone()
                            .unwrap_or_else(|| prompt.base.trace_context.clone()),
                    ),
                    trigger: ActiveTargetLoopTrigger::UserPrompt,
                    verify_before_first_continue: Some(true),
                },
                yield_before_first_continue: None,
            },
        )
        .map(Some);
    }
    if let RuntimeCommand::TaskNotification(notification) = command {
        let result = run_active_target_continuation_loop(
            runtime,
            RunActiveTargetContinuationLoopOptions {
                base: ContinueActiveTargetLoopOptions {
                    abort_signal: Some(abort_signal.clone()),
                    input_id: None,
                    intent: None,
                    trace_context: Some(notification.base.trace_context.clone()),
                    trigger: ActiveTargetLoopTrigger::TaskNotification,
                    verify_before_first_continue: Some(true),
                },
                yield_before_first_continue: None,
            },
        );
        match result {
            Ok(result) => return Ok(Some(result)),
            Err(error) => {
                let logger = runtime.lock().logger.clone();
                if let Some(logger) = logger {
                    logger.warn(
                        "Post-command goal continuation failed",
                        Some(&trace_log_context(
                            &notification.base.trace_context,
                            json!({
                                "errorMessage": error.message(),
                                "event": "target.continuation.after_command_failed",
                                "module": "core.runtime",
                            }),
                        )),
                    );
                }
            }
        }
    }
    Ok(None)
}

/// `runRuntimeCommand(command)`.
fn run_runtime_command(runtime: &AgentRuntime, command: RuntimeCommand) {
    if let RuntimeCommand::TaskNotification(notification) = &command {
        run_task_notification_batch(runtime, &[(**notification).clone()]);
        return;
    }
    if is_stale_branch_runtime_command(runtime, &command) {
        return;
    }
    let foreground_execution = begin_foreground_execution(runtime, &command);
    let result = (|| -> Result<(), RuntimeError> {
        match &command {
            RuntimeCommand::Prompt(prompt) => {
                if runtime
                    .lock()
                    .runtime_command_queue
                    .consume_cancel_pending(&prompt.base.id)
                {
                    if let Some(start_reservation) = &prompt.start_reservation {
                        release_turn_start(runtime, &start_reservation.turn_id);
                    }
                    prompt.reject.resolve(Err(cancelled_error(
                        prompt
                            .options
                            .as_ref()
                            .and_then(|options| options.base.abort_signal.as_ref()),
                    )));
                    return Ok(());
                }
                let mut options = prompt.options.clone().unwrap_or_default();
                options.base.abort_signal = Some(foreground_execution.controller.clone());
                let outcome = execute_turn_command(
                    runtime,
                    &prompt.input,
                    prompt.attachments.clone(),
                    Some(options),
                    prompt.start_reservation.clone(),
                )
                .and_then(|result| {
                    let continuation_result = run_post_command_active_target_loop(
                        runtime,
                        &command,
                        &foreground_execution.controller,
                    )?;
                    Ok(match continuation_result {
                        Some(Some(continuation)) => continuation,
                        _ => result,
                    })
                });
                runtime
                    .lock()
                    .runtime_command_queue
                    .clear_cancel_pending(&prompt.base.id);
                prompt.resolve.resolve(Ok(outcome?));
                Ok(())
            }
            RuntimeCommand::TargetContinuation(continuation) => {
                if runtime
                    .lock()
                    .runtime_command_queue
                    .consume_cancel_pending(&continuation.base.id)
                {
                    continuation.reject.resolve(Err(cancelled_error(
                        continuation.options.abort_signal.as_ref(),
                    )));
                    return Ok(());
                }
                let mut options = continuation.options.clone();
                options.abort_signal = Some(foreground_execution.controller.clone());
                let outcome = execute_target_continuation_command(runtime, options);
                runtime
                    .lock()
                    .runtime_command_queue
                    .clear_cancel_pending(&continuation.base.id);
                continuation.resolve.resolve(Ok(outcome?));
                Ok(())
            }
            RuntimeCommand::TargetContinuationLoop(continuation) => {
                if runtime
                    .lock()
                    .runtime_command_queue
                    .consume_cancel_pending(&continuation.base.id)
                {
                    continuation.reject.resolve(Err(cancelled_error(
                        continuation.options.base.abort_signal.as_ref(),
                    )));
                    return Ok(());
                }
                let mut base = continuation.options.base.clone();
                base.abort_signal = Some(foreground_execution.controller.clone());
                base.trace_context = Some(continuation.options.trace_context.clone());
                let outcome = run_active_target_continuation_loop(
                    runtime,
                    RunActiveTargetContinuationLoopOptions {
                        base,
                        yield_before_first_continue: Some(false),
                    },
                );
                runtime
                    .lock()
                    .runtime_command_queue
                    .clear_cancel_pending(&continuation.base.id);
                continuation.resolve.resolve(Ok(outcome?));
                Ok(())
            }
            RuntimeCommand::SubagentMessage(message) => {
                let (logger, queue_size) = {
                    let internal = runtime.lock();
                    (
                        internal.logger.clone(),
                        internal.runtime_command_queue.size(),
                    )
                };
                if let Some(logger) = &logger {
                    logger.debug(
                        "Subagent response command started",
                        Some(&trace_log_context(
                            &message.base.trace_context,
                            json!({
                                "agentId": message.agent_id,
                                "commandId": message.base.id,
                                "event": "subagent.response.command_started",
                                "messageLength": message.message_length,
                                "module": "core.runtime",
                                "queueSize": queue_size,
                                "responseId": message.response_id,
                                "summary": zc_json::utf16::slice(&message.summary, 0, 200),
                            }),
                        )),
                    );
                }
                let message_id = persist_subagent_message_command(runtime, message, false)?;
                execute_turn_command(
                    runtime,
                    &message.text,
                    None,
                    Some(ExecuteTurnOptions {
                        base: ExecuteTurnOptionsBase {
                            off_peak_execution_id: message.base.off_peak_execution_id.clone(),
                            abort_signal: Some(foreground_execution.controller.clone()),
                            input_source: Some(SyntheticUserMessageSource::SubagentMessage),
                            input_visibility: Some(MessageVisibility::ModelOnly),
                            recorded_input_message_id: Some(message_id.clone()),
                            skip_input_record: Some(true),
                            skip_user_prompt_submit_hooks: Some(true),
                            trace_context: Some(message.base.trace_context.clone()),
                            ..ExecuteTurnOptionsBase::default()
                        },
                        ..ExecuteTurnOptions::default()
                    }),
                    None,
                )?;
                let queue_size = runtime.lock().runtime_command_queue.size();
                if let Some(logger) = &logger {
                    logger.debug(
                        "Subagent response command completed",
                        Some(&trace_log_context(
                            &message.base.trace_context,
                            json!({
                                "agentId": message.agent_id,
                                "commandId": message.base.id,
                                "event": "subagent.response.command_completed",
                                "messageId": message_id,
                                "module": "core.runtime",
                                "queueSize": queue_size,
                                "responseId": message.response_id,
                            }),
                        )),
                    );
                }
                Ok(())
            }
            RuntimeCommand::ControlOnlyTurn(control) => {
                run_control_only_turn_command(runtime, control)
            }
            RuntimeCommand::TaskNotification(_) => Ok(()),
        }
    })();
    if let Err(error) = result {
        match &command {
            RuntimeCommand::Prompt(prompt) => prompt.reject.resolve(Err(error)),
            RuntimeCommand::TargetContinuation(continuation) => {
                continuation.reject.resolve(Err(error))
            }
            RuntimeCommand::TargetContinuationLoop(continuation) => {
                continuation.reject.resolve(Err(error))
            }
            _ => {
                let logger = runtime.lock().logger.clone();
                if let Some(logger) = logger {
                    logger.warn(
                        "Runtime command failed",
                        Some(&trace_log_context(
                            &command.base().trace_context,
                            json!({
                                "commandMode": mode_wire(command.mode()),
                                "errorMessage": error.message(),
                                "event": "runtime_command.failed",
                                "module": "core.runtime",
                            }),
                        )),
                    );
                }
            }
        }
    }
    finish_foreground_execution(runtime, &foreground_execution);
}

/// `createTurnCancelledError(abortSignal?.reason)` as the runtime error a command rejects with.
fn cancelled_error(abort_signal: Option<&CancelToken>) -> RuntimeError {
    let reason = abort_signal
        .and_then(CancelToken::reason)
        .map_or_else(|| RuntimeError::new(""), RuntimeError::Cancelled);
    RuntimeError::from(create_turn_cancelled_error(&reason))
}

/// `runTaskNotificationBatch(commands)`.
fn run_task_notification_batch(
    runtime: &AgentRuntime,
    commands: &[TaskNotificationRuntimeCommand],
) {
    let eligible_commands: Vec<TaskNotificationRuntimeCommand> = commands
        .iter()
        .filter(|command| {
            !is_stale_branch_runtime_command(
                runtime,
                &RuntimeCommand::TaskNotification(Box::new((*command).clone())),
            ) && !should_suppress_task_notification_runtime_command(runtime, command)
        })
        .cloned()
        .collect();
    let Some(first_command) = eligible_commands.first().cloned() else {
        return;
    };
    let first_runtime_command = RuntimeCommand::TaskNotification(Box::new(first_command.clone()));

    let foreground_execution = begin_foreground_execution(runtime, &first_runtime_command);
    let command_ids: Vec<String> = eligible_commands
        .iter()
        .map(|command| command.base.id.clone())
        .collect();
    let logger = runtime.lock().logger.clone();
    let result = (|| -> Result<(), RuntimeError> {
        let persisted =
            persist_background_task_notification_batch(runtime, &eligible_commands, false)?;
        if let Some(logger) = &logger {
            logger.info(
                "Background task notification batch started",
                Some(&trace_log_context(
                    &first_command.base.trace_context,
                    json!({
                        "batchSize": eligible_commands.len(),
                        "commandId": first_command.base.id,
                        "commandIds": command_ids,
                        "event": "background_task.notification.batch_started",
                        "messageId": persisted.message_id,
                        "module": "core.runtime",
                    }),
                )),
            );
        }
        execute_turn_command(
            runtime,
            &persisted.text,
            None,
            Some(ExecuteTurnOptions {
                base: ExecuteTurnOptionsBase {
                    off_peak_execution_id: first_command.base.off_peak_execution_id.clone(),
                    // A wake has no inputId and telemetry used to borrow the persisted msg_*,
                    // forking from a plain main turn. Every batch uses the same UUID v7 rule;
                    // the persisted message still uses recordedInputMessageId.
                    input_id: Some(zc_libs::ids::uuid_v7(SystemClock::new().wall_ms())),
                    abort_signal: Some(foreground_execution.controller.clone()),
                    // The display metadata of a batch keeps only the representative task; the
                    // composition must look at the whole batch, not only the first Bash task.
                    background_subagent_result_consumed: Some(eligible_commands.iter().any(
                        |command| {
                            command.origin_meta.as_ref().is_some_and(|meta| {
                                meta.background_source == BackgroundResultSource::Subagent
                            })
                        },
                    )),
                    // The same rule for workflows: a run's completion or question is in the batch.
                    workflow_result_consumed: Some(eligible_commands.iter().any(|command| {
                        command.origin_meta.as_ref().is_some_and(|meta| {
                            meta.background_source == BackgroundResultSource::Workflow
                        })
                    })),
                    background_source: persisted.background_source,
                    input_source: Some(SyntheticUserMessageSource::BackgroundTask),
                    input_visibility: Some(MessageVisibility::ModelOnly),
                    origin_meta: persisted.origin_meta.clone(),
                    recorded_input_message_id: Some(persisted.message_id.clone()),
                    skip_input_record: Some(true),
                    skip_user_prompt_submit_hooks: Some(true),
                    trace_context: Some(first_command.base.trace_context.clone()),
                    ..ExecuteTurnOptionsBase::default()
                },
                ..ExecuteTurnOptions::default()
            }),
            None,
        )?;
        run_post_command_active_target_loop(
            runtime,
            &first_runtime_command,
            &foreground_execution.controller,
        )?;
        if let Some(logger) = &logger {
            logger.info(
                "Background task notification batch completed",
                Some(&trace_log_context(
                    &first_command.base.trace_context,
                    json!({
                        "batchSize": eligible_commands.len(),
                        "commandId": first_command.base.id,
                        "commandIds": command_ids,
                        "event": "background_task.notification.batch_completed",
                        "messageId": persisted.message_id,
                        "module": "core.runtime",
                    }),
                )),
            );
        }
        Ok(())
    })();
    if let Err(error) = result
        && let Some(logger) = &logger
    {
        logger.warn(
            "Background task notification batch failed",
            Some(&trace_log_context(
                &first_command.base.trace_context,
                json!({
                    "batchSize": eligible_commands.len(),
                    "commandId": first_command.base.id,
                    "commandIds": command_ids,
                    "errorMessage": error.message(),
                    "event": "background_task.notification.batch_failed",
                    "module": "core.runtime",
                }),
            )),
        );
    }
    finish_foreground_execution(runtime, &foreground_execution);
}

/// The caller's handle of the `ActiveForegroundExecutionState` that
/// `begin_foreground_execution` stored in the runtime.
#[derive(Debug, Clone)]
pub(crate) struct ForegroundExecution {
    /// `controller`.
    pub(crate) controller: CancelToken,
    /// `foregroundExecutionId`.
    pub(crate) foreground_execution_id: String,
}

/// `beginForegroundExecution(command)`.
pub(crate) fn begin_foreground_execution(
    runtime: &AgentRuntime,
    command: &RuntimeCommand,
) -> ForegroundExecution {
    let controller = CancelToken::new();
    let parent_abort_signal = runtime_command_abort_signal(command).cloned();
    let mut parent_abort_guard = None;
    if let Some(parent) = &parent_abort_signal {
        if let Some(reason) = parent.reason() {
            controller.cancel(reason);
        } else {
            let child = controller.clone();
            parent_abort_guard = Some(parent.on_cancel(move |reason| {
                child.cancel(reason.clone());
            }));
        }
    }
    let foreground_execution_id = command.id().clone();
    let state = ActiveForegroundExecutionState {
        controller: controller.clone(),
        dispose_parent_abort: Box::new(move || {
            drop(parent_abort_guard.take());
        }),
        foreground_execution_id: foreground_execution_id.clone(),
        preserve_queue_auto_drain_on_cancel: false,
    };
    // The old Stop held only the outer controller of bootstrap, while the goal verifier and
    // continuation already reach past the plain turn lifecycle. The cancel domain must cover
    // the whole runtime command so that a stop between the two stages still hits the same
    // foreground execution.
    let replaced = runtime.lock().active_foreground_execution.replace(state);
    drop(replaced);
    ForegroundExecution {
        controller,
        foreground_execution_id,
    }
}

/// `finishForegroundExecution(state)`.
pub(crate) fn finish_foreground_execution(runtime: &AgentRuntime, state: &ForegroundExecution) {
    let finished = {
        let mut internal = runtime.lock();
        if internal
            .active_foreground_execution
            .as_ref()
            .is_some_and(|active| active.foreground_execution_id == state.foreground_execution_id)
        {
            internal.active_foreground_execution.take()
        } else {
            None
        }
    };
    if let Some(mut finished) = finished {
        (finished.dispose_parent_abort)();
    }
}

/// `runtimeCommandAbortSignal(command)`.
fn runtime_command_abort_signal(command: &RuntimeCommand) -> Option<&CancelToken> {
    match command {
        RuntimeCommand::Prompt(command) => command
            .options
            .as_ref()
            .and_then(|options| options.base.abort_signal.as_ref()),
        RuntimeCommand::TargetContinuation(command) => command.options.abort_signal.as_ref(),
        RuntimeCommand::TargetContinuationLoop(command) => {
            command.options.base.abort_signal.as_ref()
        }
        _ => None,
    }
}

/// `stopActiveForegroundExecution(options = {})`.
pub fn stop_active_foreground_execution(
    runtime: &AgentRuntime,
    options: Option<StopActiveForegroundExecutionOptions>,
) -> StopActiveForegroundExecutionResult {
    let options = options.unwrap_or_default();
    let (controller, foreground_execution_id) = {
        let mut internal = runtime.lock();
        let Some(active) = internal.active_foreground_execution.as_mut() else {
            return StopActiveForegroundExecutionResult::Idle;
        };
        if active.controller.is_cancelled() {
            return StopActiveForegroundExecutionResult::Idle;
        }
        if let Some(expected) = &options.expected_foreground_execution_id
            && *expected != active.foreground_execution_id
        {
            return StopActiveForegroundExecutionResult::Mismatch {
                active_foreground_execution_id: active.foreground_execution_id.clone(),
            };
        }
        // The internal preemption of sendQueuedNow used to share the cancel of a manual Stop,
        // and the turn's catch then turned queueAutoDrain off. The caller's intent is pinned
        // on the current foreground execution, so that a TurnComplete arriving after the
        // timeout still keeps the queue's authorisation.
        active.preserve_queue_auto_drain_on_cancel =
            options.preserve_queue_auto_drain_on_cancel == Some(true);
        (
            active.controller.clone(),
            active.foreground_execution_id.clone(),
        )
    };
    // The abort runs the listeners, so it runs with the lock released.
    controller.cancel(CancelReason::Other(
        options
            .reason
            .unwrap_or_else(|| "foreground execution stopped".to_owned()),
    ));
    StopActiveForegroundExecutionResult::Stopped {
        foreground_execution_id,
    }
}

/// `getActiveForegroundExecutionId()`.
pub fn get_active_foreground_execution_id(runtime: &AgentRuntime) -> Option<String> {
    runtime
        .lock()
        .active_foreground_execution
        .as_ref()
        .map(|active| active.foreground_execution_id.clone())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::runtime::command_queue::{
        PromptRuntimeCommand, RuntimeCommandBase, RuntimeCommandPriority,
        TargetContinuationLoopRuntimeCommand, TargetContinuationLoopRuntimeCommandOptions,
        TargetContinuationRuntimeCommand, TargetContinuationRuntimeCommandOptions,
        TaskNotificationRuntimeCommand, TaskNotificationSource,
    };
    use crate::runtime::types::{
        ActiveTargetLoopTrigger, ContinueActiveTargetLoopOptions, ExecuteTurnOptions,
        ExecuteTurnOptionsBase,
    };
    use zc_contracts::tracing::tracer::TraceContext;

    fn base(id: &str) -> RuntimeCommandBase {
        RuntimeCommandBase {
            off_peak_execution_id: None,
            created_at: 0,
            id: id.into(),
            priority: RuntimeCommandPriority::Next,
            trace_context: TraceContext::new("trace_t11"),
        }
    }

    fn prompt(id: &str, input_id: Option<&str>, signal: Option<CancelToken>) -> RuntimeCommand {
        let (resolver, _deferred) = zc_rt::deferred();
        RuntimeCommand::Prompt(Box::new(PromptRuntimeCommand {
            base: base(id),
            attachments: None,
            input: "hi".into(),
            options: Some(ExecuteTurnOptions {
                base: ExecuteTurnOptionsBase {
                    input_id: input_id.map(str::to_owned),
                    abort_signal: signal,
                    ..ExecuteTurnOptionsBase::default()
                },
                ..ExecuteTurnOptions::default()
            }),
            start_reservation: None,
            reject: resolver.clone(),
            resolve: resolver,
        }))
    }

    fn target(id: &str, input_id: Option<&str>) -> RuntimeCommand {
        let (resolver, _deferred) = zc_rt::deferred();
        RuntimeCommand::TargetContinuation(Box::new(TargetContinuationRuntimeCommand {
            base: base(id),
            options: TargetContinuationRuntimeCommandOptions {
                abort_signal: None,
                input_id: input_id.map(str::to_owned),
                intent: None,
                trace_context: TraceContext::new("trace_t11"),
                verify_before_continue: None,
            },
            reject: resolver.clone(),
            resolve: resolver,
        }))
    }

    fn target_loop(id: &str, input_id: Option<&str>) -> RuntimeCommand {
        let (resolver, _deferred) = zc_rt::deferred();
        RuntimeCommand::TargetContinuationLoop(Box::new(TargetContinuationLoopRuntimeCommand {
            base: base(id),
            options: TargetContinuationLoopRuntimeCommandOptions {
                base: ContinueActiveTargetLoopOptions {
                    abort_signal: None,
                    input_id: input_id.map(str::to_owned),
                    intent: None,
                    trace_context: None,
                    trigger: ActiveTargetLoopTrigger::Manual,
                    verify_before_first_continue: None,
                },
                trace_context: TraceContext::new("trace_t11"),
            },
            reject: resolver.clone(),
            resolve: resolver,
        }))
    }

    fn notification(id: &str) -> RuntimeCommand {
        RuntimeCommand::TaskNotification(Box::new(TaskNotificationRuntimeCommand {
            base: base(id),
            branch_generation: 0,
            source: TaskNotificationSource::BackgroundTask,
            origin_meta: None,
            task_id: Some("task_1".into()),
            text: "done".into(),
            tool_name: None,
        }))
    }

    /// `runtimeCommandInputId`: values printed by the original
    /// (`lanes/t11/queue_probe.ts`: `prompt in_1`, `prompt-none undefined`, `target in_2`,
    /// `loop in_3`, `task-notification undefined`).
    #[test]
    fn runtime_command_input_id_reads_the_three_option_modes() {
        assert_eq!(
            runtime_command_input_id(&prompt("c1", Some("in_1"), None)),
            Some("in_1")
        );
        assert_eq!(runtime_command_input_id(&prompt("c2", None, None)), None);
        assert_eq!(
            runtime_command_input_id(&target("c3", Some("in_2"))),
            Some("in_2")
        );
        assert_eq!(
            runtime_command_input_id(&target_loop("c4", Some("in_3"))),
            Some("in_3")
        );
        assert_eq!(runtime_command_input_id(&notification("c5")), None);
    }

    /// `runtimeCommandAbortSignal`: the prompt's signal is handed out; a notification has none
    /// (`lanes/t11/queue_probe.ts`: `prompt true`, `task-notification false`).
    #[test]
    fn runtime_command_abort_signal_reads_the_option_modes() {
        let signal = CancelToken::new();
        let command = prompt("c1", None, Some(signal.clone()));
        let found = runtime_command_abort_signal(&command).expect("the prompt carries a signal");
        signal.cancel(CancelReason::User);
        assert!(found.is_cancelled());
        assert!(runtime_command_abort_signal(&notification("c2")).is_none());
    }

    // Values printed by the original (`lanes/t11/queue_probe.ts`,
    // section `lease`): acquire idle-only on an idle runtime -> acquired L1; a second acquire
    // with L2 -> conflict L1; the same L1 -> acquired L1; stop with no execution -> idle.
    #[test]
    fn promotion_lease_and_stop_follow_the_original() {
        let runtime = crate::runtime::agent_runtime::test_support::test_runtime(Default::default());
        let acquire = |lease_id: &str| {
            acquire_foreground_promotion_lease(
                &runtime,
                AcquireForegroundPromotionLeaseOptions {
                    lease_id: lease_id.into(),
                    mode: ForegroundPromotionLeaseMode::IdleOnly,
                    promoted_input_id: "in_1".into(),
                },
            )
        };
        assert_eq!(
            acquire("L1"),
            AcquireForegroundPromotionLeaseResult::Acquired {
                lease_id: "L1".into()
            }
        );
        assert_eq!(
            acquire("L2"),
            AcquireForegroundPromotionLeaseResult::Conflict {
                lease_id: "L1".into()
            }
        );
        assert_eq!(
            acquire("L1"),
            AcquireForegroundPromotionLeaseResult::Acquired {
                lease_id: "L1".into()
            }
        );
        assert_eq!(
            stop_active_foreground_execution(&runtime, None),
            StopActiveForegroundExecutionResult::Idle
        );
    }
}
