//! Port of `apps/zcode-cli/packages/core/src/runtime/methods/model-request-session-type.ts` (29
//! lines): the host-session class and the retry budget of a runtime's model requests, by the
//! session's task type.

use zc_contracts::interfaces::session_store_port::SessionTaskType;
use zc_contracts::model::index::{ModelRequestSessionType, ModelRetryBudget};

/// Model requests are classed coarsely by the host session; a workflow child is not a subagent,
/// and the server's statistics count it as other.
pub fn resolve_model_request_session_type_from_task_type(
    task_type: Option<SessionTaskType>,
) -> ModelRequestSessionType {
    match task_type {
        Some(SessionTaskType::SubagentChild) => ModelRequestSessionType::Subagent,
        Some(SessionTaskType::SelectionSideChat) => ModelRequestSessionType::SideChat,
        Some(SessionTaskType::WorkflowChild | SessionTaskType::NestedWorkflowChild) => {
            ModelRequestSessionType::Other
        }
        _ => ModelRequestSessionType::Main,
    }
}

/// The model requests of a workflow actor (nested workflow actors included) get an
/// **unbounded** retry budget: a model error is never a workflow error, and the runner recovers
/// with best effort. Every other session (main, subagent, fork, ...) keeps the adapter's default
/// budget.
pub fn resolve_model_retry_budget_from_task_type(
    task_type: Option<SessionTaskType>,
) -> ModelRetryBudget {
    match task_type {
        Some(SessionTaskType::WorkflowChild | SessionTaskType::NestedWorkflowChild) => {
            ModelRetryBudget::Unbounded
        }
        _ => ModelRetryBudget::Default,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Pinned by `lanes/t5/part2_probe.ts` (section `session type`): every task type and none.
    #[test]
    fn every_task_type_maps_as_the_original_maps_it() {
        let mut printed = Vec::new();
        let task_types =
            std::iter::once(None).chain(SessionTaskType::ALL.iter().copied().map(Some));
        for task_type in task_types {
            printed.push(format!(
                "{}={},{}",
                task_type.map_or("undefined", SessionTaskType::as_str),
                serde_json::to_value(resolve_model_request_session_type_from_task_type(task_type))
                    .expect("serializes"),
                serde_json::to_value(resolve_model_retry_budget_from_task_type(task_type))
                    .expect("serializes"),
            ));
        }
        assert_eq!(printed.join(" "), SESSION_TYPES);
    }

    const SESSION_TYPES: &str = r#"undefined="main","default" interactive="main","default" fork="main","default" selection_side_chat="side_chat","default" workflow_parent="main","default" workflow_child="other","unbounded" subagent_child="subagent","default" nested_workflow_child="other","unbounded""#;
}
