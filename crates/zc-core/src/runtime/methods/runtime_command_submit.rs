//! Port of `apps/zcode-cli/packages/core/src/runtime/methods/runtime-command-submit.ts` (75
//! lines): enqueue a command whose promise a caller's abort signal can cancel while it waits
//! in the queue.
//!
//! Differences from the TypeScript:
//! - The returned `Promise<Result>` is the `Deferred` of a `zc_rt::deferred()` pair; the
//!   command's `resolve` / `reject` are clones of its one `Resolver` (lanes/t5/STATUS.md
//!   section 2, rule 6). `settled` is the resolver's first-call-wins rule.
//! - `cleanup()` (removing the abort listener on settlement) cannot run at settlement, because
//!   a `Resolver` has no settlement callback: the listener lives as long as the abort token.
//!   After settlement it finds the command gone from the queue and marks its id cancel-pending;
//!   the id is never dequeued again (ids are unique), so no command is affected.

use std::sync::Arc;

use zc_rt::{CancelToken, Deferred, Resolver};

use crate::runtime::agent_runtime::AgentRuntime;
use crate::runtime::command_queue::RuntimeCommand;
use crate::runtime::helpers::turn_errors::create_turn_cancelled_error;
use crate::runtime::methods::runtime_command_queue::enqueue_runtime_command;
use crate::runtime::types::RuntimeError;

/// `createCommand`: builds the command around the one resolver.
pub type CreateCommand<T> = Box<dyn FnOnce(Resolver<Result<T, RuntimeError>>) -> RuntimeCommand>;

/// The `input` of `enqueueCancellableRuntimeCommand`.
pub struct EnqueueCancellableRuntimeCommandInput<T> {
    /// `abortSignal`.
    pub abort_signal: Option<CancelToken>,
    /// `createCommand({ reject, resolve })`: both handlers are the one resolver.
    pub create_command: CreateCommand<T>,
    /// `onCommandCancelled`.
    pub on_command_cancelled: Option<Arc<dyn Fn() + Send + Sync>>,
    /// `onCommandAccepted`: the synchronous point after the cancel check and before the drain.
    pub on_command_accepted: Option<Box<dyn FnOnce() -> Result<(), RuntimeError>>>,
}

/// `createTurnCancelledError(abortSignal.reason)` as the error a command rejects with.
fn turn_cancelled(abort_signal: &CancelToken) -> RuntimeError {
    let reason = abort_signal
        .reason()
        .map_or_else(|| RuntimeError::new(""), RuntimeError::Cancelled);
    RuntimeError::from(create_turn_cancelled_error(&reason))
}

/// `enqueueCancellableRuntimeCommand(runtime, input)`.
pub fn enqueue_cancellable_runtime_command<T: Send + 'static>(
    runtime: &AgentRuntime,
    input: EnqueueCancellableRuntimeCommandInput<T>,
) -> Deferred<Result<T, RuntimeError>> {
    let (resolver, deferred) = zc_rt::deferred();
    let abort_signal = input.abort_signal.clone();
    let command = (input.create_command)(resolver.clone());
    let command_id = command.id().clone();

    if let Some(abort_signal) = &abort_signal
        && abort_signal.is_cancelled()
    {
        if let Some(on_command_cancelled) = &input.on_command_cancelled {
            on_command_cancelled();
        }
        resolver.resolve(Err(turn_cancelled(abort_signal)));
        return deferred;
    }
    if let Some(abort_signal) = &abort_signal {
        let weak = runtime.weak();
        let signal = abort_signal.clone();
        let on_command_cancelled = input.on_command_cancelled.clone();
        let reject = resolver.clone();
        let guard = abort_signal.on_cancel(move |_| {
            let Some(runtime) = weak.upgrade() else {
                return;
            };
            let removed = runtime
                .lock()
                .runtime_command_queue
                .remove_by_id(&command_id);
            if removed.is_some() {
                if let Some(on_command_cancelled) = &on_command_cancelled {
                    on_command_cancelled();
                }
                reject.resolve(Err(turn_cancelled(&signal)));
                return;
            }
            // The cancel may hit the narrow window where the command was just dequeued and
            // has not started; the mark lets the executing side skip it.
            runtime
                .lock()
                .runtime_command_queue
                .mark_cancel_pending(&command_id);
        });
        // `{ once: true }` without `cleanup()`: the listener stays registered until the signal
        // fires or is dropped (header); dropping the guard would unregister it now.
        std::mem::forget(guard);
    }
    if let Some(on_command_accepted) = input.on_command_accepted
        && let Err(error) = on_command_accepted()
    {
        if let Some(on_command_cancelled) = &input.on_command_cancelled {
            on_command_cancelled();
        }
        resolver.resolve(Err(error));
        return deferred;
    }
    enqueue_runtime_command(runtime, command);
    deferred
}
