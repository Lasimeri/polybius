//! Port of `apps/zcode-cli/packages/core/src/runtime/off-peak/turn.ts` (33 lines): the off-peak
//! hooks of the turn loop.
//!
//! Off-peak execution is a Z.ai account feature (docs/PORTING.md section 7): no behaviour.
//! `refreshOffPeakTurnAfterTakeover` keeps its control flow; since `getOffPeakExecution` always
//! answers `None` in the port (off_peak/runtime.rs), it returns `false` after its first checks.
//! `isOffPeakUserTakeover` is whole. The turn loop does not call
//! `refresh_off_peak_turn_after_takeover` (ruling R-T5-21, turn_loop.rs header).

use crate::runtime::types::RuntimeError;

use crate::runtime::agent_runtime::AgentRuntime;
use crate::runtime::methods::turn_loop_state::RegularTurnLoopState;
use crate::runtime::methods::turn_model::create_turn_model;
use crate::runtime::off_peak::model_binding::get_off_peak_model_binding;
use crate::runtime::off_peak::runtime::get_off_peak_execution;

/// A user take-over changes only the ownership; the main turn applies the new selection at a
/// whole-request boundary, child turns do not call this hook. `createTurnModel` throws in the
/// original; its error is returned.
pub fn refresh_off_peak_turn_after_takeover(
    runtime: &AgentRuntime,
    state: &mut RegularTurnLoopState,
) -> Result<bool, RuntimeError> {
    let Some(off_peak_execution_id) = state.off_peak_execution_id.clone() else {
        return Ok(false);
    };
    let Some(execution) = get_off_peak_execution(runtime) else {
        return Ok(false);
    };
    if !execution.lifecycle.owned_by_user() || execution.execution_id != off_peak_execution_id {
        return Ok(false);
    }
    let model = create_turn_model(
        runtime,
        crate::runtime::methods::turn_model::CreateTurnModelOptions::default(),
    )?;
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
    Ok(true)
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
