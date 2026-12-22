//! Port of `apps/zcode-cli/packages/core/src/tool/handlers/resolve-workflow-question.ts`
//! (194 lines): `resolveWorkflowQuestionToolEntry`, the main agent's answer to a blocking
//! question an actor escalated from inside a running workflow (`DynamicWorkflowRunPort
//! .resolveQuestion`). The handler is thin: it takes the port, passes the qid and the answer
//! through, and projects the result; a refusal passes the server's message through verbatim.
//!
//! Differences: the `typeof port.resolveQuestion !== "function"` probe is
//! `port.implements(DynamicWorkflowRunOptionalMethod::ResolveQuestion)`; a rejected port call
//! (thrown in the original) is a `tool_cancelled` `CoreError` when cancelled, else a
//! `tool_execution_failed` `CoreError` with the port's message.

use std::sync::Arc;

use serde_json::Value;
use zc_contracts::errors::index::{CoreErrorType, CreateCoreErrorOptions, create_core_error};
use zc_contracts::interfaces::dynamic_workflow_run_port::{
    DynamicWorkflowResolveQuestionRefusalReason, DynamicWorkflowResolveQuestionResult,
    DynamicWorkflowRunOptionalMethod,
};
use zc_contracts::interfaces::session_port::{PortError, RiskLevel};
use zc_contracts::model::index::ModelMessageContent;
use zc_contracts::tools::contract::{
    TimedToolTimeoutPolicy, ToolCancellationCleanup, ToolCancellationPolicy,
    ToolContractDeclaration, ToolDenyPriority, ToolPermissionPatternSource, ToolPermissionSpec,
    ToolResultBudget, ToolResultBudgetPreview, ToolResultBudgetStrategy,
    ToolResultPreviewDirection, ToolSideEffectScope, ToolTimeoutPolicy, ToolTracePolicy,
    ToolTraceRecording, True,
};
use zc_contracts::tools::resolve_workflow_question::{
    RESOLVE_WORKFLOW_QUESTION_TOOL_NAME, ResolveWorkflowQuestionInput,
    ResolveWorkflowQuestionOutput, resolve_workflow_question_input_json_schema,
    resolve_workflow_question_input_schema, resolve_workflow_question_output_json_schema,
    resolve_workflow_question_output_schema,
};

use crate::tool::types::{
    ToolEntry, ToolError, ToolExecutionContext, ToolHandlerFailure, ToolMetadata,
};

const RESOLVE_WORKFLOW_QUESTION_TIMEOUT_MS: i64 = 15_000;
/// The output is one confirmation sentence; 24k is ample (as ResumeWorkflowRun).
const RESOLVE_WORKFLOW_QUESTION_MODEL_BYTES: i64 = 24_000;

/// The local failure codes (`RESOLVE_WORKFLOW_QUESTION_ERROR_CODE`), numbered from 21; the
/// model reads the message, which the server writes for the three refusals.
const ERROR_CODE_ANSWERING_UNAVAILABLE: i64 = 21;
const ERROR_CODE_UNKNOWN_QUESTION: i64 = 22;
const ERROR_CODE_ALREADY_RESOLVED: i64 = 23;
const ERROR_CODE_RUN_NOT_IN_FLIGHT: i64 = 24;

/// `RESOLVE_WORKFLOW_QUESTION_DESCRIPTION`.
pub const RESOLVE_WORKFLOW_QUESTION_DESCRIPTION: &str = "Answers a blocking question that a subagent escalated from inside a RUNNING dynamic-workflow run.\n\
\n\
- Takes question_id \u{2014} the ID from the escalation notification (it looks like `dwfq-...`). If that notification was lost, GetWorkflowRun lists the questions a run still owes an answer to.\n\
- The run keeps running the whole time: only the subagent that asked is parked on its call, while every other subagent and the script's control flow keep going. Your answer becomes that call's result verbatim and the subagent continues from there.\n\
- Answer directly and actionably. If you are not sure, look at the run first with GetWorkflowRun, or ask the user with AskUserQuestion, then come back and answer \u{2014} nothing answers on your behalf, and the subagent waits indefinitely.\n\
- If the question reveals the SCRIPT is structurally broken (a broken gate, wrong control flow), a sentence cannot fix that: cancel the run and continue with a revised script via CreateWorkflow's `resume_from`.";

/// `resolveQuestionUnavailableFailure()`: an absent port and an absent method are the same
/// failure; never a silent success.
fn resolve_question_unavailable_failure() -> ToolHandlerFailure {
    ToolHandlerFailure {
        result: false,
        error_code: ERROR_CODE_ANSWERING_UNAVAILABLE,
        message: "workflow_question_answering_unavailable: this session cannot answer workflow escalations \u{2014} workflow execution is not available here. This is a capability gap, not a bad question ID.".to_string(),
    }
}

/// `resolveQuestionFailureFor(reason, message)`: each reason gets its stable code; the message
/// is the server's. The original's `default` branch (a reason outside the port contract) is
/// unreachable with the typed reason.
fn resolve_question_failure_for(
    reason: DynamicWorkflowResolveQuestionRefusalReason,
    message: String,
) -> ToolHandlerFailure {
    let error_code = match reason {
        DynamicWorkflowResolveQuestionRefusalReason::UnknownQuestion => ERROR_CODE_UNKNOWN_QUESTION,
        DynamicWorkflowResolveQuestionRefusalReason::AlreadyResolved => ERROR_CODE_ALREADY_RESOLVED,
        DynamicWorkflowResolveQuestionRefusalReason::RunNotInFlight => ERROR_CODE_RUN_NOT_IN_FLIGHT,
    };
    ToolHandlerFailure {
        result: false,
        error_code,
        message,
    }
}

fn failed(message: &str) -> ToolError {
    Box::new(create_core_error(
        CoreErrorType::ToolExecutionFailed,
        message,
        None::<CreateCoreErrorOptions>,
    ))
}

fn port_failure(error: PortError) -> ToolError {
    match error {
        PortError::Cancelled(_) => Box::new(create_core_error(
            CoreErrorType::ToolCancelled,
            "This operation was aborted",
            None::<CreateCoreErrorOptions>,
        )),
        PortError::Unsupported { method } => failed(&format!("{method} is not supported")),
        // The thrown Error itself (a foreign thrown value: type = its name; no stack).
        PortError::Failed { name, message } => crate::tool::types::foreign_thrown_tool_error(
            crate::runtime::types::RuntimeError::named(name, message),
        ),
    }
}

fn to_value<T: serde::Serialize>(value: T) -> Result<Value, ToolError> {
    serde_json::to_value(value).map_err(|error| failed(&error.to_string()))
}

/// The handler (`resolveWorkflowQuestionHandler`).
fn resolve_workflow_question_handler(
    input: &Value,
    context: &ToolExecutionContext,
) -> Result<Value, ToolError> {
    let parsed = zc_schema::zod3::parse(&resolve_workflow_question_input_schema(), input)
        .map_err(|error| failed(&error.to_string()))?;
    let parsed: ResolveWorkflowQuestionInput =
        serde_json::from_value(parsed).map_err(|error| failed(&error.to_string()))?;

    let port = match context.dynamic_workflow_run_port.as_ref() {
        Some(port) if port.implements(DynamicWorkflowRunOptionalMethod::ResolveQuestion) => port,
        _ => return to_value(resolve_question_unavailable_failure()),
    };

    let result = port
        .resolve_question(&parsed.question_id, &parsed.answer)
        .map_err(port_failure)?;
    let qid = match result {
        DynamicWorkflowResolveQuestionResult::Refused { reason, message } => {
            return to_value(resolve_question_failure_for(reason, message));
        }
        DynamicWorkflowResolveQuestionResult::Resolved { qid } => qid,
    };

    to_value(ResolveWorkflowQuestionOutput {
        ok: True,
        qid: qid.clone(),
        // Two facts: the answer was delivered, and the run did not stop for it.
        response: format!(
            "Answer delivered for question {qid}. The subagent that asked has resumed its turn with your answer; the run keeps going as before."
        ),
    })
}

/// `formatResolveWorkflowQuestionModelContent(output)`.
pub fn format_resolve_workflow_question_model_content(output: &Value) -> String {
    zc_schema::zod3::parse(&resolve_workflow_question_output_schema(), output)
        .ok()
        .and_then(|parsed| serde_json::from_value::<ResolveWorkflowQuestionOutput>(parsed).ok())
        .map(|parsed| parsed.response)
        .unwrap_or_else(|| "ResolveWorkflowQuestion returned an invalid result.".to_string())
}

/// `resolveWorkflowQuestionToolEntry`.
pub fn resolve_workflow_question_tool_entry() -> ToolEntry {
    ToolEntry {
        declaration: ToolContractDeclaration {
            capability:
                "Answer a blocking question escalated by a subagent inside a running workflow run"
                    .to_string(),
            execution_mode: None,
            provider_native: None,
            input_schema: resolve_workflow_question_input_json_schema(),
            output_schema: resolve_workflow_question_output_json_schema(),
            strict: None,
            requires_user_interaction: None,
            permission: ToolPermissionSpec {
                permission: "resolveWorkflowQuestion".to_string(),
                reason:
                    "resolveWorkflowQuestion answers a blocked subagent inside a running workflow run"
                        .to_string(),
                risk_level: RiskLevel::Low,
                side_effect_scope: ToolSideEffectScope::None,
                needs_approval: false,
                // question_id enters the pattern surface (as ResumeWorkflowRun's run_id).
                pattern_sources: vec![
                    ToolPermissionPatternSource::ToolName,
                    ToolPermissionPatternSource::Input,
                ],
                always_allow_pattern_sources: Some(vec![ToolPermissionPatternSource::ToolName]),
                deny_priority: ToolDenyPriority::BeforeAsk,
                always_ask: None,
                ask_options: None,
            },
            result_budget: ToolResultBudget {
                max_inline_bytes: RESOLVE_WORKFLOW_QUESTION_MODEL_BYTES,
                max_model_bytes: RESOLVE_WORKFLOW_QUESTION_MODEL_BYTES,
                strategy: ToolResultBudgetStrategy::Truncate,
                preview: Some(ToolResultBudgetPreview {
                    max_bytes: Some(RESOLVE_WORKFLOW_QUESTION_MODEL_BYTES),
                    max_lines: None,
                    direction: Some(ToolResultPreviewDirection::Head),
                }),
                artifact: None,
            },
            timeout: ToolTimeoutPolicy::Timed {
                explicit_kind: true,
                policy: TimedToolTimeoutPolicy {
                    default_ms: RESOLVE_WORKFLOW_QUESTION_TIMEOUT_MS,
                    max_ms: Some(RESOLVE_WORKFLOW_QUESTION_TIMEOUT_MS),
                    allow_call_override: false,
                    cleanup_grace_ms: None,
                },
            },
            cancellation: ToolCancellationPolicy {
                supported: false,
                cleanup: ToolCancellationCleanup::None,
                user_visible_message:
                    "ResolveWorkflowQuestion delivers the answer synchronously and cannot be cancelled"
                        .to_string(),
            },
            trace: ToolTracePolicy {
                required: True,
                propagate_to_adapters: true,
                record_input: ToolTraceRecording::Summary,
                record_output: ToolTraceRecording::Summary,
            },
        },
        aliases: Vec::new(),
        max_model_chars: None,
        metadata: ToolMetadata {
            should_defer: Some(true),
            always_load: None,
            search_hint: None,
            name: RESOLVE_WORKFLOW_QUESTION_TOOL_NAME.to_string(),
            description: Some(RESOLVE_WORKFLOW_QUESTION_DESCRIPTION.to_string()),
            model_instructions: None,
            allowed_in_plan_mode: None,
            // Answering lets a parked actor continue with this text: not read-only.
            read_only: false,
            destructive: false,
            concurrent_safe: true,
            requires_user_interaction: None,
            timeout_ms: Some(RESOLVE_WORKFLOW_QUESTION_TIMEOUT_MS),
            max_output_bytes: Some(RESOLVE_WORKFLOW_QUESTION_MODEL_BYTES),
            side_effect_scope: ToolSideEffectScope::None,
            risk_level: RiskLevel::Low,
            // No confirmation: the run already passed CreateWorkflow's window.
            needs_approval: false,
            provider_visible: None,
            stop_turn_on_success: None,
            mcp_presentation: None,
        },
        handler: Arc::new(resolve_workflow_question_handler),
        resolve_model_contract: None,
        validate_input: None,
        format_model_content: Some(Arc::new(|output: &Value| {
            ModelMessageContent::Text(format_resolve_workflow_question_model_content(output))
        })),
        resolve_timeout_budget_ms: None,
        runtime_input_schema: Some(resolve_workflow_question_input_schema()),
        runtime_output_schema: Some(resolve_workflow_question_output_schema()),
        retain_execution: None,
        model_content_protection: None,
        result_artifact_content_type: None,
        permission_capability_group: None,
        resolve_input: None,
        apply_input_adjustments: None,
        format_persisted_model_content: None,
        resolve_permission_capability: None,
        resolve_permission_rule_policy: None,
        prepare_approval: None,
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;
    use zc_contracts::interfaces::dynamic_workflow_run_port::{
        DynamicWorkflowRunCancelInitiator, DynamicWorkflowRunEventPage,
        DynamicWorkflowRunEventsResult, DynamicWorkflowRunPort, DynamicWorkflowRunSnapshot,
        DynamicWorkflowRunSubmitRequest, DynamicWorkflowRunSubmitResult,
    };
    use zc_rt::CancelToken;

    use super::*;

    /// A scripted fake port: `answer` is what `resolveQuestion` returns, `None` leaves the
    /// method absent.
    struct FakePort {
        answer: Option<DynamicWorkflowResolveQuestionResult>,
    }

    impl DynamicWorkflowRunPort for FakePort {
        fn implements(&self, method: DynamicWorkflowRunOptionalMethod) -> bool {
            method == DynamicWorkflowRunOptionalMethod::ResolveQuestion && self.answer.is_some()
        }
        fn submit(
            &self,
            _request: &DynamicWorkflowRunSubmitRequest,
            _cancel: &CancelToken,
        ) -> Result<DynamicWorkflowRunSubmitResult, PortError> {
            Err(PortError::Unsupported { method: "submit" })
        }
        fn get_task(
            &self,
            _task_id: &str,
        ) -> Result<Option<DynamicWorkflowRunSnapshot>, PortError> {
            Ok(None)
        }
        fn wait_for_task(
            &self,
            _task_id: &str,
            _cancel: &CancelToken,
        ) -> Result<Option<DynamicWorkflowRunSnapshot>, PortError> {
            Ok(None)
        }
        fn cancel(
            &self,
            _run_id: &str,
            _initiator: Option<&DynamicWorkflowRunCancelInitiator>,
        ) -> Result<bool, PortError> {
            Ok(false)
        }
        fn list_events(
            &self,
            _run_id: &str,
            _options: &DynamicWorkflowRunEventPage,
        ) -> Result<DynamicWorkflowRunEventsResult, PortError> {
            Err(PortError::Unsupported {
                method: "listEvents",
            })
        }
        fn resolve_question(
            &self,
            _qid: &str,
            _answer: &str,
        ) -> Result<DynamicWorkflowResolveQuestionResult, PortError> {
            Ok(self.answer.clone().unwrap())
        }
    }

    fn run(answer: Option<Option<DynamicWorkflowResolveQuestionResult>>) -> Value {
        let mut context = ToolExecutionContext::new("c", "s", "/w", "/w", CancelToken::new());
        context.dynamic_workflow_run_port =
            answer.map(|answer| Arc::new(FakePort { answer }) as Arc<dyn DynamicWorkflowRunPort>);
        let entry = resolve_workflow_question_tool_entry();
        (entry.handler)(
            &json!({ "question_id": "dwfq-1", "answer": "yes" }),
            &context,
        )
        .unwrap()
    }

    /// lanes/t7/resolve_question_probe.ts, every line.
    #[test]
    fn the_handler_answers_as_the_original() {
        let unavailable = json!({"result":false,"errorCode":21,"message":"workflow_question_answering_unavailable: this session cannot answer workflow escalations \u{2014} workflow execution is not available here. This is a capability gap, not a bad question ID."});
        assert_eq!(run(None), unavailable);
        assert_eq!(run(Some(None)), unavailable);
        assert_eq!(
            run(Some(Some(DynamicWorkflowResolveQuestionResult::Resolved {
                qid: "dwfq-1".to_string()
            }))),
            json!({"ok":true,"qid":"dwfq-1","response":"Answer delivered for question dwfq-1. The subagent that asked has resumed its turn with your answer; the run keeps going as before."})
        );
        for (reason, code, name) in [
            (
                DynamicWorkflowResolveQuestionRefusalReason::UnknownQuestion,
                22,
                "unknown_question",
            ),
            (
                DynamicWorkflowResolveQuestionRefusalReason::AlreadyResolved,
                23,
                "already_resolved",
            ),
            (
                DynamicWorkflowResolveQuestionRefusalReason::RunNotInFlight,
                24,
                "run_not_in_flight",
            ),
        ] {
            assert_eq!(
                run(Some(Some(DynamicWorkflowResolveQuestionResult::Refused {
                    reason,
                    message: format!("m-{name}"),
                }))),
                json!({"result":false,"errorCode":code,"message":format!("m-{name}")})
            );
        }
        assert_eq!(
            format_resolve_workflow_question_model_content(
                &json!({ "ok": true, "qid": "q", "response": "r" })
            ),
            "r"
        );
        assert_eq!(
            format_resolve_workflow_question_model_content(&json!({})),
            "ResolveWorkflowQuestion returned an invalid result."
        );
    }
}
