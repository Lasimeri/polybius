//! Port of `apps/zcode-cli/packages/core/src/tool/handlers/send-message.ts`: the SendMessage tool,
//! which hands a message to a local agent through `context.subagent_port`
//! (`SubagentPort::send_message`) and tells the model the delivery status.
//!
//! Without a port that implements `send_message` the handler refuses with the original's
//! configuration error, `Subagent port is not configured for SendMessage` (the chat screen has no
//! second agent, so this is what a call does there).
//!
//! Differences: the port's options carry no model (the context's model is the tool model port,
//! not the contracts' `Model`) and no model override (the context has none); the trace is built
//! from the context's trace fields (the context has no `traceContext`). A port error becomes a
//! `tool_execution_failed` error with the port's message (`cancelled` for a cancellation). The
//! formatter cannot fail in the port: an output the output schema rejects (the original's
//! `SendMessageOutputSchema.parse` throws) is given to the model as its JSON text.
//!
//! Every expected value in the tests is pinned by lanes/t3/message_tools_probe.ts.

use std::sync::Arc;

use serde_json::{Map, Value, json};
use zc_contracts::errors::index::{CoreErrorType, CreateCoreErrorOptions, create_core_error};
use zc_contracts::interfaces::session_port::{PortError, RiskLevel};
use zc_contracts::interfaces::subagent_port::{
    SubagentOptionalMethod, SubagentSendMessageOptions, SubagentSendMessageRequest,
};
use zc_contracts::model::index::ModelMessageContent;
use zc_contracts::tools::contract::{
    TimedToolTimeoutPolicy, ToolCancellationCleanup, ToolCancellationPolicy,
    ToolContractDeclaration, ToolDenyPriority, ToolPermissionPatternSource, ToolPermissionSpec,
    ToolResultBudget, ToolResultBudgetPreview, ToolResultBudgetStrategy,
    ToolResultPreviewDirection, ToolSideEffectScope, ToolTimeoutPolicy, ToolTracePolicy,
    ToolTraceRecording, True,
};
use zc_contracts::tools::send_message::{
    SEND_MESSAGE_TOOL_NAME, SendMessageInput, SendMessageOutput, SendMessageStatus,
    send_message_input_json_schema, send_message_input_schema, send_message_output_schema,
};
use zc_contracts::tracing::tracer::TraceContext;

use crate::tool::types::{ToolEntry, ToolError, ToolExecutionContext, ToolMetadata};

/// The model budget of a SendMessage result in bytes.
pub const MAX_SEND_MESSAGE_MODEL_BYTES: i64 = 4096;

/// The provider description (`SEND_MESSAGE_PROVIDER_DESCRIPTION`); its one non-ASCII character
/// is the dash U+2014 of the original.
pub fn send_message_provider_description() -> String {
    [
        "# SendMessage",
        "",
        "Send a message to another agent.",
        "",
        "```json",
        r#"{"to": "agent_<uuid>", "summary": "assign task 1", "message": "start on task #1"}"#,
        "```",
        "",
        "Your plain text output is NOT visible to other agents \u{2014} to communicate, you MUST call this tool. Messages from agents are delivered automatically; you don't check an inbox. Refer to local agents by the `agentId` returned in the Agent spawn result. To resume a completed agent, use its `agentId`; it resumes in the background and you'll be notified when it finishes.",
    ]
    .join("\n")
}

/// `SEND_MESSAGE_TOOL_OUTPUT_SCHEMA`.
fn send_message_tool_output_schema() -> Map<String, Value> {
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

/// The SendMessage handler: the parsed input goes to the port with the call's session, turn,
/// directories and trace; the port's result is the output.
pub fn send_message_handler(
    input: &Value,
    context: &ToolExecutionContext,
) -> Result<Value, ToolError> {
    let parsed = zc_schema::zod3::parse(&send_message_input_schema(), input)
        .map_err(|error| failed(CoreErrorType::InvalidInput, &error.to_string()))?;
    let SendMessageInput {
        to,
        summary,
        message,
    } = serde_json::from_value(parsed)
        .map_err(|error| failed(CoreErrorType::InvalidInput, &error.to_string()))?;
    let Some(port) = context
        .subagent_port
        .as_ref()
        .filter(|port| port.implements(SubagentOptionalMethod::SendMessage))
    else {
        let mut details = Map::new();
        details.insert(
            "toolCallId".to_string(),
            Value::from(context.tool_call_id.as_str()),
        );
        details.insert("toolName".to_string(), Value::from(SEND_MESSAGE_TOOL_NAME));
        return Err(Box::new(create_core_error(
            CoreErrorType::ConfigurationError,
            "Subagent port is not configured for SendMessage",
            Some(CreateCoreErrorOptions {
                context: Some(details),
                recoverable: Some(false),
                ..CreateCoreErrorOptions::default()
            }),
        )));
    };
    let request = SubagentSendMessageRequest {
        session_id: context.session_id.clone(),
        turn_id: context.turn_id.clone(),
        parent_tool_call_id: context.tool_call_id.clone(),
        to,
        summary,
        message,
        working_directory: context.working_directory.clone(),
        workspace_root: context.workspace_root.clone(),
        trace: resolve_tool_trace_context(context),
    };
    let result = port
        .send_message(
            &request,
            &SubagentSendMessageOptions::default(),
            &context.cancel,
        )
        .map_err(|error| match error {
            PortError::Cancelled(_) => failed(CoreErrorType::ToolCancelled, &error.to_string()),
            PortError::Unsupported { method } => failed(
                CoreErrorType::ToolExecutionFailed,
                &format!("{method} is not supported"),
            ),
            other => failed(CoreErrorType::ToolExecutionFailed, &other.to_string()),
        })?;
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

/// `formatSendMessageModelContent`: the output's message when it has one, else the delivery
/// status in a sentence.
pub fn format_send_message_model_content(output: &Value) -> ModelMessageContent {
    let parsed = zc_schema::zod3::parse(&send_message_output_schema(), output)
        .ok()
        .and_then(|value| serde_json::from_value::<SendMessageOutput>(value).ok());
    let Some(result) = parsed else {
        return ModelMessageContent::Text(zc_json::stringify::to_string(output));
    };
    if let Some(message) = result.message.as_deref().filter(|text| !text.is_empty()) {
        return ModelMessageContent::Text(message.to_string());
    }
    let agent = result
        .agent_id
        .as_deref()
        .or(result.task_id.as_deref())
        .unwrap_or("unknown");
    let text = if result.status == SendMessageStatus::Success {
        match result.delivery {
            Some(delivery) => {
                let delivery = serde_json::to_value(delivery)
                    .ok()
                    .and_then(|value| value.as_str().map(str::to_string))
                    .unwrap_or_default();
                format!(
                    "Message {} was {delivery} for local agent {agent}.",
                    result.message_id
                )
            }
            None => format!(
                "Message {} was queued for local agent {agent}.",
                result.message_id
            ),
        }
    } else {
        format!(
            "Message {} failed to send to local agent {agent}: {}.",
            result.message_id,
            result
                .error
                .as_deref()
                .filter(|error| !error.is_empty())
                .unwrap_or("unknown error")
        )
    };
    ModelMessageContent::Text(text)
}

/// The SendMessage entry (`sendMessageToolEntry`).
pub fn send_message_tool_entry() -> ToolEntry {
    ToolEntry {
        declaration: ToolContractDeclaration {
            capability: "Send a short message to a local agent".to_string(),
            execution_mode: None,
            provider_native: None,
            input_schema: send_message_input_json_schema(),
            output_schema: send_message_tool_output_schema(),
            strict: None,
            requires_user_interaction: None,
            permission: ToolPermissionSpec {
                permission: "agent.message.send".to_string(),
                reason: "SendMessage writes a message to a local agent queue".to_string(),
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
                max_inline_bytes: MAX_SEND_MESSAGE_MODEL_BYTES,
                max_model_bytes: MAX_SEND_MESSAGE_MODEL_BYTES,
                strategy: ToolResultBudgetStrategy::Truncate,
                preview: Some(ToolResultBudgetPreview {
                    max_bytes: Some(MAX_SEND_MESSAGE_MODEL_BYTES),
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
                user_visible_message: "SendMessage was cancelled before delivery status returned"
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
            search_hint: Some("send messages to agent teammates".to_string()),
            name: SEND_MESSAGE_TOOL_NAME.to_string(),
            description: Some(send_message_provider_description()),
            model_instructions: None,
            allowed_in_plan_mode: None,
            read_only: false,
            destructive: false,
            concurrent_safe: true,
            requires_user_interaction: None,
            timeout_ms: Some(10_000),
            max_output_bytes: Some(MAX_SEND_MESSAGE_MODEL_BYTES),
            side_effect_scope: ToolSideEffectScope::Session,
            risk_level: RiskLevel::Low,
            needs_approval: false,
            provider_visible: None,
            stop_turn_on_success: None,
            mcp_presentation: None,
        },
        handler: Arc::new(send_message_handler),
        resolve_model_contract: None,
        validate_input: None,
        format_model_content: Some(Arc::new(format_send_message_model_content)),
        resolve_timeout_budget_ms: None,
        runtime_input_schema: Some(send_message_input_schema()),
        runtime_output_schema: Some(send_message_output_schema()),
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
    use super::*;
    use std::sync::Mutex;
    use zc_contracts::interfaces::subagent_port::{
        SubagentLaunchOptions, SubagentLaunchRequest, SubagentRunOptions, SubagentRunRequest,
        SubagentSendMessageResult,
    };
    use zc_contracts::tools::agent::AgentOutput;
    use zc_rt::CancelToken;

    fn context() -> ToolExecutionContext {
        let mut context =
            ToolExecutionContext::new("call_1", "ses_1", "/w/sub", "/w", CancelToken::new());
        context.turn_id = Some("turn_1".to_string());
        context.trace_id = "trace_1".to_string();
        context.span_id = Some("span_1".to_string());
        context
    }

    fn text(content: ModelMessageContent) -> String {
        match content {
            ModelMessageContent::Text(text) => text,
            ModelMessageContent::Blocks(_) => "<blocks>".to_string(),
        }
    }

    /// A port that records the request and answers with a queued delivery (test double; the
    /// screen has no such port).
    struct Recording {
        sends: bool,
        requests: Mutex<Vec<Value>>,
    }

    impl zc_contracts::interfaces::subagent_port::SubagentPort for Recording {
        fn implements(&self, method: SubagentOptionalMethod) -> bool {
            self.sends && method == SubagentOptionalMethod::SendMessage
        }

        fn launch(
            &self,
            _request: &SubagentLaunchRequest,
            _options: &SubagentLaunchOptions,
            _cancel: &CancelToken,
        ) -> Result<AgentOutput, PortError> {
            Err(PortError::Unsupported { method: "launch" })
        }

        fn run(
            &self,
            _request: &SubagentRunRequest,
            _options: &SubagentRunOptions,
            _cancel: &CancelToken,
        ) -> Result<AgentOutput, PortError> {
            Err(PortError::Unsupported { method: "run" })
        }

        fn send_message(
            &self,
            request: &SubagentSendMessageRequest,
            _options: &SubagentSendMessageOptions,
            _cancel: &CancelToken,
        ) -> Result<SubagentSendMessageResult, PortError> {
            self.requests
                .lock()
                .unwrap()
                .push(serde_json::to_value(request).unwrap());
            Ok(serde_json::from_value(json!({"status": "success", "messageId": "msg_1", "delivery": "queued", "agentId": "agent_1"})).unwrap())
        }
    }

    /// `send no port`, `send port without method`, `send with port`, `send request`.
    #[test]
    fn send_message_refuses_without_a_port_and_hands_the_message_to_one() {
        let input = json!({"to": "agent_1", "summary": "s", "message": "m"});
        let entry = send_message_tool_entry();
        let error = (entry.handler)(&input, &context()).unwrap_err();
        assert_eq!(
            (error.type_, error.message.as_str(), error.recoverable),
            (
                CoreErrorType::ConfigurationError,
                "Subagent port is not configured for SendMessage",
                false
            )
        );
        let mut without = context();
        without.subagent_port = Some(Arc::new(Recording {
            sends: false,
            requests: Mutex::new(Vec::new()),
        }));
        let error = (entry.handler)(&input, &without).unwrap_err();
        assert_eq!(
            error.message,
            "Subagent port is not configured for SendMessage"
        );
        let port = Arc::new(Recording {
            sends: true,
            requests: Mutex::new(Vec::new()),
        });
        let mut with = context();
        with.subagent_port = Some(port.clone());
        let output = (entry.handler)(&input, &with).unwrap();
        assert_eq!(
            output,
            json!({"status": "success", "messageId": "msg_1", "delivery": "queued", "agentId": "agent_1"})
        );
        assert_eq!(
            text(format_send_message_model_content(&output)),
            "Message msg_1 was queued for local agent agent_1."
        );
        let request = port.requests.lock().unwrap()[0].clone();
        assert_eq!(
            request,
            json!({"sessionId": "ses_1", "turnId": "turn_1", "parentToolCallId": "call_1", "to": "agent_1", "summary": "s", "message": "m", "workingDirectory": "/w/sub", "workspaceRoot": "/w", "trace": {"traceId": "trace_1", "spanId": "span_1", "sessionId": "ses_1", "turnId": "turn_1"}})
        );
    }

    /// `send format ...`.
    #[test]
    fn the_model_texts_are_the_originals() {
        let cases = [
            (
                json!({"status": "success", "messageId": "m1", "message": "Delivered."}),
                "Delivered.",
            ),
            (
                json!({"status": "success", "messageId": "m1", "message": "", "delivery": "queued", "agentId": "agent_1"}),
                "Message m1 was queued for local agent agent_1.",
            ),
            (
                json!({"status": "success", "messageId": "m1", "delivery": "steered", "agentId": "agent_1"}),
                "Message m1 was steered for local agent agent_1.",
            ),
            (
                json!({"status": "success", "messageId": "m1", "delivery": "resumed_background", "taskId": "task_1"}),
                "Message m1 was resumed_background for local agent task_1.",
            ),
            (
                json!({"status": "success", "messageId": "m1"}),
                "Message m1 was queued for local agent unknown.",
            ),
            (
                json!({"status": "failed", "messageId": "m1", "agentId": "agent_1", "error": "agent is gone"}),
                "Message m1 failed to send to local agent agent_1: agent is gone.",
            ),
            (
                json!({"status": "failed", "messageId": "m1"}),
                "Message m1 failed to send to local agent unknown: unknown error.",
            ),
            (
                json!({"status": "failed", "messageId": "m1", "message": "No such agent."}),
                "No such agent.",
            ),
        ];
        for (output, expected) in cases {
            assert_eq!(
                text(format_send_message_model_content(&output)),
                expected,
                "{output}"
            );
        }
        let description = send_message_provider_description();
        assert_eq!(
            description
                .chars()
                .filter(|c| !c.is_ascii())
                .map(|c| c as u32)
                .collect::<Vec<_>>(),
            [0x2014]
        );
    }
}
