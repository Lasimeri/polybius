//! Port of `apps/zcode-cli/packages/core/src/runtime/methods/turn-tool-visibility.ts` (34
//! lines): the tools a turn's model step may see.

use std::collections::BTreeSet;

use crate::runtime::methods::turn_loop_state::{
    AUTOMATION_MUTATION_TOOL_NAMES, OFF_PEAK_MUTATION_TOOL_NAMES, RegularTurnLoopState,
    is_automation_mutation_restricted_turn, is_off_peak_create_restricted_turn,
};

/// `getTurnTools(runtime, state)`. `runtime.getTools` throws the error of
/// `resolveToolSearchMode`; here it is the `Err` of `get_tools`.
pub fn get_turn_tools(
    runtime: &crate::runtime::agent_runtime::AgentRuntime,
    state: &RegularTurnLoopState,
) -> Result<Vec<crate::runtime::deps::ModelToolContract>, crate::runtime::types::RuntimeError> {
    let disallowed = build_turn_disallowed_tools(state);
    if state.automation_create_limit_reached == Some(true) {
        return Ok(Vec::new());
    }
    let tools =
        crate::runtime::methods::config::on_runtime::get_tools(runtime, Some(&state.model))?;
    Ok(match disallowed {
        Some(disallowed) => tools
            .into_iter()
            .filter(|tool| !disallowed.contains(tool.name.as_str()))
            .collect(),
        None => tools,
    })
}

/// `buildTurnDisallowedTools(state)`.
pub fn build_turn_disallowed_tools(state: &RegularTurnLoopState) -> Option<BTreeSet<String>> {
    let mut tools: BTreeSet<String> = state
        .tool_disallowlist
        .clone()
        .unwrap_or_default()
        .into_iter()
        .collect();
    if is_automation_mutation_restricted_turn(state) {
        // A scheduled task's run executes only the task prompt and must not manage its own
        // definition in turn. CronList stays for read-only queries; every mutation is hidden at
        // the provider request boundary.
        for tool_name in AUTOMATION_MUTATION_TOOL_NAMES {
            tools.insert(tool_name.to_string());
        }
    }
    if is_off_peak_create_restricted_turn(state) {
        // D49: an off-peak run may not create further off-peak tasks (the free pool would
        // amplify itself); OffPeakList stays read-only. An automation run does not take this
        // branch: a cron turn lets OffPeakCreate through under D49-3.
        for tool_name in OFF_PEAK_MUTATION_TOOL_NAMES {
            tools.insert(tool_name.to_string());
        }
    }
    (!tools.is_empty()).then_some(tools)
}
