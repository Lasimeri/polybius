//! Port of `apps/zcode-cli/packages/core/src/tool/handlers/reply-to-channel.ts`: the
//! ReplyToChannel tool, an extra reply into the bot conversation (Feishu/Lark) the task came from,
//! through `context.topic_resource_port` (`TopicResourcePort::reply`).
//!
//! The reply is bound to the user message that started the call: the one assistant message that
//! holds this call's tool part names its parent, and that parent (a user message that is not
//! synthetic) carries the trusted `sourceCommandId` in its `conversationInputIntent` (or, when
//! that key is absent, its `inputIntent`). Without a session store or a port that implements
//! `reply` the handler refuses with the original's `Channel reply is unavailable` (the chat screen
//! has no channel, so this is what a call does there).
//!
//! Differences: the original throws plain `Error`s (`type` `Error` in the result); the port's
//! errors are `tool_execution_failed` with the same messages (the model reads only the message).
//! A cancellation before the store or the port is asked is `tool_cancelled` with the abort text
//! `The operation was aborted.` (the executor shows the entry's cancellation text either way).
//! The reply carries no trace (the context has no `traceContext`; the original passes it, and it
//! is absent on a context without one). The output schema is the tool JSON Schema of
//! `channel_reply_result_schema` (the original's `z.toJSONSchema`; not sent to the model).
//!
//! Every expected value in the tests is pinned by lanes/t3/message_tools_probe.ts.

use std::sync::Arc;

use serde_json::{Map, Value, json};
use zc_contracts::errors::index::{CoreErrorType, create_core_error};
use zc_contracts::interfaces::session_port::{PortError, RiskLevel};
use zc_contracts::interfaces::session_store_port::{MessageInfo, MessagePart, MessageWithParts};
use zc_contracts::interfaces::topic_resource_port::TopicResourceOptionalMethod;
use zc_contracts::tools::contract::{
    TimedToolTimeoutPolicy, ToolCancellationCleanup, ToolCancellationPolicy,
    ToolContractDeclaration, ToolDenyPriority, ToolPermissionPatternSource, ToolPermissionSpec,
    ToolResultBudget, ToolResultBudgetPreview, ToolResultBudgetStrategy,
    ToolResultPreviewDirection, ToolSideEffectScope, ToolTimeoutPolicy, ToolTracePolicy,
    ToolTraceRecording, True,
};
use zc_contracts::tools::json_schema::to_tool_json_schema;
use zc_schema::{Schema, object};
use zc_shared::channel_mention::{
    ChannelReplyPart, ChannelReplyRequest, channel_reply_parts_schema, channel_reply_result_schema,
};

use crate::tool::types::{ToolEntry, ToolError, ToolExecutionContext, ToolMetadata};

/// The tool's name.
pub const REPLY_TO_CHANNEL_TOOL_NAME: &str = "ReplyToChannel";

const TIMEOUT_MS: i64 = 60_000;

/// Up to 50 names with 10 candidates each: the budget holds a whole clarification result.
const OUTPUT_BYTES: i64 = 2 * 1024 * 1024;

/// The provider description; its one non-ASCII character is the list delimiter U+3001 of the
/// original.
pub fn reply_to_channel_description() -> String {
    "Send an additional reply to the current Feishu/Lark conversation ONLY when the user explicitly asks you to send or mention someone. No additional tool approval is needed for this authorized conversation. Prefer trusted mention refIds; when the user supplies only a name, use mentionName and let Host resolve the current group directory and trusted task mentions. Preserve spaces inside a full name (Alex Smith is one recipient); split multiple recipients only on explicit list delimiters such as \u{3001}, commas, or newlines, never whitespace alone. Host uses name containment and automatically selects a unique candidate or a unique exact name among multiple matches. Never guess platform IDs. needs_clarification lists ALL unresolved names after checking every requested name and means NOTHING was sent. Only report the returned facts; never claim delivery or invent a match. Keep all original recipients when retrying after clarification: show candidate labels and ask the user to choose; never select an ambiguous candidate yourself. After an explicit choice use a new call with name and the returned candidateRef. For not_found/unavailable/selection_expired or truncated candidates, explain the issue and ask for a native @ mention. Group member APIs do not enumerate bots; unknown bots need a native mention first. Normal final answers are delivered automatically. After sent, do not duplicate that request. A sent message does not mean another bot responded.".to_string()
}

/// The runtime input schema: `{ parts }`, strict, the parts as `channelReplyPartsSchema`.
pub fn reply_to_channel_input_schema() -> Schema {
    object([("parts", channel_reply_parts_schema())]).strict()
}

/// The provider input schema (no `anyOf`: the strict union of the runtime schema checks the
/// field combinations).
pub fn reply_to_channel_input_json_schema() -> Map<String, Value> {
    match json!({
        "type": "object",
        "additionalProperties": false,
        "required": ["parts"],
        "properties": {
            "parts": {
                "type": "array",
                "minItems": 1,
                "maxItems": 50,
                "items": {
                    "type": "object",
                    "additionalProperties": false,
                    "required": ["type"],
                    "properties": {
                        "type": { "type": "string", "enum": ["text", "mention", "mentionName"] },
                        "text": {
                            "type": "string",
                            "maxLength": 2000,
                            "description": "Required only for type=text; omit refId.",
                        },
                        "refId": {
                            "type": "string",
                            "minLength": 1,
                            "maxLength": 200,
                            "description": "Required only for type=mention; use the current trusted reference and omit text.",
                        },
                        "name": {
                            "type": "string",
                            "minLength": 1,
                            "maxLength": 200,
                            "description": "Required only for mentionName: recipient name or partial name supplied by the user; preserve internal spaces, one explicit list item per part; omit text/refId.",
                        },
                        "candidateRef": {
                            "type": "string",
                            "minLength": 1,
                            "maxLength": 200,
                            "description": "Only for mentionName after the user explicitly selects a returned candidate; never invent or auto-select.",
                        },
                    },
                },
            },
        },
    }) {
        Value::Object(map) => map,
        _ => Map::new(),
    }
}

fn plain_error(message: &str) -> ToolError {
    Box::new(create_core_error(
        CoreErrorType::ToolExecutionFailed,
        message,
        None,
    ))
}

/// `abortSignal.throwIfAborted()`.
fn throw_if_aborted(context: &ToolExecutionContext) -> Result<(), ToolError> {
    if context.cancel.is_cancelled() {
        return Err(Box::new(create_core_error(
            CoreErrorType::ToolCancelled,
            "The operation was aborted.",
            None,
        )));
    }
    Ok(())
}

fn port_error(error: PortError) -> ToolError {
    match error {
        PortError::Cancelled(_) => Box::new(create_core_error(
            CoreErrorType::ToolCancelled,
            &error.to_string(),
            None,
        )),
        PortError::Unsupported { method } => plain_error(&format!("{method} is not supported")),
        other => plain_error(&other.to_string()),
    }
}

/// The trusted source command of the call: the one assistant message holding the call's tool
/// part, its parent user message (not synthetic), and that message's
/// `conversationInputIntent` (when the key is present, even as null) or `inputIntent`, whose
/// `sourceCommandId` must be a non-empty string.
fn source_command_id(
    messages: &[MessageWithParts],
    tool_call_id: &str,
) -> Result<String, ToolError> {
    // The tool part is stored before the tool runs; the assistant's parent binds the input that
    // was really executed (a newer message at the end of the queue must not authorize it).
    let owners: Vec<&MessageWithParts> = messages
        .iter()
        .filter(|message| {
            matches!(message.info, MessageInfo::Assistant(_))
                && message.parts.iter().any(
                    |part| matches!(part, MessagePart::Tool(tool) if tool.call_id == tool_call_id),
                )
        })
        .collect();
    let [owner] = owners.as_slice() else {
        return Err(plain_error("Channel reply execution input unavailable"));
    };
    let MessageInfo::Assistant(info) = &owner.info else {
        return Err(plain_error("Channel reply execution input unavailable"));
    };
    let metadata = messages.iter().find_map(|message| match &message.info {
        MessageInfo::User(user) if user.id == info.parent_id && user.synthetic != Some(true) => {
            Some(user.metadata.as_ref())
        }
        _ => None,
    });
    let intent = metadata.flatten().and_then(|metadata| {
        if metadata.contains_key("conversationInputIntent") {
            metadata.get("conversationInputIntent")
        } else {
            metadata.get("inputIntent")
        }
    });
    // The channel source belongs to the message; the send binding belongs to the task and is
    // resolved by the host alone.
    intent
        .and_then(Value::as_object)
        .and_then(|intent| intent.get("sourceCommandId"))
        .and_then(Value::as_str)
        .filter(|id| !id.is_empty())
        .map(str::to_string)
        .ok_or_else(|| {
            plain_error("Channel reply execution input unavailable; retrying will not restore it")
        })
}

/// The ReplyToChannel handler (`replyToChannelHandler`).
pub fn reply_to_channel_handler(
    input: &Value,
    context: &ToolExecutionContext,
) -> Result<Value, ToolError> {
    let parsed = reply_to_channel_input_schema()
        .parse(input)
        .map_err(|error| plain_error(&error.to_string()))?;
    let parts: Vec<ChannelReplyPart> =
        serde_json::from_value(parsed.get("parts").cloned().unwrap_or(Value::Null))
            .map_err(|error| plain_error(&error.to_string()))?;
    throw_if_aborted(context)?;
    let (Some(store), Some(port)) = (
        context.session_store.as_ref(),
        context
            .topic_resource_port
            .as_ref()
            .filter(|port| port.implements(TopicResourceOptionalMethod::Reply)),
    ) else {
        return Err(plain_error("Channel reply is unavailable"));
    };
    let messages = store.messages(&context.session_id).map_err(port_error)?;
    let input_id = source_command_id(&messages, &context.tool_call_id)?;
    throw_if_aborted(context)?;
    let result = port
        .reply(
            &ChannelReplyRequest {
                task_id: context.session_id.clone(),
                input_id,
                authorization_id: None,
                tool_call_id: context.tool_call_id.clone(),
                parts,
            },
            None,
            &context.cancel,
        )
        .map_err(port_error)?;
    serde_json::to_value(result).map_err(|error| plain_error(&error.to_string()))
}

/// The ReplyToChannel entry (`replyToChannelToolEntry`).
pub fn reply_to_channel_tool_entry() -> ToolEntry {
    ToolEntry {
        declaration: ToolContractDeclaration {
            capability: "Reply to the current bot conversation with native mentions".to_string(),
            execution_mode: None,
            provider_native: None,
            input_schema: reply_to_channel_input_json_schema(),
            output_schema: to_tool_json_schema(&channel_reply_result_schema()),
            strict: None,
            requires_user_interaction: None,
            permission: ToolPermissionSpec {
                permission: "channel.reply".to_string(),
                reason: "Reply through the current authorized bot conversation".to_string(),
                risk_level: RiskLevel::Medium,
                side_effect_scope: ToolSideEffectScope::Network,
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
                max_inline_bytes: OUTPUT_BYTES,
                max_model_bytes: OUTPUT_BYTES,
                strategy: ToolResultBudgetStrategy::Truncate,
                preview: Some(ToolResultBudgetPreview {
                    max_bytes: Some(OUTPUT_BYTES),
                    max_lines: None,
                    direction: Some(ToolResultPreviewDirection::Head),
                }),
                artifact: None,
            },
            timeout: ToolTimeoutPolicy::Timed {
                explicit_kind: false,
                policy: TimedToolTimeoutPolicy {
                    default_ms: TIMEOUT_MS,
                    max_ms: Some(TIMEOUT_MS),
                    allow_call_override: false,
                    cleanup_grace_ms: None,
                },
            },
            cancellation: ToolCancellationPolicy {
                supported: true,
                cleanup: ToolCancellationCleanup::None,
                user_visible_message:
                    "Channel reply cancelled; check delivery status before retrying".to_string(),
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
            name: REPLY_TO_CHANNEL_TOOL_NAME.to_string(),
            description: Some(reply_to_channel_description()),
            model_instructions: None,
            allowed_in_plan_mode: None,
            read_only: false,
            destructive: false,
            concurrent_safe: false,
            requires_user_interaction: None,
            timeout_ms: Some(TIMEOUT_MS),
            max_output_bytes: Some(OUTPUT_BYTES),
            side_effect_scope: ToolSideEffectScope::Network,
            risk_level: RiskLevel::Medium,
            needs_approval: false,
            provider_visible: None,
            stop_turn_on_success: None,
            mcp_presentation: None,
        },
        handler: Arc::new(reply_to_channel_handler),
        resolve_model_contract: None,
        validate_input: None,
        format_model_content: None,
        resolve_timeout_budget_ms: None,
        runtime_input_schema: Some(reply_to_channel_input_schema()),
        runtime_output_schema: Some(channel_reply_result_schema()),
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
    use zc_contracts::interfaces::session_store_port::SessionInfo;
    use zc_contracts::interfaces::topic_resource_port::{
        TopicResourcePort, TopicResourceReadRequest, TopicResourceReadResult,
    };
    use zc_contracts::tools::todo::TodoItem;
    use zc_contracts::tracing::tracer::TraceContext;
    use zc_rt::CancelToken;
    use zc_shared::channel_mention::ChannelReplyResult;

    use crate::tool::types::ToolSessionStore;

    /// A store holding recorded messages (test double).
    struct Store(Vec<Value>);

    impl ToolSessionStore for Store {
        fn read_todos(&self, _session_id: &str) -> Result<Vec<TodoItem>, PortError> {
            Ok(Vec::new())
        }
        fn update_todos(&self, _session_id: &str, _todos: &[TodoItem]) -> Result<(), PortError> {
            Ok(())
        }
        fn get_session(&self, _session_id: &str) -> Result<Option<SessionInfo>, PortError> {
            Ok(None)
        }
        fn messages(&self, _session_id: &str) -> Result<Vec<MessageWithParts>, PortError> {
            Ok(self
                .0
                .iter()
                .map(|message| serde_json::from_value(message.clone()).unwrap())
                .collect())
        }
    }

    /// A topic port that records the reply and answers `sent` (test double).
    struct Topic(Mutex<Vec<Value>>);

    impl TopicResourcePort for Topic {
        fn implements(&self, method: TopicResourceOptionalMethod) -> bool {
            method == TopicResourceOptionalMethod::Reply
        }
        fn reply(
            &self,
            request: &ChannelReplyRequest,
            _trace: Option<&TraceContext>,
            _cancel: &CancelToken,
        ) -> Result<ChannelReplyResult, PortError> {
            self.0
                .lock()
                .unwrap()
                .push(serde_json::to_value(request).unwrap());
            // The handler hands the port's result on unchanged (the probe's port answered with
            // its own object); this one is a delivery the result schema accepts.
            Ok(serde_json::from_value(json!({"status": "sent", "deliveryId": "d_1"})).unwrap())
        }
        fn read(
            &self,
            _request: &TopicResourceReadRequest,
            _trace: Option<&TraceContext>,
            _cancel: &CancelToken,
        ) -> Result<TopicResourceReadResult, PortError> {
            Err(PortError::Unsupported { method: "read" })
        }
    }

    fn context() -> ToolExecutionContext {
        ToolExecutionContext::new("call_1", "ses_1", "/w/sub", "/w", CancelToken::new())
    }

    fn user(id: &str, metadata: Value, synthetic: bool) -> Value {
        json!({"id": id, "sessionID": "ses_1", "role": "user", "time": {"created": 1}, "agent": "build", "synthetic": synthetic, "metadata": metadata})
    }

    fn with_parts(info: Value, parts: Value) -> Value {
        json!({"info": info, "parts": parts})
    }

    fn assistant(id: &str, parent: &str, call: &str) -> Value {
        with_parts(
            json!({"id": id, "sessionID": "ses_1", "role": "assistant", "time": {"created": 2}, "parentID": parent, "modelID": "m", "providerID": "p", "mode": "build", "agent": "build","path": {"cwd": "/w", "root": "/w"}, "cost": 0, "tokens": {"input": 0, "output": 0, "reasoning": 0, "cache": {"read": 0, "write": 0}}}),
            json!([{"id": "prt_1", "sessionID": "ses_1", "messageID": id, "type": "tool", "callID": call, "tool": "ReplyToChannel", "state": {"status": "running", "input": {}, "time": {"start": 1}}}]),
        )
    }

    fn run(messages: Vec<Value>) -> (Result<Value, String>, Vec<Value>) {
        let topic = Arc::new(Topic(Mutex::new(Vec::new())));
        let mut context = context();
        context.session_store = Some(Arc::new(Store(messages)));
        context.topic_resource_port = Some(topic.clone());
        let parts = json!({"parts": [{"type": "text", "text": "hi"}, {"type": "mention", "refId": "ref_1"}]});
        let result = reply_to_channel_handler(&parts, &context).map_err(|error| error.message);
        let requests = topic.0.lock().unwrap().clone();
        (result, requests)
    }

    /// `reply no ports`, `reply store only`, `reply aborted`, then the owner lookup over a
    /// recorded session (`reply no owner` ... `reply empty command id`).
    #[test]
    fn reply_to_channel_refuses_without_a_channel_and_binds_the_reply_to_its_input() {
        let input = json!({"parts": [{"type": "text", "text": "hi"}]});
        assert_eq!(
            reply_to_channel_handler(&input, &context())
                .unwrap_err()
                .message,
            "Channel reply is unavailable"
        );
        let mut store_only = context();
        store_only.session_store = Some(Arc::new(Store(Vec::new())));
        assert_eq!(
            reply_to_channel_handler(&input, &store_only)
                .unwrap_err()
                .message,
            "Channel reply is unavailable"
        );
        let aborted = context();
        aborted.cancel.cancel(zc_rt::CancelReason::User);
        let error = reply_to_channel_handler(&input, &aborted).unwrap_err();
        assert_eq!(
            (error.type_, error.message.as_str()),
            (CoreErrorType::ToolCancelled, "The operation was aborted.")
        );

        let unavailable = Err("Channel reply execution input unavailable".to_string());
        let lost = Err(
            "Channel reply execution input unavailable; retrying will not restore it".to_string(),
        );
        let intent = json!({"inputIntent": {"sourceCommandId": "cmd_1"}});
        let u1 = |metadata: Value| with_parts(user("u1", metadata, false), json!([]));
        assert_eq!(run(vec![u1(intent.clone())]).0, unavailable);
        assert_eq!(
            run(vec![
                u1(json!({})),
                assistant("a1", "u1", "call_1"),
                assistant("a2", "u1", "call_1")
            ])
            .0,
            unavailable
        );
        assert_eq!(
            run(vec![u1(json!({})), assistant("a1", "u1", "call_1")]).0,
            lost
        );
        assert_eq!(
            run(vec![
                with_parts(user("u1", intent.clone(), true), json!([])),
                assistant("a1", "u1", "call_1")
            ])
            .0,
            lost
        );
        let (result, requests) = run(vec![u1(intent), assistant("a1", "u1", "call_1")]);
        assert_eq!(result, Ok(json!({"status": "sent", "deliveryId": "d_1"})));
        assert_eq!(
            requests,
            [
                json!({"taskId": "ses_1", "inputId": "cmd_1", "toolCallId": "call_1", "parts": [{"type": "text", "text": "hi"}, {"type": "mention", "refId": "ref_1"}]})
            ]
        );
        let (_, requests) = run(vec![
            u1(
                json!({"conversationInputIntent": {"sourceCommandId": "cmd_2"}, "inputIntent": {"sourceCommandId": "cmd_1"}}),
            ),
            assistant("a1", "u1", "call_1"),
        ]);
        assert_eq!(requests[0]["inputId"], "cmd_2");
        assert_eq!(
            run(vec![
                u1(json!({"conversationInputIntent": null, "inputIntent": {"sourceCommandId": "cmd_1"}})),
                assistant("a1", "u1", "call_1")
            ])
            .0,
            lost
        );
        assert_eq!(
            run(vec![
                u1(json!({"inputIntent": {"sourceCommandId": ""}})),
                assistant("a1", "u1", "call_1")
            ])
            .0,
            lost
        );
        assert_eq!(
            reply_to_channel_description()
                .chars()
                .filter(|c| !c.is_ascii())
                .map(|c| c as u32)
                .collect::<Vec<_>>(),
            [0x3001]
        );
    }
}
