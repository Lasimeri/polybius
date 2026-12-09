//! Port of `apps/zcode-cli/packages/core/src/runtime/methods/target-continuation-loop.ts` (86
//! lines): the goal continuation loop, enqueued as a runtime command or run in place by the
//! drain.
//!
//! Differences from the TypeScript:
//! - `RunActiveTargetContinuationLoopOptions extends ContinueActiveTargetLoopOptions` is a
//!   struct holding the base options in `base`.
//! - `continueActiveTargetLoop` awaits the command's promise with the caller's abort signal
//!   (or a token that never fires): a cancel in the queue rejects the promise itself, so the
//!   wait returns that rejection.

use crate::runtime::types::ContinueActiveTargetLoopOptions;

/// `RunActiveTargetContinuationLoopOptions`.
#[derive(Clone)]
pub struct RunActiveTargetContinuationLoopOptions {
    /// The `ContinueActiveTargetLoopOptions` part.
    pub base: ContinueActiveTargetLoopOptions,
    /// `yieldBeforeFirstContinue`.
    pub yield_before_first_continue: Option<bool>,
}

mod waiting {
    use zc_rt::CancelToken;

    use super::RunActiveTargetContinuationLoopOptions;
    use crate::runtime::agent_runtime::AgentRuntime;
    use crate::runtime::command_queue::{
        RuntimeCommand, RuntimeCommandBase, RuntimeCommandPriority,
        TargetContinuationLoopRuntimeCommand, TargetContinuationLoopRuntimeCommandOptions,
        TargetContinuationRuntimeCommandOptions, create_runtime_command_id,
    };
    use crate::runtime::methods::runtime_command_submit::{
        EnqueueCancellableRuntimeCommandInput, enqueue_cancellable_runtime_command,
    };
    use crate::runtime::methods::target::execute_target_continuation_command;
    use crate::runtime::types::{
        ActiveTargetLoopTrigger, ContinueActiveTargetLoopOptions, RuntimeError, TurnResult,
    };

    /// `continueActiveTargetLoop(options)`.
    pub fn continue_active_target_loop(
        runtime: &AgentRuntime,
        options: ContinueActiveTargetLoopOptions,
    ) -> Result<Option<TurnResult>, RuntimeError> {
        let trace_context = options
            .trace_context
            .clone()
            .unwrap_or_else(|| runtime.lock().root_trace_context.clone());
        let abort_signal = options.abort_signal.clone();
        let now = runtime.lock().now.clone();
        let created_at = now();
        let completion = enqueue_cancellable_runtime_command(
            runtime,
            EnqueueCancellableRuntimeCommandInput {
                abort_signal: abort_signal.clone(),
                create_command: Box::new(move |resolver| {
                    RuntimeCommand::TargetContinuationLoop(Box::new(
                        TargetContinuationLoopRuntimeCommand {
                            base: RuntimeCommandBase {
                                off_peak_execution_id: None,
                                created_at,
                                id: create_runtime_command_id(),
                                priority: RuntimeCommandPriority::Next,
                                trace_context: trace_context.clone(),
                            },
                            options: TargetContinuationLoopRuntimeCommandOptions {
                                base: ContinueActiveTargetLoopOptions {
                                    abort_signal: options.abort_signal,
                                    input_id: options.input_id,
                                    intent: options.intent,
                                    trace_context: None,
                                    trigger: options.trigger,
                                    verify_before_first_continue: options
                                        .verify_before_first_continue,
                                },
                                trace_context,
                            },
                            reject: resolver.clone(),
                            resolve: resolver,
                        },
                    ))
                }),
                on_command_cancelled: None,
                on_command_accepted: None,
            },
        );
        completion
            .wait(&abort_signal.unwrap_or_default())
            .map_err(RuntimeError::from)?
    }

    /// `runActiveTargetContinuationLoop(options)`.
    pub fn run_active_target_continuation_loop(
        runtime: &AgentRuntime,
        options: RunActiveTargetContinuationLoopOptions,
    ) -> Result<Option<TurnResult>, RuntimeError> {
        let base = options.base;
        let trace_context = base
            .trace_context
            .clone()
            .unwrap_or_else(|| runtime.lock().root_trace_context.clone());
        let mut verify_before_continue = base.verify_before_first_continue == Some(true);
        let mut last_result: Option<TurnResult> = None;
        let mut yield_to_pending_commands = options.yield_before_first_continue != Some(false);
        let mut continuation_intent = base.intent.clone();

        while !base
            .abort_signal
            .as_ref()
            .is_some_and(CancelToken::is_cancelled)
        {
            {
                let internal = runtime.lock();
                if yield_to_pending_commands && internal.runtime_command_queue.has_pending() {
                    return Ok(last_result);
                }

                if base.trigger == ActiveTargetLoopTrigger::TaskNotification
                    && verify_before_continue
                    && internal
                        .config
                        .target_completion_verification
                        .as_ref()
                        .and_then(|verification| verification.enabled)
                        == Some(false)
                {
                    return Ok(last_result);
                }
            }

            let result = execute_target_continuation_command(
                runtime,
                TargetContinuationRuntimeCommandOptions {
                    abort_signal: base.abort_signal.clone(),
                    input_id: base.input_id.clone(),
                    intent: continuation_intent.clone(),
                    trace_context: trace_context.clone(),
                    verify_before_continue: Some(verify_before_continue),
                },
            )?;
            let Some(result) = result else {
                return Ok(last_result);
            };

            last_result = Some(result);
            // The first continuation applies and persists this Submission; the later
            // automatic rounds read the new Session Selection, so they keep the previous
            // round, and a user Turn inserted in between may become the new authority.
            continuation_intent = None;
            verify_before_continue = true;
            yield_to_pending_commands = true;
        }

        Ok(last_result)
    }
}
pub use waiting::*;
