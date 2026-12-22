//! Port of `apps/zcode-cli/packages/core/src/tool/handlers/submit-result.ts` (186 lines): the
//! tool a workflow actor (a child runtime) submits its ask's structured terminal result with.
//! The handler hands the result to the injected `WorkflowSubmitPort` and waits for the engine's
//! verdict: accept returns the success output (the executor ends the turn on it,
//! `stopTurnOnSuccess`); reject returns a `ToolHandlerFailure` with the violations, an error
//! tool result without turn control, so the model repairs and retries in the same session. The
//! per-ask schema is not in the declaration (frozen-tool cache invariant); the engine checks it
//! on the port side.
//!
//! Differences:
//! - A failed input `parse` is a `tool_execution_failed` `CoreError` with the schema error's
//!   message; a failed port call is a `tool_execution_failed` `CoreError` with the port error's
//!   message (the original lets the thrown value through to the executor).

use std::sync::Arc;

use serde_json::{Map, Value};
use zc_contracts::errors::index::{CoreErrorType, CreateCoreErrorOptions, create_core_error};
use zc_contracts::interfaces::session_port::{PortError, RiskLevel};
use zc_contracts::interfaces::workflow_submit_port::{
    SubmitResultRequest, SubmitVerdict, SubmitViolation,
};
use zc_contracts::model::index::{JsonSchema, ModelMessageContent};
use zc_contracts::tools::contract::{
    NoToolTimeoutPolicy, ToolCancellationCleanup, ToolCancellationPolicy, ToolContractDeclaration,
    ToolDenyPriority, ToolPermissionPatternSource, ToolPermissionSpec, ToolResultBudget,
    ToolResultBudgetPreview, ToolResultBudgetStrategy, ToolResultPreviewDirection,
    ToolSideEffectScope, ToolTimeoutPolicy, ToolTracePolicy, ToolTraceRecording, True,
};
use zc_contracts::tools::submit_result::{
    SUBMIT_RESULT_TOOL_NAME, SubmitResultInput, SubmitResultOutput, SubmitResultStatus,
    submit_result_input_json_schema, submit_result_input_schema, submit_result_output_json_schema,
    submit_result_output_schema, typed_submit_result_input_schema,
};
use zc_contracts::tracing::tracer::TraceContext;
use zc_json::Maybe;

use crate::tool::types::{
    ToolEntry, ToolError, ToolExecutionContext, ToolHandlerFailure, ToolMetadata,
};

const MAX_SUBMIT_RESULT_MODEL_BYTES: i64 = 16_000;

/// The error code a rejection's violation list is normalised to (the error tool result's code).
const SUBMIT_RESULT_REJECTED_ERROR_CODE: i64 = 1;

/// A rejected port call. The original lets the thrown `Error` through; the executor reports
/// its `name` as `type` and its `message` (lanes/t7/port_error_probe.ts). The Rust handler
/// carries it as a foreign thrown value; the JavaScript `stack` cannot exist and is left out.
fn port_failure(error: PortError) -> ToolError {
    match error {
        PortError::Cancelled(_) => Box::new(create_core_error(
            CoreErrorType::ToolCancelled,
            "This operation was aborted",
            None::<CreateCoreErrorOptions>,
        )),
        PortError::Unsupported { method } => failed(&format!("{method} is not supported")),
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

/// `submitResultHandler`.
fn submit_result_handler(
    input: &Value,
    context: &ToolExecutionContext,
) -> Result<Value, ToolError> {
    let parsed_value = zc_schema::zod3::parse(&submit_result_input_schema(), input)
        .map_err(|error| failed(&error.to_string()))?;
    let _: SubmitResultInput =
        serde_json::from_value(parsed_value.clone()).map_err(|error| failed(&error.to_string()))?;
    // `parsed.result` as the original reads it: `SubmitResultInput.result` is an `Option`, which
    // folds a present `null` into `None`, so the key is read from the parsed object itself.
    let result = match parsed_value.get("result") {
        None => Maybe::Absent,
        Some(Value::Null) => Maybe::Null,
        Some(value) => Maybe::Value(value.clone()),
    };

    // The gate is the port's presence, not runtimeScope: a workflow actor is a
    // "workflow_child" task whose runtimeScope is "main" today.
    let Some(port) = context.workflow_submit_port.as_ref() else {
        let mut details = Map::new();
        details.insert(
            "toolCallId".to_string(),
            Value::String(context.tool_call_id.clone()),
        );
        details.insert(
            "toolName".to_string(),
            Value::String(SUBMIT_RESULT_TOOL_NAME.to_string()),
        );
        return Err(Box::new(create_core_error(
            CoreErrorType::ConfigurationError,
            "Workflow submit port is not configured for submit_result",
            Some(CreateCoreErrorOptions {
                cause: None,
                context: Some(details),
                recoverable: Some(false),
                retryable: None,
            }),
        )));
    };

    let verdict = port
        .respond(SubmitResultRequest {
            tool_call_id: context.tool_call_id.clone(),
            result,
            trace: resolve_tool_trace_context(context),
        })
        .map_err(port_failure)?;

    match verdict {
        SubmitVerdict::Accepted => serde_json::to_value(SubmitResultOutput {
            status: SubmitResultStatus::Accepted,
        })
        .map_err(|error| failed(&error.to_string())),
        // A ToolHandlerFailure: the call runner turns it into an error tool result, the
        // violation list survives as model content, and the loop continues.
        SubmitVerdict::Rejected { violations } => {
            serde_json::to_value(submit_result_rejection(&violations))
                .map_err(|error| failed(&error.to_string()))
        }
    }
}

/// `createSubmitResultToolEntry(resultSchema?)`. Without a schema: the generic declaration
/// (`result` is any JSON, the per-ask schema comes with the ask's epilogue). With a schema: the
/// typed declaration of a dwf mono subagent (frozen for that actor, so the cache prefix holds),
/// marked `strict`. Handler, permission, concurrency, terminal semantics and budget are the same.
pub fn create_submit_result_tool_entry(result_schema: Option<JsonSchema>) -> ToolEntry {
    let typed = result_schema.is_some();
    ToolEntry {
        declaration: ToolContractDeclaration {
            capability: "Submit the structured terminal result for a workflow subagent's ask"
                .to_string(),
            execution_mode: None,
            provider_native: None,
            input_schema: match &result_schema {
                Some(schema) => typed_submit_result_input_schema(schema),
                None => submit_result_input_json_schema(),
            },
            output_schema: submit_result_output_json_schema(),
            strict: if typed { Some(true) } else { None },
            requires_user_interaction: None,
            permission: ToolPermissionSpec {
                permission: "workflow.submitResult".to_string(),
                reason:
                    "submit_result delivers the subagent's terminal result to the workflow engine"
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
                max_inline_bytes: MAX_SUBMIT_RESULT_MODEL_BYTES,
                max_model_bytes: MAX_SUBMIT_RESULT_MODEL_BYTES,
                strategy: ToolResultBudgetStrategy::Truncate,
                preview: Some(ToolResultBudgetPreview {
                    max_bytes: Some(MAX_SUBMIT_RESULT_MODEL_BYTES),
                    max_lines: None,
                    direction: Some(ToolResultPreviewDirection::Head),
                }),
                artifact: None,
            },
            // The engine's verdict may take arbitrarily long: no wall-clock timeout; abort
            // cancels the call.
            timeout: ToolTimeoutPolicy::None(NoToolTimeoutPolicy {}),
            cancellation: ToolCancellationPolicy {
                supported: true,
                cleanup: ToolCancellationCleanup::None,
                user_visible_message:
                    "submit_result was cancelled before the engine returned a verdict".to_string(),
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
            name: SUBMIT_RESULT_TOOL_NAME.to_string(),
            description: Some(if typed {
                "Submit the structured result for the current ask. The `result` argument must match this tool's schema.".to_string()
            } else {
                "Submit the structured result for the current ask. The required JSON shape is described in the ask instructions.".to_string()
            }),
            model_instructions: None,
            allowed_in_plan_mode: None,
            read_only: false,
            destructive: false,
            // A serial group of its own: siblings scheduled after a valid submit get the
            // synthetic ToolCancelled, earlier ones finish first.
            concurrent_safe: false,
            requires_user_interaction: None,
            timeout_ms: None,
            max_output_bytes: Some(MAX_SUBMIT_RESULT_MODEL_BYTES),
            side_effect_scope: ToolSideEffectScope::Session,
            risk_level: RiskLevel::Low,
            needs_approval: false,
            provider_visible: None,
            // The terminal tool: an accepted submit is a success and ends the actor's turn.
            stop_turn_on_success: Some(true),
            mcp_presentation: None,
        },
        handler: Arc::new(submit_result_handler),
        resolve_model_contract: None,
        validate_input: None,
        format_model_content: Some(Arc::new(|output: &Value| {
            ModelMessageContent::Text(format_submit_result_model_content(output))
        })),
        resolve_timeout_budget_ms: None,
        // The runtime check is the same for both (result is any JSON).
        runtime_input_schema: Some(submit_result_input_schema()),
        runtime_output_schema: Some(submit_result_output_schema()),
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

/// `submitResultToolEntry`: the generic declaration (the one in the built-in list).
pub fn submit_result_tool_entry() -> ToolEntry {
    create_submit_result_tool_entry(None)
}

/// `submitResultRejection(violations)`.
fn submit_result_rejection(violations: &[SubmitViolation]) -> ToolHandlerFailure {
    ToolHandlerFailure {
        result: false,
        error_code: SUBMIT_RESULT_REJECTED_ERROR_CODE,
        message: format_submit_violations(violations),
    }
}

/// `formatSubmitViolations`: one line per violation, `<path>: expected <expected>, got <got>`,
/// the same format as the dynamic-workflow synthesis side.
fn format_submit_violations(violations: &[SubmitViolation]) -> String {
    let header = "The submitted result does not match the required schema:";
    if violations.is_empty() {
        return format!("{header}\n(no details provided)");
    }
    let mut lines = vec![header.to_string()];
    lines.extend(violations.iter().map(|violation| {
        format!(
            "{}: expected {}, got {}",
            violation.path, violation.expected, violation.got
        )
    }));
    lines.join("\n")
}

/// `formatSubmitResultModelContent`.
fn format_submit_result_model_content(output: &Value) -> String {
    if zc_schema::zod3::parse(&submit_result_output_schema(), output).is_err() {
        return "submit_result returned an invalid result.".to_string();
    }
    "The result was accepted.".to_string()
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
    use zc_contracts::interfaces::workflow_submit_port::WorkflowSubmitPort;
    use zc_rt::CancelToken;

    use super::*;

    struct Port {
        verdict: SubmitVerdict,
        seen: Mutex<Vec<Value>>,
    }

    impl WorkflowSubmitPort for Port {
        fn respond(&self, request: SubmitResultRequest) -> Result<SubmitVerdict, PortError> {
            self.seen
                .lock()
                .unwrap()
                .push(serde_json::to_value(request).unwrap());
            Ok(self.verdict.clone())
        }
    }

    fn context(verdict: Value) -> (ToolExecutionContext, Arc<Port>) {
        let port = Arc::new(Port {
            verdict: serde_json::from_value(verdict).unwrap(),
            seen: Mutex::new(Vec::new()),
        });
        let mut context = ToolExecutionContext::new("c", "s", "/w", "/w", CancelToken::new());
        context.trace_id = "t".to_string();
        context.span_id = Some("sp".to_string());
        context.turn_id = Some("u".to_string());
        context.workflow_submit_port = Some(port.clone());
        (context, port)
    }

    struct DownPort;

    impl WorkflowSubmitPort for DownPort {
        fn respond(&self, _request: SubmitResultRequest) -> Result<SubmitVerdict, PortError> {
            Err(PortError::Failed {
                name: "Error".to_string(),
                message: "port down".to_string(),
            })
        }
    }

    /// lanes/t7/port_error_probe.ts, line `handler`: the handler lets the port's own
    /// `Error` through (`name` "Error", message "port down"); here it is the foreign thrown
    /// value the call runner rethrows (the executor's whole result is pinned in
    /// executor/impl_.rs, `a_foreign_thrown_port_error_keeps_its_name`).
    #[test]
    fn a_failed_port_call_throws_the_port_error() {
        let mut context = ToolExecutionContext::new("c", "s", "/w", "/w", CancelToken::new());
        context.workflow_submit_port = Some(Arc::new(DownPort));
        let error =
            (submit_result_tool_entry().handler)(&json!({ "result": 1 }), &context).unwrap_err();
        let thrown = crate::tool::types::foreign_thrown_of(&error).expect("a foreign thrown value");
        assert_eq!(thrown.name(), "Error");
        assert_eq!(thrown.message(), "port down");
    }

    /// lanes/t7/submit_escalate_probe.ts, lines `sr*`.
    #[test]
    fn the_handler_and_the_entries_match_the_original() {
        let entry = submit_result_tool_entry();
        let (accept, port) = context(json!({ "accept": true }));
        assert_eq!(
            (entry.handler)(&json!({ "result": { "a": 1 } }), &accept).unwrap(),
            json!({"status":"accepted"})
        );
        assert_eq!(
            port.seen.lock().unwrap()[0],
            json!({"toolCallId":"c","result":{"a":1},"trace":{"traceId":"t","spanId":"sp","sessionId":"s","turnId":"u"}})
        );
        let (reject, _) = context(
            json!({ "accept": false, "violations": [{ "path": "$.a", "expected": "string", "got": "number" }, { "path": "$", "expected": "object", "got": "array" }] }),
        );
        assert_eq!(
            (entry.handler)(&json!({ "result": 2 }), &reject).unwrap(),
            json!({"result":false,"errorCode":1,"message":"The submitted result does not match the required schema:\n$.a: expected string, got number\n$: expected object, got array"})
        );
        // Probe line `srRejectEmpty`: the input `{}`.
        let (empty, port) = context(json!({ "accept": false, "violations": [] }));
        assert_eq!(
            (entry.handler)(&json!({}), &empty).unwrap(),
            json!({"result":false,"errorCode":1,"message":"The submitted result does not match the required schema:\n(no details provided)"})
        );
        // `srSeen[2]`: no `result` key.
        assert_eq!(
            port.seen.lock().unwrap()[0],
            json!({"toolCallId":"c","trace":{"traceId":"t","spanId":"sp","sessionId":"s","turnId":"u"}})
        );
        // `srNullResult` and `srSeen[3]`: a present `null` stays `null`.
        let (null, port) = context(json!({ "accept": true }));
        assert_eq!(
            (entry.handler)(&json!({ "result": null }), &null).unwrap(),
            json!({"status":"accepted"})
        );
        assert_eq!(
            port.seen.lock().unwrap()[0],
            json!({"toolCallId":"c","result":null,"trace":{"traceId":"t","spanId":"sp","sessionId":"s","turnId":"u"}})
        );

        let bare = ToolExecutionContext::new("c", "s", "/w", "/w", CancelToken::new());
        let error = (entry.handler)(&json!({ "result": 1 }), &bare).unwrap_err();
        assert_eq!(error.type_, CoreErrorType::ConfigurationError);
        assert_eq!(
            error.message,
            "Workflow submit port is not configured for submit_result"
        );
        assert_eq!(
            Value::Object(error.context.clone().unwrap()),
            json!({"toolCallId":"c","toolName":"submit_result"})
        );
        assert!(!error.recoverable);

        assert_eq!(
            format_submit_result_model_content(&json!({ "status": "accepted" })),
            "The result was accepted."
        );
        assert_eq!(
            format_submit_result_model_content(&json!({ "status": "x" })),
            "submit_result returned an invalid result."
        );
        assert_eq!(entry.declaration.strict, None);
        assert_eq!(entry.metadata.stop_turn_on_success, Some(true));

        let schema = json!({ "type": "object", "properties": { "n": { "type": "number" } } });
        let typed = create_submit_result_tool_entry(Some(schema.as_object().unwrap().clone()));
        assert_eq!(typed.declaration.strict, Some(true));
        assert_eq!(
            Value::Object(typed.declaration.input_schema.clone()),
            json!({"type":"object","properties":{"result":{"description":"The structured result for this ask.","type":"object","properties":{"n":{"type":"number"}}}},"required":["result"],"additionalProperties":false,"$schema":"https://json-schema.org/draft/2020-12/schema"})
        );
        assert_eq!(
            typed.metadata.description.as_deref(),
            Some(
                "Submit the structured result for the current ask. The `result` argument must match this tool's schema."
            )
        );
    }
}
