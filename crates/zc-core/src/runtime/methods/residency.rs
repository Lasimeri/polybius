//! Port of `apps/zcode-cli/packages/core/src/runtime/methods/residency.ts` (31 lines): the
//! runtime-owned work that keeps a session resident.
//!
//! Every function compiles (ninth run). `get_off_peak_execution` (off_peak/runtime.rs) answers
//! `None`: off-peak keeps its types and no behaviour (PORTING.md section 7). Tests WAIT ON
//! `AgentRuntime::new` (every function takes a runtime).
//!
//! Mapping (lanes/t5/STATUS.md section 2): `trackResidencyBlockingWork<T>(work: Promise<T>)`
//! has two forms. A caller that awaits the work in place passes it as a closure
//! ([`track_residency_blocking_work`], the method of the trait); a caller that stores the
//! promise (`mcpStartupPromise`) uses [`track_residency_blocking_work_detached`], which counts
//! the work in the caller's synchronous slice (as the original requires), runs it on a named
//! thread of `zc_rt::registry` and returns the stored `SharedPromise`. The count is released in
//! both forms after the work settles (`finally`), never below zero. `prefetch.settled` is the
//! prefetch's shared flag, read with acquire ordering.

use std::sync::atomic::Ordering;

use crate::runtime::agent_runtime::AgentRuntime;
use crate::runtime::methods::background::has_running_background_tasks;
use crate::runtime::methods::runtime_command_queue::has_active_or_queued_turn_work;
use crate::runtime::off_peak::runtime::get_off_peak_execution;
use crate::runtime::types::{RuntimeError, SharedPromise};

fn release(runtime: &AgentRuntime) {
    let mut internal = runtime.lock();
    internal.residency_blocking_work_count = (internal.residency_blocking_work_count - 1).max(0);
}

/// Registers runtime-owned work that outlives the current synchronous call stack.
///
/// The session residency pool used to watch only the active turn and the task registry;
/// detached promises such as the title, the MCP startup or a ledger write are in neither, and
/// could be closed as idle while they still read and write the runtime. The count must rise in
/// the same synchronous slice the work starts in and is released only in `finally`.
pub fn track_residency_blocking_work<T>(
    runtime: &AgentRuntime,
    work: impl FnOnce() -> Result<T, RuntimeError>,
) -> Result<T, RuntimeError> {
    runtime.lock().residency_blocking_work_count += 1;
    let result = work();
    release(runtime);
    result
}

/// The stored-promise form of [`track_residency_blocking_work`]: counted now, run on the named
/// thread `name`, released and then settled when it ends (the count drops before a waiter sees
/// the value, as `finally` runs before the outer promise settles).
pub fn track_residency_blocking_work_detached<T: Clone + Send + 'static>(
    runtime: &AgentRuntime,
    name: &str,
    work: impl FnOnce() -> T + Send + 'static,
) -> SharedPromise<T> {
    runtime.lock().residency_blocking_work_count += 1;
    let promise = SharedPromise::new();
    let settled = promise.clone();
    let weak = runtime.weak();
    drop(zc_rt::registry::spawn(name, move || {
        let value = work();
        if let Some(runtime) = weak.upgrade() {
            release(&runtime);
        }
        settled.resolve(value);
    }));
    promise
}

/// The one item the session residency pool reads; a new sidecar no longer changes the guess
/// list of bootstrap.
pub fn has_residency_blocking_work(runtime: &AgentRuntime) -> bool {
    if get_off_peak_execution(runtime).is_some_and(|execution| !execution.lifecycle.terminal()) {
        return true;
    }
    if has_active_or_queued_turn_work(runtime) || has_running_background_tasks(runtime) {
        return true;
    }
    let internal = runtime.lock();
    internal.residency_blocking_work_count > 0
        || internal
            .memory_extraction_scheduler
            .as_ref()
            .is_some_and(|scheduler| scheduler.has_pending_work())
        || internal
            .memory_recall_prefetch
            .as_ref()
            .is_some_and(|prefetch| !prefetch.settled.load(Ordering::Acquire))
}

/// Tests over the runtime; values pinned by `lanes/t5/runtime_tests_probe.ts` (2026-12-08,
/// rows `residency.*`). The original tracks a Promise; here the closure is the pending work,
/// so "during" is observed inside it.
#[cfg(test)]
mod runtime_tests {
    use super::*;
    use crate::runtime::agent_runtime::test_support::test_runtime;
    use crate::runtime::types::AgentRuntimeConfig;

    #[test]
    fn tracks_blocking_work_while_it_runs() {
        let runtime = test_runtime(AgentRuntimeConfig::default());
        assert!(!has_residency_blocking_work(&runtime));
        let value = track_residency_blocking_work(&runtime, || {
            assert!(has_residency_blocking_work(&runtime));
            assert_eq!(runtime.lock().residency_blocking_work_count, 1);
            Ok(7)
        })
        .unwrap();
        assert_eq!(value, 7);
        assert!(!has_residency_blocking_work(&runtime));
    }

    #[test]
    fn a_failed_work_is_released_and_its_error_passes() {
        let runtime = test_runtime(AgentRuntimeConfig::default());
        let error =
            track_residency_blocking_work::<i64>(&runtime, || Err(RuntimeError::new("boom")))
                .unwrap_err();
        assert_eq!(error.to_string(), "boom");
        assert!(!has_residency_blocking_work(&runtime));
        assert_eq!(runtime.lock().residency_blocking_work_count, 0);
    }
}
