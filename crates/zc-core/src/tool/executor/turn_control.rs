//! Port of `apps/zcode-cli/packages/core/src/tool/executor/turn-control.ts`: the turn controls a
//! tool result can carry.
//!
//! - A denied ExitPlanMode in plan mode: with the user's feedback (a denial whose reason source is
//!   `plan_approval_feedback`) the model reads a fixed text and the feedback goes to the turn as a
//!   follow-up user message; any other denial stops the turn after the result (the user wants to
//!   keep discussing, the model must not rewrite the plan on its own).
//! - A denied CreateWorkflow or AmendWorkflow with Refine feedback: the same follow-up, no stop.
//! - CronCreate over the automation limit: a fixed text and a stop.
//! - A terminal tool (`stopTurnOnSuccess`): a stop after its success.
//!
//! Every expected value in the tests is pinned by lanes/t3/plan_review_probe.ts.

use std::error::Error;

use zc_contracts::errors::index::CoreErrorType;
use zc_contracts::interfaces::automation_port::is_automation_create_limit_error;
use zc_contracts::interfaces::permission_port::PermissionBrokerReasonSource;
use zc_contracts::interfaces::session_port::CollaborationMode;
use zc_contracts::model::index::ModelMessageContent;
use zc_contracts::tools::amend_workflow::AMEND_WORKFLOW_TOOL_NAME;
use zc_contracts::tools::create_workflow::CREATE_WORKFLOW_TOOL_NAME;
use zc_contracts::tools::plan_mode::EXIT_PLAN_MODE_TOOL_NAME;
use zc_json::number::is_js_whitespace;

use crate::tool::types::{
    ToolEntry, ToolExecutionFollowUpUserInput, ToolExecutionResult, ToolExecutionTurnControl,
    ToolExecutionTurnControlReason,
};

/// What a denial of ExitPlanMode without a reason says (`Permission denied for ExitPlanMode`).
fn default_exit_plan_denied_message() -> String {
    format!("Permission denied for {EXIT_PLAN_MODE_TOOL_NAME}")
}

/// What the model reads when the user answered the plan with feedback.
pub const EXIT_PLAN_DENIED_BY_USER_MESSAGE: &str = "The plan was not approved by the user.";

/// What the model reads when the user answered a workflow run with Refine feedback.
pub const WORKFLOW_REFINE_DENIED_BY_USER_MESSAGE: &str =
    "The workflow run was not approved by the user.";

/// What the model reads when CronCreate hit the retained-task limit.
pub const AUTOMATION_CREATE_LIMIT_MODEL_MESSAGE: &str = "Automation creation was not performed because the global retained-task limit of 20 was reached. This limit cannot be recovered automatically in the current turn. Do not list, delete, overwrite, retry, or use another tool. Reply once in the user's language that they must manually delete an existing task on the Automations page and then retry.";

/// `withAutomationCreateLimitTurnStop`: a failed CronCreate whose error is the automation limit
/// gets the fixed text and stops the turn after the result.
pub fn with_automation_create_limit_turn_stop(
    result: ToolExecutionResult,
    error: &(dyn Error + 'static),
    tool_name: &str,
) -> ToolExecutionResult {
    if result.success || tool_name != "CronCreate" || !is_automation_create_limit_error(error) {
        return result;
    }
    ToolExecutionResult {
        model_content: Some(ModelMessageContent::Text(
            AUTOMATION_CREATE_LIMIT_MODEL_MESSAGE.to_string(),
        )),
        turn_control: Some(ToolExecutionTurnControl {
            reason: ToolExecutionTurnControlReason::AutomationCreateLimit,
            stop_turn_after_result: true,
        }),
        ..result
    }
}

/// `withPlanExitDeniedTurnStop`: a failed ExitPlanMode while plan mode is on (`plan_enabled`,
/// else the mode is `plan`). Feedback becomes the follow-up input and the model reads
/// [`EXIT_PLAN_DENIED_BY_USER_MESSAGE`]; any other failure stops the turn after the result.
pub fn with_plan_exit_denied_turn_stop(
    result: ToolExecutionResult,
    mode: CollaborationMode,
    plan_enabled: Option<bool>,
    tool_name: &str,
) -> ToolExecutionResult {
    if !plan_enabled.unwrap_or(mode == CollaborationMode::Plan)
        || tool_name != EXIT_PLAN_MODE_TOOL_NAME
        || result.success
    {
        return result;
    }
    if let Some(feedback) = read_plan_exit_denied_feedback(&result) {
        return ToolExecutionResult {
            follow_up_user_input: Some(ToolExecutionFollowUpUserInput {
                input: feedback,
                reason_source: PermissionBrokerReasonSource::PlanApprovalFeedback,
            }),
            // The feedback reaches the model as a real user message; the result only says that
            // the plan was not approved, so that a refused steer leaves no promise behind.
            model_content: Some(ModelMessageContent::Text(
                EXIT_PLAN_DENIED_BY_USER_MESSAGE.to_string(),
            )),
            ..result
        };
    }
    ToolExecutionResult {
        turn_control: Some(ToolExecutionTurnControl {
            reason: ToolExecutionTurnControlReason::PlanExitDenied,
            stop_turn_after_result: true,
        }),
        ..result
    }
}

fn js_trim(text: &str) -> &str {
    text.trim_matches(is_js_whitespace)
}

/// The trimmed feedback of a permission denial whose reason source is `source`; `None` when
/// the denial is of another kind or the text is empty.
fn read_denied_feedback(
    result: &ToolExecutionResult,
    source: PermissionBrokerReasonSource,
) -> Option<String> {
    let error = result.error.as_ref()?;
    // A project rule, a hook or the broker can deny with a reason too; only the dedicated
    // source marks the reason as the user's feedback.
    if error.type_ != CoreErrorType::PermissionDenied.as_str()
        || error.reason_source != Some(source)
    {
        return None;
    }
    let message = js_trim(&error.message);
    (!message.is_empty()).then(|| message.to_string())
}

fn read_plan_exit_denied_feedback(result: &ToolExecutionResult) -> Option<String> {
    read_denied_feedback(result, PermissionBrokerReasonSource::PlanApprovalFeedback)
        .filter(|message| *message != default_exit_plan_denied_message())
}

/// `withWorkflowRefineDeniedFollowUp`: a failed CreateWorkflow or AmendWorkflow with Refine
/// feedback hands the feedback to the turn and the model reads
/// [`WORKFLOW_REFINE_DENIED_BY_USER_MESSAGE`]; no stop (a plain denial stays a plain error).
pub fn with_workflow_refine_denied_follow_up(
    result: ToolExecutionResult,
    tool_name: &str,
) -> ToolExecutionResult {
    if (tool_name != CREATE_WORKFLOW_TOOL_NAME && tool_name != AMEND_WORKFLOW_TOOL_NAME)
        || result.success
    {
        return result;
    }
    let Some(feedback) = read_denied_feedback(
        &result,
        PermissionBrokerReasonSource::WorkflowRefineFeedback,
    ) else {
        return result;
    };
    ToolExecutionResult {
        follow_up_user_input: Some(ToolExecutionFollowUpUserInput {
            input: feedback,
            reason_source: PermissionBrokerReasonSource::WorkflowRefineFeedback,
        }),
        model_content: Some(ModelMessageContent::Text(
            WORKFLOW_REFINE_DENIED_BY_USER_MESSAGE.to_string(),
        )),
        ..result
    }
}

/// `withTerminalToolTurnStop`: the success of a tool whose metadata declares
/// `stopTurnOnSuccess` ends the turn after the result.
pub fn with_terminal_tool_turn_stop(
    result: ToolExecutionResult,
    entry: &ToolEntry,
) -> ToolExecutionResult {
    if !result.success || entry.metadata.stop_turn_on_success != Some(true) {
        return result;
    }
    ToolExecutionResult {
        turn_control: Some(ToolExecutionTurnControl {
            reason: ToolExecutionTurnControlReason::SubagentTerminal,
            stop_turn_after_result: true,
        }),
        ..result
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tool::types::ToolExecutionError;
    use serde_json::Value;

    /// The fields `createPermissionErrorResult` gives a denial.
    fn denied(
        tool: &str,
        message: &str,
        source: Option<PermissionBrokerReasonSource>,
    ) -> ToolExecutionResult {
        ToolExecutionResult {
            tool_call_id: "c1".to_string(),
            tool_name: tool.to_string(),
            success: false,
            output: Value::Null,
            turn_control: None,
            follow_up_user_input: None,
            model_content: None,
            error: Some(ToolExecutionError {
                code: None,
                detail: None,
                type_: "permission_denied".to_string(),
                message: message.to_string(),
                reason_source: source,
                stack: None,
            }),
            duration_ms: 0,
            started_at: 0,
            completed_at: 0,
            display: None,
            read_file_state_metadata: None,
            serialization: None,
            performance: None,
        }
    }

    /// (model content, follow-up input, turn control reason) of a settled result.
    fn settled(
        result: &ToolExecutionResult,
    ) -> (Option<String>, Option<String>, Option<&'static str>) {
        (
            result.model_content.as_ref().map(|content| match content {
                ModelMessageContent::Text(text) => text.clone(),
                ModelMessageContent::Blocks(_) => "<blocks>".to_string(),
            }),
            result
                .follow_up_user_input
                .as_ref()
                .map(|follow| follow.input.clone()),
            result.turn_control.map(|control| {
                assert!(control.stop_turn_after_result);
                match control.reason {
                    ToolExecutionTurnControlReason::AutomationCreateLimit => {
                        "automation_create_limit"
                    }
                    ToolExecutionTurnControlReason::PlanExitDenied => "plan_exit_denied",
                    ToolExecutionTurnControlReason::SubagentTerminal => "subagent_terminal",
                }
            }),
        )
    }

    const FEEDBACK: Option<PermissionBrokerReasonSource> =
        Some(PermissionBrokerReasonSource::PlanApprovalFeedback);

    #[test]
    fn plan_exit_denials_follow_up_or_stop_as_the_original() {
        let plan = |message: &str, source, mode, plan_enabled| {
            settled(&with_plan_exit_denied_turn_stop(
                denied("ExitPlanMode", message, source),
                mode,
                plan_enabled,
                "ExitPlanMode",
            ))
        };
        let not_approved = Some("The plan was not approved by the user.".to_string());
        let stop = (None, None, Some("plan_exit_denied"));
        let build = CollaborationMode::Build;
        // settle feedback plan / padded / plan mode flag absent
        assert_eq!(
            plan("Use smaller steps.", FEEDBACK, build, Some(true)),
            (
                not_approved.clone(),
                Some("Use smaller steps.".to_string()),
                None
            )
        );
        assert_eq!(
            plan("  Use smaller steps.\n", FEEDBACK, build, Some(true)),
            (
                not_approved.clone(),
                Some("Use smaller steps.".to_string()),
                None
            )
        );
        assert_eq!(
            plan(
                "Use smaller steps.",
                FEEDBACK,
                CollaborationMode::Plan,
                None
            ),
            (not_approved, Some("Use smaller steps.".to_string()), None)
        );
        // settle feedback default text / blank / decline / guarded / reason without source /
        // cancelled
        assert_eq!(
            plan(
                "Permission denied for ExitPlanMode",
                FEEDBACK,
                build,
                Some(true)
            ),
            stop
        );
        assert_eq!(plan("   ", FEEDBACK, build, Some(true)), stop);
        assert_eq!(
            plan(
                "Permission denied for ExitPlanMode",
                None,
                build,
                Some(true)
            ),
            stop
        );
        assert_eq!(
            plan(
                "Permission denied for ExitPlanMode",
                None,
                CollaborationMode::Guarded,
                Some(true)
            ),
            stop
        );
        assert_eq!(plan("closed", None, build, Some(true)), stop);
        assert_eq!(
            plan("Permission request cancelled", None, build, Some(true)),
            stop
        );
        // settle feedback outside plan: unchanged
        assert_eq!(
            plan("Use smaller steps.", FEEDBACK, build, Some(false)),
            (None, None, None)
        );
        // settle other tool, settle success: unchanged
        let other = with_plan_exit_denied_turn_stop(
            denied("Write", "no", FEEDBACK),
            build,
            Some(true),
            "Write",
        );
        assert_eq!(settled(&other), (None, None, None));
        let mut success = denied("ExitPlanMode", "", None);
        success.success = true;
        success.error = None;
        let success = with_plan_exit_denied_turn_stop(success, build, Some(true), "ExitPlanMode");
        assert_eq!(settled(&success), (None, None, None));
        // The error keeps the untrimmed feedback (settle feedback padded).
        let padded = with_plan_exit_denied_turn_stop(
            denied("ExitPlanMode", "  Use smaller steps.\n", FEEDBACK),
            build,
            Some(true),
            "ExitPlanMode",
        );
        assert_eq!(padded.error.unwrap().message, "  Use smaller steps.\n");
        assert_eq!(
            padded.follow_up_user_input.unwrap().reason_source,
            PermissionBrokerReasonSource::PlanApprovalFeedback
        );
    }

    #[test]
    fn workflow_limit_and_terminal_controls_are_the_originals() {
        let refine = with_workflow_refine_denied_follow_up(
            denied(
                "CreateWorkflow",
                "  tighter  ",
                Some(PermissionBrokerReasonSource::WorkflowRefineFeedback),
            ),
            "CreateWorkflow",
        );
        assert_eq!(
            settled(&refine),
            (
                Some("The workflow run was not approved by the user.".to_string()),
                Some("tighter".to_string()),
                None
            )
        );
        assert_eq!(refine.error.unwrap().message, "  tighter  ");
        let plain = with_workflow_refine_denied_follow_up(
            denied("AmendWorkflow", "Permission denied for AmendWorkflow", None),
            "AmendWorkflow",
        );
        assert_eq!(settled(&plain), (None, None, None));

        #[derive(Debug)]
        struct Limit;
        impl std::fmt::Display for Limit {
            fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                f.write_str("AUTOMATION_CREATE_LIMIT_REACHED")
            }
        }
        impl Error for Limit {}
        let limit = with_automation_create_limit_turn_stop(
            denied("CronCreate", "limit", None),
            &Limit,
            "CronCreate",
        );
        assert_eq!(
            settled(&limit),
            (
                Some(AUTOMATION_CREATE_LIMIT_MODEL_MESSAGE.to_string()),
                None,
                Some("automation_create_limit")
            )
        );
        assert!(AUTOMATION_CREATE_LIMIT_MODEL_MESSAGE.starts_with("Automation creation was not performed because the global retained-task limit of 20 was reached. "));
        assert!(
            AUTOMATION_CREATE_LIMIT_MODEL_MESSAGE
                .ends_with("on the Automations page and then retry.")
        );

        // terminal: a success of a tool that declares stopTurnOnSuccess stops the turn.
        let mut entry = crate::tool::handlers::read::read_tool_entry();
        let mut success = denied("submit_result", "", None);
        success.success = true;
        success.error = None;
        assert_eq!(
            settled(&with_terminal_tool_turn_stop(success.clone(), &entry)),
            (None, None, None)
        );
        entry.metadata.stop_turn_on_success = Some(true);
        assert_eq!(
            settled(&with_terminal_tool_turn_stop(success, &entry)),
            (None, None, Some("subagent_terminal"))
        );
        let failed = denied("submit_result", "no", None);
        assert_eq!(
            settled(&with_terminal_tool_turn_stop(failed, &entry)),
            (None, None, None)
        );
    }
}
