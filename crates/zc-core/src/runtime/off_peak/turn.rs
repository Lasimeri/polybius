//! Port of `apps/zcode-cli/packages/core/src/runtime/off-peak/turn.ts` (33 lines): the off-peak
//! hooks of the turn loop.
//!
//! Off-peak execution is a Z.ai account feature (docs/PORTING.md section 7): no behaviour.
//! `refreshOffPeakTurnAfterTakeover` keeps its control flow; since `getOffPeakExecution` always
//! answers `None` in the port (off_peak/runtime.rs), it returns `false` after its first checks.
//! `isOffPeakUserTakeover` is whole.
//!
//! WAITS ON: `AgentRuntime` (runtime/agent_runtime.rs, wrapped) and `create_turn_model`
//! (methods/turn_model.rs, part 3, wrapped) for `refresh_off_peak_turn_after_takeover`, kept in
//! place inside `#[cfg(any())]`.

use crate::runtime::types::RuntimeError;

#[cfg(any())]
use crate::runtime::agent_runtime::AgentRuntime;
#[cfg(any())]
use crate::runtime::methods::turn_loop_state::RegularTurnLoopState;
#[cfg(any())]
use crate::runtime::methods::turn_model::create_turn_model;
#[cfg(any())]
use crate::runtime::off_peak::model_binding::get_off_peak_model_binding;
#[cfg(any())]
use crate::runtime::off_peak::runtime::get_off_peak_execution;

/// A user take-over changes only the ownership; the main turn applies the new selection at a
/// whole-request boundary, child turns do not call this hook.
#[cfg(any())]
pub fn refresh_off_peak_turn_after_takeover(
    runtime: &AgentRuntime,
    state: &mut RegularTurnLoopState,
) -> bool {
    let Some(off_peak_execution_id) = state.off_peak_execution_id.clone() else {
        return false;
    };
    let Some(execution) = get_off_peak_execution(runtime) else {
        return false;
    };
    if !execution.lifecycle.owned_by_user() || execution.execution_id != off_peak_execution_id {
        return false;
    }
    let model = create_turn_model(runtime);
    if let Some(binding) = get_off_peak_model_binding(
        state
            .subagent_model_override
            .as_ref()
            .and_then(|model_override| model_override.request_dependencies.as_ref()),
    ) {
        binding.release();
    }
    state.model = model;
    state.model_selection_scope = None;
    state.subagent_model_override = None;
    state.off_peak_task_id = None;
    state.off_peak_execution_id = None;
    true
}

/// `isOffPeakUserTakeover(error)`: the error's `code` is `"off_peak_user_takeover"`.
pub fn is_off_peak_user_takeover(error: &RuntimeError) -> bool {
    error.code() == Some("off_peak_user_takeover")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn with_code(code: Option<&str>) -> RuntimeError {
        let mut error = RuntimeError::named("Error", "off_peak_user_takeover");
        if let RuntimeError::Thrown(thrown) = &mut error {
            thrown.code = code.map(str::to_string);
        }
        error
    }

    /// Rows "takeover ..." of `lanes/t5/run5_probe.ts`.
    #[test]
    fn is_off_peak_user_takeover_reads_the_code() {
        let cases = [
            (Some("off_peak_user_takeover"), true),
            (Some("off_peak_cancelled"), false),
            (None, false),
        ];
        for (code, expected) in cases {
            assert_eq!(
                is_off_peak_user_takeover(&with_code(code)),
                expected,
                "{code:?}"
            );
        }
    }
}
