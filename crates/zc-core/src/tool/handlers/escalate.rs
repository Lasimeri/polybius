//! Port of `apps/zcode-cli/packages/core/src/tool/handlers/escalate.ts` (171 lines): the tool a
//! workflow actor escalates a truly blocking question with, to the main agent that created the
//! workflow, and waits in its ask for the answer. Both outcomes (answered, refused) are
//! ordinary tool results, not `ToolHandlerFailure`s: there is nothing to repair, and an error
//! would make the model hit the same wall again. A missing port is a `configuration_error`
//! (a wiring fault, not an outcome).
//!
//! Differences:
//! - A failed input `parse` is a `tool_execution_failed` `CoreError` with the schema error's
//!   message; a failed port call is a `tool_execution_failed` `CoreError` with the port error's
//!   message (the original lets the thrown value through to the executor).

use std::sync::Arc;

use serde_json::{Map, Value};
use zc_contracts::errors::index::{CoreErrorType, CreateCoreErrorOptions, create_core_error};
use zc_contracts::interfaces::session_port::{PortError, RiskLevel};
use zc_contracts::interfaces::workflow_escalate_port::{
    EscalateQuestionRequest, WorkflowEscalateOutcome, WorkflowEscalateRefusalReason,
};
use zc_contracts::model::index::ModelMessageContent;
use zc_contracts::tools::contract::{
    NoToolTimeoutPolicy, ToolCancellationCleanup, ToolCancellationPolicy, ToolContractDeclaration,
    ToolDenyPriority, ToolPermissionPatternSource, ToolPermissionSpec, ToolResultBudget,
    ToolResultBudgetPreview, ToolResultBudgetStrategy, ToolResultPreviewDirection,
    ToolSideEffectScope, ToolTimeoutPolicy, ToolTracePolicy, ToolTraceRecording, True,
};
use zc_contracts::tools::escalate::{
    ESCALATE_TOOL_NAME, EscalateInput, EscalateOutput, EscalateRefusalReason, EscalateStatus,
    escalate_input_json_schema, escalate_input_schema, escalate_output_json_schema,
    escalate_output_schema,
};
use zc_contracts::tracing::tracer::TraceContext;

use crate::tool::types::{ToolEntry, ToolError, ToolExecutionContext, ToolMetadata};

/// An answer may be a whole paragraph; the same model-facing cap as submit_result.
const MAX_ESCALATE_MODEL_BYTES: i64 = 16_000;

/// `ESCALATE_DESCRIPTION`: the actor-side discipline (last resort, one focused question, the
/// block may be long, at most 3 per ask).
const ESCALATE_DESCRIPTION: &str = "Escalates a question that is BLOCKING you to the main agent that created this workflow, and waits here for the answer.\n\
\n\
This is a LAST RESORT, for when you are genuinely stuck on something outside your reach:\n\
- a gate that is broken or impossible to pass (a check capped at 95 when the threshold is 96);\n\
- instructions that contradict each other, so no output can satisfy both;\n\
- a fact you cannot obtain (a tradeoff, an external convention, what 'good' means here) that only whoever started this run knows.\n\
\n\
Do NOT use it for curiosity, progress reports, asking permission, confirming a conclusion you could verify yourself, or thinking out loud. None of those are blocked \u{2014} keep working.\n\
\n\
Ask ONE focused question that can be answered in a sentence, and put your evidence in `context`: what you already tried, and exactly where you are stuck. The quality of the answer depends on it.\n\
\n\
The cost: this call BLOCKS until the main agent answers, which may take a long time. You get at most 3 escalations per ask; the 4th tells you the budget is spent and to proceed on your own best judgement. Do not spend them on questions not worth waiting for.";

/// A rejected port call: the thrown `Error`'s message (lanes/t7/port_error_probe.ts), under
/// the type `tool_execution_failed` (a Rust handler fails with a `CoreError` only).
fn port_failure(error: PortError) -> ToolError {
    match error {
        PortError::Cancelled(_) => Box::new(create_core_error(
            CoreErrorType::ToolCancelled,
            "This operation was aborted",
            None::<CreateCoreErrorOptions>,
        )),
        PortError::Unsupported { method } => failed(&format!("{method} is not supported")),
        // The thrown Error itself (a foreign thrown value: type = its name; no stack,
        // lanes/t7/port_error_probe.ts).
        PortError::Failed { name, message } => crate::tool::types::foreign_thrown_tool_error(
            crate::runtime::types::RuntimeError::named(name, message),
        ),
    }
}

fn failed(message: &str) -> ToolError {
    Box::new(create_core_error(
        CoreErrorType::ToolExecutionFailed,
        message,
        None::<CreateCoreErrorOptions>,
    ))
}

/// `escalateHandler`.
fn escalate_handler(input: &Value, context: &ToolExecutionContext) -> Result<Value, ToolError> {
    let parsed: EscalateInput = zc_schema::zod3::parse(&escalate_input_schema(), input)
        .map_err(|error| failed(&error.to_string()))
        .and_then(|value| {
            serde_json::from_value(value).map_err(|error| failed(&error.to_string()))
        })?;

    // The same gate as submit_result: the port's presence.
    let Some(port) = context.workflow_escalate_port.as_ref() else {
        let mut details = Map::new();
        details.insert(
            "toolCallId".to_string(),
            Value::String(context.tool_call_id.clone()),
        );
        details.insert(
            "toolName".to_string(),
            Value::String(ESCALATE_TOOL_NAME.to_string()),
        );
        return Err(Box::new(create_core_error(
            CoreErrorType::ConfigurationError,
            "Workflow escalate port is not configured for escalate",
            Some(CreateCoreErrorOptions {
                cause: None,
                context: Some(details),
                recoverable: Some(false),
                retryable: None,
            }),
        )));
    };

    let outcome = port
        .escalate(EscalateQuestionRequest {
            tool_call_id: context.tool_call_id.clone(),
            question: parsed.question,
            context: parsed.context,
            trace: resolve_tool_trace_context(context),
        })
        .map_err(port_failure)?;

    let output = match outcome {
        WorkflowEscalateOutcome::Answered { answer, qid } => EscalateOutput {
            status: EscalateStatus::Answered,
            message: answer,
            qid: Some(qid),
            reason: None,
        },
        // The port writes the refusal text; it passes through unchanged.
        WorkflowEscalateOutcome::Refused { reason, message } => EscalateOutput {
            status: EscalateStatus::Refused,
            message,
            qid: None,
            reason: Some(match reason {
                WorkflowEscalateRefusalReason::BudgetExhausted => {
                    EscalateRefusalReason::BudgetExhausted
                }
                WorkflowEscalateRefusalReason::NoActiveAsk => EscalateRefusalReason::NoActiveAsk,
            }),
        },
    };
    serde_json::to_value(output).map_err(|error| failed(&error.to_string()))
}

/// `escalateToolEntry`.
pub fn escalate_tool_entry() -> ToolEntry {
    ToolEntry {
        declaration: ToolContractDeclaration {
            capability:
                "Escalate a blocking question from a workflow subagent to the main agent and wait"
                    .to_string(),
            execution_mode: None,
            provider_native: None,
            input_schema: escalate_input_json_schema(),
            output_schema: escalate_output_json_schema(),
            strict: None,
            requires_user_interaction: None,
            permission: ToolPermissionSpec {
                permission: "workflow.escalate".to_string(),
                reason:
                    "escalate asks the main agent a blocking question from inside a workflow run"
                        .to_string(),
                risk_level: RiskLevel::Low,
                side_effect_scope: ToolSideEffectScope::Session,
                needs_approval: false,
                pattern_sources: vec![ToolPermissionPatternSource::ToolName],
                always_allow_pattern_sources: Some(vec![ToolPermissionPatternSource::ToolName]),
                deny_priority: ToolDenyPriority::BeforeAsk,
                always_ask: None,
                ask_options: None,
            },
            result_budget: ToolResultBudget {
                max_inline_bytes: MAX_ESCALATE_MODEL_BYTES,
                max_model_bytes: MAX_ESCALATE_MODEL_BYTES,
                strategy: ToolResultBudgetStrategy::Truncate,
                preview: Some(ToolResultBudgetPreview {
                    max_bytes: Some(MAX_ESCALATE_MODEL_BYTES),
                    max_lines: None,
                    direction: Some(ToolResultPreviewDirection::Head),
                }),
                artifact: None,
            },
            // No timeout by design; the escape hatch is the driver's cancelAsk.
            timeout: ToolTimeoutPolicy::None(NoToolTimeoutPolicy {}),
            cancellation: ToolCancellationPolicy {
                supported: true,
                cleanup: ToolCancellationCleanup::None,
                user_visible_message: "escalate was cancelled before the main agent answered"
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
            name: ESCALATE_TOOL_NAME.to_string(),
            description: Some(ESCALATE_DESCRIPTION.to_string()),
            model_instructions: None,
            allowed_in_plan_mode: None,
            read_only: false,
            destructive: false,
            // Unlike submit_result: not a terminal tool, it neither ends the turn nor excludes
            // its siblings.
            concurrent_safe: true,
            requires_user_interaction: None,
            timeout_ms: None,
            max_output_bytes: Some(MAX_ESCALATE_MODEL_BYTES),
            side_effect_scope: ToolSideEffectScope::Session,
            risk_level: RiskLevel::Low,
            needs_approval: false,
            provider_visible: None,
            stop_turn_on_success: None,
            mcp_presentation: None,
        },
        handler: Arc::new(escalate_handler),
        resolve_model_contract: None,
        validate_input: None,
        format_model_content: Some(Arc::new(|output: &Value| {
            ModelMessageContent::Text(format_escalate_model_content(output))
        })),
        resolve_timeout_budget_ms: None,
        runtime_input_schema: Some(escalate_input_schema()),
        runtime_output_schema: Some(escalate_output_schema()),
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

/// `formatEscalateModelContent`: the model reads one text, the answer or the refusal; the
/// discriminator does not reach it.
fn format_escalate_model_content(output: &Value) -> String {
    let parsed = zc_schema::zod3::parse(&escalate_output_schema(), output)
        .ok()
        .and_then(|value| serde_json::from_value::<EscalateOutput>(value).ok());
    match parsed {
        None => "escalate returned an invalid result.".to_string(),
        Some(output) => output.message,
    }
}

/// `resolveToolTraceContext`: the call's trace context, or one built from its ids.
fn resolve_tool_trace_context(context: &ToolExecutionContext) -> TraceContext {
    context
        .trace_context
        .clone()
        .unwrap_or_else(|| TraceContext {
            trace_id: context.trace_id.clone(),
            query_id: None,
            span_id: context.span_id.clone(),
            parent_span_id: context.parent_span_id.clone(),
            parent_id: None,
            session_id: Some(context.session_id.clone()),
            turn_id: context.turn_id.clone(),
            attributes: None,
        })
}

#[cfg(test)]
mod tests {
    use std::sync::Mutex;

    use serde_json::json;
    use zc_contracts::interfaces::session_port::PortError;
    use zc_contracts::interfaces::workflow_escalate_port::WorkflowEscalatePort;
    use zc_rt::CancelToken;

    use super::*;

    struct Port {
        outcome: WorkflowEscalateOutcome,
        seen: Mutex<Vec<Value>>,
    }

    impl WorkflowEscalatePort for Port {
        fn escalate(
            &self,
            request: EscalateQuestionRequest,
        ) -> Result<WorkflowEscalateOutcome, PortError> {
            self.seen
                .lock()
                .unwrap()
                .push(serde_json::to_value(request).unwrap());
            Ok(self.outcome.clone())
        }
    }

    fn context(outcome: Value) -> (ToolExecutionContext, Arc<Port>) {
        let port = Arc::new(Port {
            outcome: serde_json::from_value(outcome).unwrap(),
            seen: Mutex::new(Vec::new()),
        });
        let mut context = ToolExecutionContext::new("c", "s", "/w", "/w", CancelToken::new());
        context.trace_context = Some(TraceContext::new("tc"));
        context.workflow_escalate_port = Some(port.clone());
        (context, port)
    }

    /// lanes/t7/submit_escalate_probe.ts, lines `es*`.
    #[test]
    fn the_handler_and_the_entry_match_the_original() {
        let entry = escalate_tool_entry();
        let (answered, port) = context(json!({ "kind": "answered", "answer": "yes", "qid": "q1" }));
        assert_eq!(
            (entry.handler)(&json!({ "question": "q?", "context": "tried" }), &answered).unwrap(),
            json!({"status":"answered","message":"yes","qid":"q1"})
        );
        assert_eq!(
            port.seen.lock().unwrap()[0],
            json!({"toolCallId":"c","question":"q?","context":"tried","trace":{"traceId":"tc"}})
        );
        let (refused, port) =
            context(json!({ "kind": "refused", "reason": "budget_exhausted", "message": "spent" }));
        assert_eq!(
            (entry.handler)(&json!({ "question": "q2" }), &refused).unwrap(),
            json!({"status":"refused","message":"spent","reason":"budget_exhausted"})
        );
        assert_eq!(
            port.seen.lock().unwrap()[0],
            json!({"toolCallId":"c","question":"q2","trace":{"traceId":"tc"}})
        );

        let bare = ToolExecutionContext::new("c", "s", "/w", "/w", CancelToken::new());
        let error = (entry.handler)(&json!({ "question": "q" }), &bare).unwrap_err();
        assert_eq!(error.type_, CoreErrorType::ConfigurationError);
        assert_eq!(
            error.message,
            "Workflow escalate port is not configured for escalate"
        );
        assert_eq!(
            Value::Object(error.context.clone().unwrap()),
            json!({"toolCallId":"c","toolName":"escalate"})
        );

        assert_eq!(
            format_escalate_model_content(
                &json!({ "status": "answered", "message": "yes", "qid": "q1" })
            ),
            "yes"
        );
        assert_eq!(
            format_escalate_model_content(&json!({})),
            "escalate returned an invalid result."
        );
        assert!(
            entry
                .metadata
                .description
                .unwrap()
                .contains("None of those are blocked \u{2014} keep working.\n\nAsk ONE")
        );
    }
}
