//! Port of `apps/zcode-cli/packages/core/src/runtime/off-peak/runtime.ts` (283 lines): the
//! runtime's off-peak execution controller.
//!
//! Off-peak execution is a Z.ai account feature (docs/PORTING.md section 7): types kept, no
//! behaviour. Kept: the [`OffPeakRuntimeExecution`] state (its readonly fields; `authority`,
//! the ticket authority, as plain data without `createBinding`, model_binding.rs) and every exported function with its signature, each
//! answering as the original does when no off-peak execution was ever started: the module
//! `WeakMap`s (`controllers`, `sinks`, `temporarySelections`) are filled only by
//! `configureOffPeakRuntime` with a sink, `markTemporaryRuntimeSelection` and
//! `prepareOffPeakTurn` for an off-peak turn, which in the port record nothing. So
//! `getOffPeakExecution` answers `None`, `selectionForPersistence` answers the selection it was
//! given, `controlOffPeakRuntime` answers `{ accepted: false }`, `prepareOffPeakTurn` passes the
//! options through with a release that does nothing, and the take-over and refresh functions
//! have nothing to act on. The class's methods (`refreshWork`, `cancel`, `replaceTicket`, the
//! registry subscription) are not ported.

use zc_shared::model_selection::ModelSelection;

use crate::runtime::off_peak::lifecycle::OffPeakLifecycle;

use crate::runtime::agent_runtime::AgentRuntime;
use crate::runtime::off_peak::lifecycle::OffPeakOutcome;
use crate::runtime::types::ExecuteTurnOptions;
use zc_shared::off_peak_execution::{OffPeakControlParams, OffPeakControlResult};

/// `configureOffPeakRuntime(runtime, sink?)`: the sink would receive lifecycle events, which the
/// port never produces.
pub fn configure_off_peak_runtime(runtime: &AgentRuntime) {
    let _ = runtime;
}

/// `getOffPeakExecution(runtime)`: always `None` (module text).
pub fn get_off_peak_execution(runtime: &AgentRuntime) -> Option<OffPeakRuntimeExecution> {
    let _ = runtime;
    None
}

/// `markTemporaryRuntimeSelection(runtime, ordinary)`: records nothing (module text).
pub fn mark_temporary_runtime_selection(runtime: &AgentRuntime, ordinary: Option<&ModelSelection>) {
    let _ = (runtime, ordinary);
}

/// `selectionForPersistence(runtime, selection?)`: without a temporary selection and without an
/// execution, the selection itself.
pub fn selection_for_persistence(
    runtime: &AgentRuntime,
    selection: Option<ModelSelection>,
) -> Option<ModelSelection> {
    let _ = runtime;
    selection
}

/// `acceptOffPeakUserTakeover(runtime)`: no execution to take over.
pub fn accept_off_peak_user_takeover(runtime: &AgentRuntime) {
    let _ = runtime;
}

/// `refreshOffPeakWork(runtime)`: no execution to refresh.
pub fn refresh_off_peak_work(runtime: &AgentRuntime) {
    let _ = runtime;
}

/// `controlOffPeakRuntime(runtime, input)`: without an execution, `{ accepted: false }`.
pub fn control_off_peak_runtime(
    runtime: &AgentRuntime,
    input: OffPeakControlParams,
) -> OffPeakControlResult {
    let _ = (runtime, input);
    OffPeakControlResult { accepted: false }
}

/// The result of `prepareOffPeakTurn`.
pub struct PreparedOffPeakTurn {
    /// `options`.
    pub options: Option<ExecuteTurnOptions>,
    /// `release(outcome)`.
    pub release: Box<dyn FnOnce(OffPeakOutcome) + Send>,
}

/// `prepareOffPeakTurn(runtime, original?)`: only links the context at the ordinary execution
/// entry; the model loop, notifications and tools are still scheduled by the ordinary executor.
/// Without off-peak behaviour the options pass through and the release does nothing.
pub fn prepare_off_peak_turn(
    runtime: &AgentRuntime,
    original: Option<ExecuteTurnOptions>,
) -> PreparedOffPeakTurn {
    let _ = runtime;
    PreparedOffPeakTurn {
        options: original,
        release: Box::new(|_outcome| {}),
    }
}

/// `OffPeakRuntimeExecution`: the readonly state of one off-peak execution (module text).
#[derive(Debug, Clone, PartialEq)]
pub struct OffPeakRuntimeExecution {
    /// `lifecycle`.
    pub lifecycle: OffPeakLifecycle,
    /// `ordinarySelection`.
    pub ordinary_selection: Option<ModelSelection>,
    /// `executionId`.
    pub execution_id: String,
    /// `offPeakTaskId`.
    pub off_peak_task_id: String,
    /// `selection`.
    pub selection: ModelSelection,
    /// `authority` (plain data, model_binding.rs module text).
    pub authority: crate::runtime::off_peak::model_binding::OffPeakTicketAuthority,
}
