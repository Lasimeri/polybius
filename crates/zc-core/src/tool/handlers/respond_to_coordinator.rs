//! Port of `apps/zcode-cli/packages/core/src/tool/handlers/respond-to-coordinator.ts`: the
//! RespondToCoordinator tool, a subagent's channel to the coordinator that started it. The handler
//! hands the response to `context.coordinator_response_port` (bound to the child's identity, see
//! `crate::subagent::coordinator_response`) and tells the child's model that it was queued.
//!
//! Only a subagent's calls carry the port; without it, or outside a subagent's runtime scope, the
//! handler refuses with the original's configuration error `Coordinator response port is not
//! configured for RespondToCoordinator`.
//!
//! Differences: the trace is built from the context's trace fields (the context has no
//! `traceContext`, as in SendMessage). The formatter cannot fail in the port: an output the output
//! schema rejects (the original's `RespondToCoordinatorOutputSchema.parse` throws) is given to the
//! model as its JSON text.
//!
//! Every expected value in the tests is pinned by lanes/t3/respond_probe.ts.

use std::sync::Arc;

use serde_json::{Map, Value, json};
use zc_contracts::errors::index::{CoreErrorType, CreateCoreErrorOptions, create_core_error};
use zc_contracts::interfaces::coordinator_response_port::CoordinatorResponseRequest;
use zc_contracts::interfaces::session_port::RiskLevel;
use zc_contracts::model::index::ModelMessageContent;
use zc_contracts::tools::contract::{
    TimedToolTimeoutPolicy, ToolCancellationCleanup, ToolCancellationPolicy,
    ToolContractDeclaration, ToolDenyPriority, ToolPermissionPatternSource, ToolPermissionSpec,
    ToolResultBudget, ToolResultBudgetPreview, ToolResultBudgetStrategy,
    ToolResultPreviewDirection, ToolSideEffectScope, ToolTimeoutPolicy, ToolTracePolicy,
    ToolTraceRecording, True,
};
use zc_contracts::tools::respond_to_coordinator::{
    RESPOND_TO_COORDINATOR_TOOL_NAME, RespondToCoordinatorInput, RespondToCoordinatorOutput,
    RespondToCoordinatorStatus, respond_to_coordinator_input_json_schema,
    respond_to_coordinator_input_schema, respond_to_coordinator_output_schema,
};
use zc_contracts::tracing::tracer::TraceContext;

use crate::tool::types::{
    ToolEntry, ToolError, ToolExecutionContext, ToolMetadata, ToolRuntimeScope,
};

/// The model budget of a RespondToCoordinator result in bytes.
pub const MAX_RESPOND_TO_COORDINATOR_MODEL_BYTES: i64 = 4096;

/// What the child reads after every response: go on unless the coordinator said otherwise.
const CONTINUATION: &str =
    "Continue the current task unless the coordinator explicitly changed or ended it.";

/// The configuration error of a call without the port.
pub const RESPOND_TO_COORDINATOR_NOT_CONFIGURED: &str =
    "Coordinator response port is not configured for RespondToCoordinator";

/// `RESPOND_TO_COORDINATOR_PROVIDER_OUTPUT_SCHEMA`.
fn provider_output_schema() -> Map<String, Value> {
    match json!({
        "$schema": "https://json-schema.org/draft/2020-12/schema",
        "type": "object",
        "properties": {
            "success": { "type": "boolean" },
            "message": { "type": "string" },
        },
        "required": ["success", "message"],
        "additionalProperties": false,
    }) {
        Value::Object(map) => map,
        _ => Map::new(),
    }
}

fn failed(type_: CoreErrorType, message: &str) -> ToolError {
    Box::new(create_core_error(type_, message, None))
}

/// The RespondToCoordinator handler: a subagent's response goes to its coordinator's queue.
pub fn respond_to_coordinator_handler(
    input: &Value,
    context: &ToolExecutionContext,
) -> Result<Value, ToolError> {
    let parsed = zc_schema::zod3::parse(&respond_to_coordinator_input_schema(), input)
        .map_err(|error| failed(CoreErrorType::InvalidInput, &error.to_string()))?;
    let RespondToCoordinatorInput { summary, message } = serde_json::from_value(parsed)
        .map_err(|error| failed(CoreErrorType::InvalidInput, &error.to_string()))?;
    let port = context
        .coordinator_response_port
        .as_ref()
        .filter(|_| context.runtime_scope == Some(ToolRuntimeScope::Subagent));
    let Some(port) = port else {
        let mut details = Map::new();
        details.insert(
            "toolCallId".to_string(),
            Value::from(context.tool_call_id.as_str()),
        );
        details.insert(
            "toolName".to_string(),
            Value::from(RESPOND_TO_COORDINATOR_TOOL_NAME),
        );
        return Err(Box::new(create_core_error(
            CoreErrorType::ConfigurationError,
            RESPOND_TO_COORDINATOR_NOT_CONFIGURED,
            Some(CreateCoreErrorOptions {
                context: Some(details),
                recoverable: Some(false),
                ..CreateCoreErrorOptions::default()
            }),
        )));
    };
    let result = port.respond(CoordinatorResponseRequest {
        child_tool_call_id: context.tool_call_id.clone(),
        summary,
        message,
        trace: resolve_tool_trace_context(context),
    });
    serde_json::to_value(result)
        .map_err(|error| failed(CoreErrorType::ToolExecutionFailed, &error.to_string()))
}

/// `resolveToolTraceContext`: the call's trace fields.
fn resolve_tool_trace_context(context: &ToolExecutionContext) -> TraceContext {
    TraceContext {
        trace_id: context.trace_id.clone(),
        query_id: None,
        span_id: context.span_id.clone(),
        parent_span_id: context.parent_span_id.clone(),
        parent_id: None,
        session_id: Some(context.session_id.clone()),
        turn_id: context.turn_id.clone(),
        attributes: None,
    }
}

/// `formatRespondToCoordinatorModelContent`: the delivery status with the continuation guidance
/// (before the failure's details, which have no length limit and could be cut by the budget).
pub fn format_respond_to_coordinator_model_content(output: &Value) -> ModelMessageContent {
    let parsed = zc_schema::zod3::parse(&respond_to_coordinator_output_schema(), output)
        .ok()
        .and_then(|value| serde_json::from_value::<RespondToCoordinatorOutput>(value).ok());
    let Some(result) = parsed else {
        return ModelMessageContent::Text(zc_json::stringify::to_string(output));
    };
    let text = if result.status == RespondToCoordinatorStatus::Success {
        format!(
            "Response {} was queued for the coordinator. {CONTINUATION}",
            result.response_id
        )
    } else {
        format!(
            "Response {} failed to queue for the coordinator. {CONTINUATION} Failure: {}.",
            result.response_id,
            result.error.as_deref().unwrap_or(&result.message)
        )
    };
    ModelMessageContent::Text(text)
}

/// The original's six usage lines.
fn model_instructions() -> Vec<String> {
    [
        "When you receive \"The coordinator sent a message while you were working:\" (or the legacy \"Message from coordinator:\" prefix), use this tool to answer it.",
        "Use this tool for a concise response or progress update to the coordinator.",
        "When replying while work remains, do not use assistant text as the reply.",
        "Place this call before or alongside the next work tool call when possible.",
        CONTINUATION,
        "Do not use this tool as a substitute for the final task result.",
    ]
    .into_iter()
    .map(str::to_string)
    .collect()
}

/// The RespondToCoordinator entry (`respondToCoordinatorToolEntry`).
pub fn respond_to_coordinator_tool_entry() -> ToolEntry {
    ToolEntry {
        declaration: ToolContractDeclaration {
            capability: "Respond to the coordinator that owns this subagent".to_string(),
            execution_mode: None,
            provider_native: None,
            input_schema: respond_to_coordinator_input_json_schema(),
            output_schema: provider_output_schema(),
            strict: None,
            requires_user_interaction: None,
            permission: ToolPermissionSpec {
                permission: "agent.message.respond".to_string(),
                reason: "RespondToCoordinator writes a message to the parent runtime queue"
                    .to_string(),
                risk_level: RiskLevel::Low,
                side_effect_scope: ToolSideEffectScope::Session,
                needs_approval: false,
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
                max_inline_bytes: MAX_RESPOND_TO_COORDINATOR_MODEL_BYTES,
                max_model_bytes: MAX_RESPOND_TO_COORDINATOR_MODEL_BYTES,
                strategy: ToolResultBudgetStrategy::Truncate,
                preview: Some(ToolResultBudgetPreview {
                    max_bytes: Some(MAX_RESPOND_TO_COORDINATOR_MODEL_BYTES),
                    max_lines: None,
                    direction: Some(ToolResultPreviewDirection::Head),
                }),
                artifact: None,
            },
            timeout: ToolTimeoutPolicy::Timed {
                explicit_kind: false,
                policy: TimedToolTimeoutPolicy {
                    default_ms: 10_000,
                    max_ms: Some(10_000),
                    allow_call_override: false,
                    cleanup_grace_ms: None,
                },
            },
            cancellation: ToolCancellationPolicy {
                supported: true,
                cleanup: ToolCancellationCleanup::None,
                user_visible_message:
                    "RespondToCoordinator was cancelled before delivery status returned".to_string(),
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
            name: RESPOND_TO_COORDINATOR_TOOL_NAME.to_string(),
            description: Some("Respond to the coordinator that owns this subagent.".to_string()),
            model_instructions: Some(model_instructions()),
            allowed_in_plan_mode: Some(true),
            read_only: false,
            destructive: false,
            concurrent_safe: true,
            requires_user_interaction: None,
            timeout_ms: Some(10_000),
            max_output_bytes: Some(MAX_RESPOND_TO_COORDINATOR_MODEL_BYTES),
            side_effect_scope: ToolSideEffectScope::Session,
            risk_level: RiskLevel::Low,
            needs_approval: false,
            provider_visible: None,
            stop_turn_on_success: None,
            mcp_presentation: None,
        },
        handler: Arc::new(respond_to_coordinator_handler),
        resolve_model_contract: None,
        validate_input: None,
        format_model_content: Some(Arc::new(format_respond_to_coordinator_model_content)),
        resolve_timeout_budget_ms: None,
        runtime_input_schema: Some(respond_to_coordinator_input_schema()),
        runtime_output_schema: Some(respond_to_coordinator_output_schema()),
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
    use std::sync::Mutex;

    use zc_contracts::interfaces::coordinator_response_port::{
        CoordinatorResponsePort, CoordinatorResponseResult, CoordinatorResponseStatus,
    };
    use zc_rt::CancelToken;

    use super::*;
    use crate::tool::registry::tool_description_for_provider;

    fn context() -> ToolExecutionContext {
        let mut context =
            ToolExecutionContext::new("child_r", "ses_child", "/w", "/w", CancelToken::new());
        context.trace_id = "trace_1".to_string();
        context
    }

    fn text(content: ModelMessageContent) -> String {
        match content {
            ModelMessageContent::Text(text) => text,
            ModelMessageContent::Blocks(_) => "<blocks>".to_string(),
        }
    }

    /// A port that records the request and answers with a queued response (test double).
    #[derive(Default)]
    struct Recording(Mutex<Vec<CoordinatorResponseRequest>>);

    impl CoordinatorResponsePort for Recording {
        fn respond(&self, request: CoordinatorResponseRequest) -> CoordinatorResponseResult {
            self.0.lock().unwrap().push(request);
            CoordinatorResponseResult {
                status: CoordinatorResponseStatus::Success,
                response_id: "response_1".to_string(),
                message: "Response was queued for the coordinator.".to_string(),
                error: None,
            }
        }
    }

    #[test]
    fn the_definition_is_the_originals() {
        // respond_probe.ts `F.child.respondTool`: description, input schema, budgets.
        let entry = respond_to_coordinator_tool_entry();
        assert_eq!(
            tool_description_for_provider(&entry.metadata).as_deref(),
            Some(
                "Respond to the coordinator that owns this subagent.\n\nUsage:\n- When you receive \"The coordinator sent a message while you were working:\" (or the legacy \"Message from coordinator:\" prefix), use this tool to answer it.\n- Use this tool for a concise response or progress update to the coordinator.\n- When replying while work remains, do not use assistant text as the reply.\n- Place this call before or alongside the next work tool call when possible.\n- Continue the current task unless the coordinator explicitly changed or ended it.\n- Do not use this tool as a substitute for the final task result."
            )
        );
        assert_eq!(
            zc_json::stringify::to_string(&Value::Object(entry.declaration.input_schema.clone())),
            r##"{"type":"object","properties":{"summary":{"type":"string","minLength":1,"maxLength":200,"description":"Short summary of the response."},"message":{"type":"string","minLength":1,"maxLength":20000,"description":"Response or progress update for the coordinator."}},"required":["summary","message"],"additionalProperties":false,"$schema":"https://json-schema.org/draft/2020-12/schema"}"##
        );
        assert_eq!(
            zc_json::stringify::to_string(&Value::Object(entry.declaration.output_schema.clone())),
            r##"{"$schema":"https://json-schema.org/draft/2020-12/schema","type":"object","properties":{"success":{"type":"boolean"},"message":{"type":"string"}},"required":["success","message"],"additionalProperties":false}"##
        );
        assert_eq!(entry.metadata.max_output_bytes, Some(4096));
        assert_eq!(entry.metadata.timeout_ms, Some(10_000));
        assert!(entry.metadata.concurrent_safe && !entry.metadata.needs_approval);
        assert_eq!(
            entry.declaration.permission.permission,
            "agent.message.respond"
        );
    }

    #[test]
    fn a_subagents_response_goes_to_the_port_and_the_child_reads_that_it_was_queued() {
        let input = json!({"summary": "Halfway", "message": "Found <two> files & more."});
        let entry = respond_to_coordinator_tool_entry();
        // respond_texts_probe.ts `refuse.none`, `refuse.scopeOnly`, `refuse.portOnly`.
        let port = Arc::new(Recording::default());
        let mut main = context();
        main.coordinator_response_port = Some(port.clone());
        let mut scope_only = context();
        scope_only.runtime_scope = Some(ToolRuntimeScope::Subagent);
        for refused in [context(), scope_only, main.clone()] {
            let error = (entry.handler)(&input, &refused).unwrap_err();
            assert_eq!(
                (error.type_, error.message.as_str(), error.recoverable),
                (
                    CoreErrorType::ConfigurationError,
                    RESPOND_TO_COORDINATOR_NOT_CONFIGURED,
                    false
                )
            );
            assert_eq!(
                error
                    .context
                    .as_ref()
                    .map(|details| Value::Object(details.clone())),
                Some(json!({"toolCallId": "child_r", "toolName": "RespondToCoordinator"}))
            );
        }
        assert!(port.0.lock().unwrap().is_empty());

        let mut child = main.clone();
        child.runtime_scope = Some(ToolRuntimeScope::Subagent);
        let output = (entry.handler)(&input, &child).unwrap();
        let requests = port.0.lock().unwrap().clone();
        assert_eq!(requests.len(), 1);
        assert_eq!(
            (
                requests[0].child_tool_call_id.as_str(),
                requests[0].summary.as_str(),
                requests[0].message.as_str(),
                requests[0].trace.session_id.as_deref(),
            ),
            (
                "child_r",
                "Halfway",
                "Found <two> files & more.",
                Some("ses_child")
            )
        );
        // respond_probe.ts `F.child.2.tail` (`<RESPONSE>` is the port's id).
        let format = entry.format_model_content.as_ref().unwrap();
        assert_eq!(
            text(format(&output)),
            "Response response_1 was queued for the coordinator. Continue the current task unless the coordinator explicitly changed or ended it."
        );
        // respond_texts_probe.ts `fmt.failed.error`, `fmt.failed.noError`.
        assert_eq!(
            text(format(
                &json!({"status": "failed", "responseId": "response_2", "message": "Response could not be queued for the coordinator.", "error": "queue closed"})
            )),
            "Response response_2 failed to queue for the coordinator. Continue the current task unless the coordinator explicitly changed or ended it. Failure: queue closed."
        );
        assert_eq!(
            text(format(
                &json!({"status": "failed", "responseId": "response_3", "message": "Response could not be queued for the coordinator."})
            )),
            "Response response_3 failed to queue for the coordinator. Continue the current task unless the coordinator explicitly changed or ended it. Failure: Response could not be queued for the coordinator.."
        );
    }
}
