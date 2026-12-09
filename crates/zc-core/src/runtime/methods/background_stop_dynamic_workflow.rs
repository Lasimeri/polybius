//! Port of `apps/zcode-cli/packages/core/src/runtime/methods/background-stop-dynamic-workflow.ts`
//! (73 lines): the background stop branch of a workflow run (`runtime.stopBackgroundTask`'s
//! `local_dynamic_workflow` dispatch).
//!
//! This is the end of the ONLY cancel path. Two entries meet in the same implementation:
//! 1. GUI: v4 `cancelBackgroundWork {workId}` -> `app.cancelBackgroundTask` ->
//!    `runtime.cancelBackgroundTask` -> `runtime.stopBackgroundTask` (lenient)
//! 2. model: the `TaskStop` tool -> `backgroundTaskControlPort.stopBackgroundTask`
//!    (runtime-tools.ts binds it to the same `runtime.stopBackgroundTask`, strict: true)
//!
//! They differ only in strict (strict makes an already ended task return not_running instead of
//! the lenient success); the dispatch and everything after this module is the same: there is no
//! second cancel semantics. A module of its own to limit the size of background.ts.
//!
//! Mapping (lanes/t5/STATUS.md section 2): `this` is `&AgentRuntime`; the port and the registry
//! are copied out under the lock, the port call runs with the lock released. A failed port call
//! (the original's rejected promise) is `Err`.

use zc_contracts::interfaces::dynamic_workflow_run_port::DynamicWorkflowRunCancelInitiator;

use crate::runtime::agent_runtime::AgentRuntime;
use crate::runtime::methods::background_stop_types::{
    RuntimeBackgroundStopFailureReason, RuntimeBackgroundStopInitiator,
    RuntimeBackgroundStopResult, RuntimeBackgroundStopStatus, TypedRuntimeBackgroundStopTarget,
};
use crate::runtime::types::RuntimeError;
use crate::runtime_task::registry::{RuntimeTaskStopInitiator, RuntimeTaskType};

/// Stops a workflow run: hands the taskId (= runId = workId, no identity map) to
/// `DynamicWorkflowRunPort.cancel`.
///
/// The port aborts the AbortController of its abort registry: it aborts the asks in flight,
/// kills the sandbox child process and lets the engine settle the run through
/// `stop(initiator)` as `stopped(user | model)` (NOT `errored`: the journal is the durable
/// record the app reads, the two states differ in meaning and in resume UX, and the harness
/// never encodes a failure as a stop).
///
/// Both degradations return a structured result instead of pretending success:
///   - the port is absent (a host that did not wire it) -> not supported;
///   - the port answers false for an unknown / settled run -> not_found.
pub fn stop_dynamic_workflow_background_task(
    runtime: &AgentRuntime,
    target: &TypedRuntimeBackgroundStopTarget,
    unsupported: fn(&TypedRuntimeBackgroundStopTarget) -> RuntimeBackgroundStopResult,
    initiator: Option<RuntimeBackgroundStopInitiator>,
) -> Result<RuntimeBackgroundStopResult, RuntimeError> {
    let (port, registry) = {
        let internal = runtime.lock();
        (
            internal.dynamic_workflow_run_port.clone(),
            internal.runtime_task_registry.clone(),
        )
    };
    let Some(port) = port else {
        return Ok(unsupported(target));
    };
    // Record "who stopped it" before the abort: the terminal notification is minted later,
    // when the waiter settles, and the registry entry is the only state shared between the
    // two. Written before the abort, or the settlement could read an empty value first.
    if let (Some(initiator), Some(_)) = (initiator, target.registry_task.as_ref()) {
        registry.update(&target.task_id, &mut |current| {
            let mut next = current.clone();
            next.stop_initiator = Some(initiator);
            next
        });
    }
    // The reason goes to the store with the cancel: the run settles as
    // `stopped(user|model)`, and the terminal notification and GetWorkflowRun read "who
    // stopped it" from the journal instead of relying only on the registry entry above. The
    // fact that the user stopped it by hand is also the bit the AmendWorkflow
    // no-confirmation rule reads: the user just said "stop", so a following amendment by
    // the model has to ask again.
    let port_initiator = initiator.map(|initiator| match initiator {
        RuntimeTaskStopInitiator::User => DynamicWorkflowRunCancelInitiator::User,
        RuntimeTaskStopInitiator::Model => DynamicWorkflowRunCancelInitiator::Model,
    });
    let cancelled = port.cancel(&target.task_id, port_initiator.as_ref())?;
    if !cancelled {
        return Ok(RuntimeBackgroundStopResult::Failed {
            reason: RuntimeBackgroundStopFailureReason::BackgroundTaskNotFound,
            status: Some(RuntimeBackgroundStopStatus::Lost),
            task_id: target.task_id.clone(),
            type_: Some(RuntimeTaskType::LocalDynamicWorkflow),
        });
    }
    Ok(RuntimeBackgroundStopResult::Ok {
        already_terminal: None,
        command: None,
        status: RuntimeBackgroundStopStatus::Cancelled,
        task_id: target.task_id.clone(),
        type_: RuntimeTaskType::LocalDynamicWorkflow,
    })
}
