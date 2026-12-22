//! Port of `apps/zcode-cli/packages/core/src/tool/handlers/get-workflow-run-roster-output.ts`
//! (127 lines): the port's roster views projected onto GetWorkflowRun's output, under the
//! contract's bounds (`GET_WORKFLOW_RUN_ROSTER_LIMITS`).
//!
//! Differences: the original copies each field by name, leaving an absent optional absent. The
//! port views and the contract shapes have the same wire names, so each element is re-read
//! through serde into the contract type (`convert`): the fields the contract names are copied,
//! an absent optional stays absent, and any field the contract does not name is dropped, which
//! is what the field-by-field copy does. A view that does not fit the contract is a
//! `CoreError`.

use zc_contracts::interfaces::dynamic_workflow_run_roster_port::{
    DynamicWorkflowRunHealth, DynamicWorkflowRunPhaseView, DynamicWorkflowRunSubagentView,
};
use zc_contracts::tools::get_workflow_run_roster::{
    GET_WORKFLOW_RUN_ROSTER_LIMITS, GetWorkflowRunHealth, GetWorkflowRunPhase,
    GetWorkflowRunSubagent,
};

use crate::tool::handlers::list_workflow_runs::convert;
use crate::tool::types::ToolError;

/// `toGetWorkflowRunPhases(phases)`: absent or empty is absent.
pub fn to_get_workflow_run_phases(
    phases: Option<&[DynamicWorkflowRunPhaseView]>,
) -> Result<Option<Vec<GetWorkflowRunPhase>>, ToolError> {
    let Some(phases) = phases.filter(|phases| !phases.is_empty()) else {
        return Ok(None);
    };
    phases
        .iter()
        .take(GET_WORKFLOW_RUN_ROSTER_LIMITS.max_phases)
        .map(convert)
        .collect::<Result<Vec<_>, _>>()
        .map(Some)
}

/// The result of `toGetWorkflowRunSubagents`.
pub struct GetWorkflowRunSubagents {
    pub subagents: Vec<GetWorkflowRunSubagent>,
    pub truncated: bool,
}

/// `toGetWorkflowRunSubagents(subagents)`: the first `maxSubagents`, and whether any were cut.
pub fn to_get_workflow_run_subagents(
    subagents: &[DynamicWorkflowRunSubagentView],
) -> Result<GetWorkflowRunSubagents, ToolError> {
    let kept: Vec<GetWorkflowRunSubagent> = subagents
        .iter()
        .take(GET_WORKFLOW_RUN_ROSTER_LIMITS.max_subagents)
        .map(convert)
        .collect::<Result<_, _>>()?;
    let truncated = kept.len() < subagents.len();
    Ok(GetWorkflowRunSubagents {
        subagents: kept,
        truncated,
    })
}

/// `toGetWorkflowRunHealth(health)`: `leftoverRunning` of 0 is left out.
pub fn to_get_workflow_run_health(
    health: &DynamicWorkflowRunHealth,
) -> Result<GetWorkflowRunHealth, ToolError> {
    let mut output: GetWorkflowRunHealth = convert(health)?;
    if output.leftover_running == Some(0) {
        output.leftover_running = None;
    }
    Ok(output)
}
