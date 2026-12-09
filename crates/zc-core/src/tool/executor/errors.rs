//! Port of `apps/zcode-cli/packages/core/src/tool/executor/errors.ts` (117 lines): the error
//! result of a failed tool call, the handler-failure error and its guards.
//!
//! Mapping: the thrown `Error` is `&(dyn Error + 'static)`. `isCoreError(error)` holds for a
//! `CoreError` and for the runtime's `RuntimeError::Thrown` that carries one (the runtime's
//! form of a thrown `CoreError`); `error.name` of any other error is the `RuntimeError`'s name
//! or `"Error"`. `projectExecutionErrorPayload(error)` reads the error's record view
//! (`error_payload_record`). `new Date()` is the system clock's wall time. The JavaScript
//! `stack` has no Rust counterpart, and `ToolExecutionError` (tool/types.rs) has no field for
//! it. The inline `options` type is [`CreateErrorResultOptions`].

use std::error::Error;

use serde_json::{Map, Value, json};
use zc_contracts::errors::index::{
    CoreError, CoreErrorType, CreateCoreErrorOptions, create_core_error,
};
use zc_contracts::interfaces::permission_port::PermissionBrokerReasonSource;
use zc_contracts::model::index::ModelMessageContent;
use zc_rt::{Clock, SystemClock};

use crate::errors::error_payload::{error_payload_record, project_execution_error_payload};
use crate::runtime::types::RuntimeError;
use crate::tool::executor::validation::get_initial_input_validation_model_content;
use crate::tool::types::{
    ExecutableToolCall, ToolExecutionError, ToolExecutionResult, ToolHandlerFailure,
};

/// The `options` of [`create_error_result`] and [`create_permission_error_result`].
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct CreateErrorResultOptions {
    /// Keep the free-text feedback of a denial unshortened.
    pub preserve_reason_formatting: Option<bool>,
}

/// `createErrorResult(toolCall, error, durationMs?, options?)`.
pub fn create_error_result(
    tool_call: &ExecutableToolCall,
    error: &(dyn Error + 'static),
    duration_ms: Option<i64>,
    options: Option<CreateErrorResultOptions>,
) -> ToolExecutionResult {
    let core_error = core_error_of(error);
    let handler_failure = core_error
        .and_then(|core| core.context.as_ref())
        .and_then(|context| context.get("toolHandlerFailure"))
        .filter(|value| is_tool_handler_failure(value))
        .and_then(|value| serde_json::from_value::<ToolHandlerFailure>(value.clone()).ok());
    // Root cause: a generic error layer that assembled the provider text from the tool name
    // would depend back on the concrete tools. A handler returns only its own code and
    // message; the envelope is assembled here, and the bare message stays for the UI and logs.
    let model_content = get_initial_input_validation_model_content(
        core_error.map_or(error, |core| core as &(dyn Error + 'static)),
    )
    .or_else(|| {
        handler_failure
            .as_ref()
            .map(|failure| format!("<tool_use_error>{}</tool_use_error>", failure.message))
    });
    // Subagent, turn and model errors often wrap the real provider reason in the cause chain;
    // the tool result is the common source of the parent model and the UI hover, so it is
    // projected here into one readable summary.
    let projected_error = project_execution_error_payload(&error_payload_record(error), None);
    let reason_source = core_error
        .and_then(|core| core.context.as_ref())
        .and_then(|context| context.get("reasonSource"))
        .and_then(Value::as_str)
        .and_then(|source| match source {
            "plan_approval_feedback" => Some(PermissionBrokerReasonSource::PlanApprovalFeedback),
            "workflow_refine_feedback" => {
                Some(PermissionBrokerReasonSource::WorkflowRefineFeedback)
            }
            _ => None,
        });
    // The user's feedback of ExitPlanMode and a workflow Refine is kept in
    // PermissionDenied.message and later turned into a steer input as it is; the display
    // summarizer must not shorten it here, or an overlong feedback would not trigger
    // input_too_large. The free-text feedback of an ordinary denial
    // (preserveReasonFormatting) is kept as it is too.
    let message = if reason_source.is_some()
        || options.and_then(|options| options.preserve_reason_formatting) == Some(true)
    {
        error_message(error)
    } else {
        projected_error.message.clone()
    };
    let code = match &handler_failure {
        Some(failure) => Some(failure.error_code.to_string()),
        None => projected_error.code.clone().filter(|code| !code.is_empty()),
    };
    let now = SystemClock::new().wall_ms();
    ToolExecutionResult {
        tool_call_id: tool_call.id.clone(),
        tool_name: tool_call.name.clone(),
        success: false,
        output: Value::Null,
        turn_control: None,
        follow_up_user_input: None,
        model_content: model_content.map(ModelMessageContent::Text),
        error: Some(ToolExecutionError {
            code,
            detail: projected_error
                .detail
                .clone()
                .filter(|detail| !detail.is_empty()),
            type_: match core_error {
                Some(core) => core.type_.as_str().to_string(),
                None => error_name(error),
            },
            message,
            reason_source,
            stack: None,
        }),
        duration_ms: duration_ms.unwrap_or(0),
        started_at: now,
        completed_at: now,
        display: None,
        read_file_state_metadata: None,
        serialization: None,
        performance: None,
    }
}

/// `createToolHandlerFailureError(toolCall, failure)`.
pub fn create_tool_handler_failure_error(
    tool_call: &ExecutableToolCall,
    failure: &ToolHandlerFailure,
) -> CoreError {
    let mut context = Map::new();
    context.insert("code".to_string(), json!(failure.error_code));
    context.insert(
        "toolHandlerFailure".to_string(),
        serde_json::to_value(failure).unwrap_or(Value::Null),
    );
    context.insert("toolCallId".to_string(), json!(tool_call.id));
    context.insert("toolName".to_string(), json!(tool_call.name));
    create_core_error(
        CoreErrorType::ToolExecutionFailed,
        &failure.message,
        Some(CreateCoreErrorOptions {
            context: Some(context),
            recoverable: Some(true),
            ..CreateCoreErrorOptions::default()
        }),
    )
}

/// `isToolHandlerFailure(value)`.
pub fn is_tool_handler_failure(value: &Value) -> bool {
    let Some(candidate) = value.as_object() else {
        return false;
    };
    candidate.get("result") == Some(&Value::Bool(false))
        && candidate
            .get("errorCode")
            .and_then(Value::as_f64)
            .is_some_and(f64::is_finite)
        && candidate.get("message").is_some_and(Value::is_string)
}

/// `isToolHandlerFailureError(error)`.
pub fn is_tool_handler_failure_error(error: &(dyn Error + 'static)) -> bool {
    core_error_of(error)
        .and_then(|core| core.context.as_ref())
        .and_then(|context| context.get("toolHandlerFailure"))
        .is_some_and(is_tool_handler_failure)
}

/// `createPermissionErrorResult(toolCall, reason, context, options?)`.
pub fn create_permission_error_result(
    tool_call: &ExecutableToolCall,
    reason: Option<&str>,
    context: &Map<String, Value>,
    options: Option<CreateErrorResultOptions>,
) -> ToolExecutionResult {
    let mut error_context = context.clone();
    error_context.insert("toolName".to_string(), json!(tool_call.name));
    let message = match reason {
        Some(reason) => reason.to_string(),
        None => format!("Permission denied for {}", tool_call.name),
    };
    create_error_result(
        tool_call,
        &create_core_error(
            CoreErrorType::PermissionDenied,
            &message,
            Some(CreateCoreErrorOptions {
                context: Some(error_context),
                recoverable: Some(true),
                ..CreateCoreErrorOptions::default()
            }),
        ),
        None,
        options,
    )
}

/// The `CoreError` the thrown value is, if it is one.
fn core_error_of<'a>(error: &'a (dyn Error + 'static)) -> Option<&'a CoreError> {
    if let Some(core) = error.downcast_ref::<CoreError>() {
        return Some(core);
    }
    match error.downcast_ref::<RuntimeError>() {
        Some(RuntimeError::Thrown(thrown)) => thrown.core.as_deref(),
        _ => None,
    }
}

/// `error.name` of a thrown value that is not a `CoreError`.
fn error_name(error: &(dyn Error + 'static)) -> String {
    match error.downcast_ref::<RuntimeError>() {
        Some(runtime_error) => runtime_error.name().to_string(),
        None => "Error".to_string(),
    }
}

/// `error.message`.
fn error_message(error: &(dyn Error + 'static)) -> String {
    if let Some(core) = core_error_of(error) {
        return core.message.clone();
    }
    match error.downcast_ref::<RuntimeError>() {
        Some(runtime_error) => runtime_error.message(),
        None => error.to_string(),
    }
}

#[cfg(test)]
mod tests {
    //! Ported from `tests/tool-executor-error.test.ts`: the cases that need only this file and
    //! errors/error_payload.rs. The three cases that read `stringifyToolResultOutput`
    //! (helpers/tool_result.rs) and the one that builds `createTurnFailureError`
    //! (helpers/turn_errors.rs) wait on lane t6's helpers.

    use std::sync::Arc;

    use super::*;
    use crate::errors::error_payload::{ErrorPayloadRole, with_error_payload_role};

    const USER_DENIAL_CONTENT: &str = "The user doesn't want to proceed with this tool use. The tool use was rejected (eg. if it was a file edit, the new_string was NOT written to the file). STOP what you are doing and wait for the user to tell you how to proceed.";

    fn agent_tool_call() -> ExecutableToolCall {
        ExecutableToolCall {
            model_call_wrapper: None,
            id: "call_agent".to_string(),
            input: json!({
                "description": "Run stale configured subagent",
                "prompt": "Inspect the repo",
                "subagent_type": "Explore"
            }),
            name: "Agent".to_string(),
        }
    }

    fn error_of(result: &ToolExecutionResult) -> &ToolExecutionError {
        result.error.as_ref().expect("a failed result has an error")
    }

    #[test]
    fn sanitizes_denial_feedback_unless_preservation_is_explicitly_requested() {
        let reason = format!(
            "{USER_DENIAL_CONTENT}\nTo tell you how to proceed, the user said:\n{}",
            "x".repeat(600)
        );
        let result =
            create_permission_error_result(&agent_tool_call(), Some(&reason), &Map::new(), None);
        let message = &error_of(&result).message;
        assert_eq!(message.encode_utf16().count(), 500);
        assert!(!message.contains('\n'));
        assert!(message.ends_with("..."));
    }

    #[test]
    fn keeps_invalid_subagent_model_context_in_failed_parent_agent_tool_calls() {
        let mut context = Map::new();
        context.insert("code".to_string(), json!("INVALID_SUBAGENT_MODEL"));
        context.insert("model".to_string(), json!("custom:old-provider:"));
        context.insert("reason".to_string(), json!("missing_model_id"));
        let configuration_error = create_core_error(
            CoreErrorType::ConfigurationError,
            "Invalid subagent model configuration",
            Some(CreateCoreErrorOptions {
                cause: Some(Arc::new(RuntimeError::new("Model ref is missing model id"))),
                context: Some(with_error_payload_role(
                    Some(&context),
                    ErrorPayloadRole::Wrapper,
                )),
                recoverable: Some(true),
                ..CreateCoreErrorOptions::default()
            }),
        );
        let result = create_error_result(&agent_tool_call(), &configuration_error, None, None);
        let error = error_of(&result);
        assert_eq!(error.message, "Model ref is missing model id");
        assert_eq!(error.code.as_deref(), Some("INVALID_SUBAGENT_MODEL"));
        let detail = error.detail.as_deref().unwrap_or_default();
        assert!(detail.contains("Invalid subagent model configuration"));
        assert!(detail.contains("model=custom:old-provider:"));
        assert!(detail.contains("reason=missing_model_id"));
    }

    #[test]
    fn preserves_plan_approval_and_workflow_refine_feedback() {
        let cases = [
            (
                "exit_plan",
                "ExitPlanMode",
                json!({ "plan": "1. Keep discussing" }),
                "x".repeat(600),
                "plan_approval_feedback",
                PermissionBrokerReasonSource::PlanApprovalFeedback,
            ),
            (
                "create_workflow",
                "CreateWorkflow",
                json!({ "script": "return 1;" }),
                "\u{6539}\u{6210}\u{5148}\u{8dd1} lint \u{518d} fan out\u{ff0c}".repeat(60),
                "workflow_refine_feedback",
                PermissionBrokerReasonSource::WorkflowRefineFeedback,
            ),
        ];
        for (id, name, input, feedback, source, expected_source) in cases {
            let call = ExecutableToolCall {
                model_call_wrapper: None,
                id: id.to_string(),
                input,
                name: name.to_string(),
            };
            let mut context = Map::new();
            context.insert("reasonSource".to_string(), json!(source));
            let result = create_permission_error_result(&call, Some(&feedback), &context, None);
            let error = error_of(&result);
            assert_eq!(error.message, feedback);
            assert_eq!(error.reason_source, Some(expected_source));
        }
    }
}
