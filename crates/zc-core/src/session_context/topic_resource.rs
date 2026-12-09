//! Port of `apps/zcode-cli/packages/core/src/session-context/topic-resource.ts` (150 lines): the
//! topic strategy of ReadSessionContext for one authorized attachment of the current task's
//! topic, materialized as a session artifact.
//!
//! Deviations from one to one:
//! - The zod schema is a `zc_schema` schema; the patterns are `zc_regex` patterns.
//! - A thrown `Error` is a `ToolError` (`ToolExecutionFailed`) with the original's message; the
//!   abort is `ToolCancelled` ("The operation was aborted.", the text of
//!   `tool/handlers/reply_to_channel.rs`); a rejected port call keeps its message.
//! - `Buffer.from(text, "base64")` is `zc_libs::codec::base64_decode_lenient` (Node's decoder
//!   is lenient too); the round trip check is `base64_encode`.
//! - `store?.writeToolResultBinaryArtifact` present is `implements(WriteToolResultBinaryArtifact)`.

use std::sync::OnceLock;

use serde_json::{Map, Value};
use zc_contracts::errors::index::{CoreErrorType, CreateCoreErrorOptions, create_core_error};
use zc_contracts::interfaces::session_port::PortError;
use zc_contracts::interfaces::session_store_port::{MessageInfo, MessageWithParts};
use zc_contracts::interfaces::tool_artifact_store_port::{
    ToolArtifactReadRequest, ToolArtifactRetention, ToolArtifactStoreOptionalMethod,
    ToolBinaryArtifactWriteRequest,
};
use zc_contracts::interfaces::topic_resource_port::TopicResourceReadRequest;
use zc_contracts::tools::read_session_context::{
    ReadSessionContextInput, ReadSessionContextOutput, ReadSessionContextReference,
    ReadSessionContextSource, ReadSessionContextStatus, ReadSessionContextStrategy,
};
use zc_libs::codec::{base64_decode_lenient, base64_encode};
use zc_regex::JsRegex;
use zc_schema::{Schema, array, number, object, string, unknown};
use zc_shared::zcode_protocol_v4::core::PROTOCOL_V4_LIMITS;

use crate::tool::types::{ToolError, ToolExecutionContext};

/// `identitySchema`.
fn identity_schema() -> Schema {
    object([
        ("sourceCommandId", string().min(1)),
        (
            "botGroupSource",
            object([
                ("botId", string().min(1)),
                ("chatId", string().min(1)),
                ("threadId", string().min(1)),
                ("authorizationId", string().min(1)),
                (
                    "topicHistory",
                    object([(
                        "resourceMessages",
                        array(object([
                            ("messageId", string()),
                            ("count", number().int().positive()),
                        ])),
                    )])
                    .optional(),
                ),
                (
                    "topicContext",
                    object([(
                        "messages",
                        array(object([
                            ("id", string()),
                            ("attachments", array(unknown()).optional()),
                        ])),
                    )])
                    .optional(),
                ),
            ]),
        ),
    ])
}

/// A pattern of the original compiled once.
fn regex(slot: &'static OnceLock<JsRegex>, pattern: &str) -> &'static JsRegex {
    slot.get_or_init(|| {
        JsRegex::new(pattern, "").expect("the original's pattern is a valid regular expression")
    })
}

/// `dataUrlPattern`.
fn data_url_pattern() -> &'static JsRegex {
    static PATTERN: OnceLock<JsRegex> = OnceLock::new();
    regex(&PATTERN, r"^data:([^;,]+);base64,([A-Za-z0-9+/]*={0,2})$")
}

/// `extensionPattern`.
fn extension_pattern() -> &'static JsRegex {
    static PATTERN: OnceLock<JsRegex> = OnceLock::new();
    regex(&PATTERN, r"\.([a-zA-Z0-9]{1,12})$")
}

/// `throw new Error(message)`.
fn plain_error(message: &str) -> ToolError {
    Box::new(create_core_error(
        CoreErrorType::ToolExecutionFailed,
        message,
        Some(CreateCoreErrorOptions {
            recoverable: Some(true),
            ..CreateCoreErrorOptions::default()
        }),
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

fn text_of<'v>(value: &'v Value, key: &str) -> &'v str {
    value.get(key).and_then(Value::as_str).unwrap_or_default()
}

/// `readTopicResourceFromSession(messages, input, context)`.
pub fn read_topic_resource_from_session(
    messages: &[MessageWithParts],
    input: &ReadSessionContextInput,
    context: &ToolExecutionContext,
) -> Result<ReadSessionContextOutput, ToolError> {
    throw_if_aborted(context)?;
    let Some(attachment) = input
        .attachment
        .as_ref()
        .filter(|_| input.session_id == context.session_id)
    else {
        return Err(plain_error("Topic attachments require the current session"));
    };
    // When the canonical source exists the legacy field is no fallback, else an old
    // authorization could override the new trusted input fact.
    let schema = identity_schema();
    let mut identity: Option<Value> = None;
    for message in messages.iter().rev() {
        let MessageInfo::User(info) = &message.info else {
            continue;
        };
        if info.synthetic == Some(true) {
            continue;
        }
        let metadata = info.metadata.as_ref();
        let has_canonical =
            metadata.is_some_and(|metadata| metadata.contains_key("conversationInputIntent"));
        let intent = if has_canonical {
            metadata.and_then(|metadata| metadata.get("conversationInputIntent"))
        } else {
            metadata.and_then(|metadata| metadata.get("inputIntent"))
        };
        let Some(intent) = intent else {
            continue;
        };
        if let Ok(Some(parsed)) = schema.parse_opt(Some(intent)) {
            if let Some(input_id) = attachment.input_id.as_deref().filter(|id| !id.is_empty())
                && text_of(&parsed, "sourceCommandId") != input_id
            {
                continue;
            }
            identity = Some(parsed);
            break;
        }
        if (intent.is_object() || intent.is_array()) && intent.get("botGroupSource").is_some() {
            break;
        }
        if has_canonical
            && metadata
                .and_then(|metadata| metadata.get("inputIntent"))
                .is_some_and(is_truthy)
        {
            break;
        }
    }
    let Some(identity) = identity else {
        return Err(plain_error(
            "No admitted topic authorization is available for this input",
        ));
    };
    let source = &identity["botGroupSource"];
    if attachment
        .input_id
        .as_deref()
        .is_some_and(|id| !id.is_empty())
    {
        // A1 belongs only to the selected snapshot; another turn's messages or resource
        // numbers must not be spliced onto the current file index.
        let resource_index = attachment.index.unwrap_or(0);
        let indexed = match source.get("topicHistory").filter(|value| !value.is_null()) {
            Some(topic_history) => topic_history["resourceMessages"]
                .as_array()
                .into_iter()
                .flatten()
                .any(|record| {
                    text_of(record, "messageId") == attachment.message_id
                        && record["count"]
                            .as_f64()
                            .is_some_and(|count| (resource_index as f64) < count)
                }),
            None => source
                .get("topicContext")
                .and_then(|context| context["messages"].as_array())
                .and_then(|messages| {
                    messages
                        .iter()
                        .find(|record| text_of(record, "id") == attachment.message_id)
                })
                .and_then(|record| record.get("attachments"))
                .and_then(Value::as_array)
                .and_then(|attachments| {
                    usize::try_from(resource_index)
                        .ok()
                        .and_then(|index| attachments.get(index))
                })
                .is_some_and(is_truthy),
        };
        if !indexed {
            return Err(plain_error(
                "Resource is not indexed in the selected history snapshot",
            ));
        }
    }
    let port = context.topic_resource_port.as_ref();
    let store = context.artifact_store.as_ref().filter(|store| {
        store.implements(ToolArtifactStoreOptionalMethod::WriteToolResultBinaryArtifact)
    });
    let (Some(port), Some(store)) = (port, store) else {
        return Err(plain_error(
            "Topic attachment retrieval is unavailable on this runtime",
        ));
    };
    let trace = context.trace_context.clone();
    let index = attachment.index.unwrap_or(0);
    let resource = port
        .read(
            &TopicResourceReadRequest {
                task_id: context.session_id.clone(),
                input_id: text_of(&identity, "sourceCommandId").to_string(),
                authorization_id: text_of(source, "authorizationId").to_string(),
                message_id: attachment.message_id.clone(),
                resource_index: index,
            },
            trace.as_ref(),
            &context.cancel,
        )
        .map_err(port_error)?;
    throw_if_aborted(context)?;
    let max_bytes = PROTOCOL_V4_LIMITS.attachment_max_bytes as i64;
    if resource.bytes < 0 || resource.bytes > max_bytes {
        return Err(plain_error("Invalid topic attachment size"));
    }
    let artifact = store
        .read_tool_result_artifact(
            &ToolArtifactReadRequest {
                uri: resource.ref_.clone(),
                trace: trace.clone(),
            },
            &context.cancel,
        )
        .map_err(port_error)?;
    let encoded = data_url_pattern().captures(&artifact.content);
    let max_encoded = max_bytes.div_euclid(3) + i64::from(max_bytes % 3 != 0);
    let groups = encoded.as_ref().map(|found| {
        let group = |index| found.get(index).map(|m| m.as_str()).unwrap_or_default();
        (group(1).to_string(), group(2).to_string())
    });
    let Some((_, data)) = groups.filter(|(mime, data)| {
        *mime == resource.mime && (data.encode_utf16().count() as i64) <= max_encoded * 4
    }) else {
        return Err(plain_error("Invalid topic attachment artifact"));
    };
    let bytes = base64_decode_lenient(&data);
    if bytes.len() as i64 != resource.bytes || base64_encode(&bytes) != data {
        return Err(plain_error("Topic attachment size or encoding mismatch"));
    }
    throw_if_aborted(context)?;
    let extension = extension_pattern()
        .captures(&resource.file_name)
        .and_then(|found| found.get(1).map(|m| m.as_str().to_lowercase()))
        .unwrap_or_else(|| "bin".to_string());
    let result = store
        .write_tool_result_binary_artifact(
            &ToolBinaryArtifactWriteRequest {
                session_id: context.session_id.clone(),
                turn_id: None,
                tool_call_id: context.tool_call_id.clone(),
                tool_name: "ReadSessionContext".to_string(),
                content: bytes,
                content_type: resource.mime.clone(),
                extension: Some(extension),
                retention: Some(ToolArtifactRetention::Session),
                trace,
            },
            &context.cancel,
        )
        .map_err(port_error)?;
    throw_if_aborted(context)?;
    let Some(path) = result.path.filter(|path| !path.is_empty()) else {
        return Err(plain_error("Topic attachment could not be materialized"));
    };
    let mut content = Map::new();
    content.insert("fileName".into(), Value::String(resource.file_name.clone()));
    content.insert("mime".into(), Value::String(resource.mime.clone()));
    content.insert("bytes".into(), Value::from(resource.bytes));
    content.insert("path".into(), Value::String(path.clone()));
    Ok(ReadSessionContextOutput {
        status: ReadSessionContextStatus::Success,
        session_id: input.session_id.clone(),
        title: None,
        directory: None,
        path: Some(path),
        strategy: ReadSessionContextStrategy::Topic,
        query: input.query.clone(),
        source: ReadSessionContextSource::Local,
        content: zc_json::stringify::to_string(&Value::Object(content)),
        message_count: 1,
        selected_message_count: Some(1),
        truncated: false,
        error: None,
        next_cursor: None,
        references: Some(vec![ReadSessionContextReference {
            message_id: attachment.message_id.clone(),
            part_id: None,
            index: Some(index),
            role: None,
            reason: None,
        }]),
    })
}

/// JavaScript truthiness of a JSON value.
fn is_truthy(value: &Value) -> bool {
    match value {
        Value::Null => false,
        Value::Bool(flag) => *flag,
        Value::Number(number) => number.as_f64().is_some_and(|n| n != 0.0 && !n.is_nan()),
        Value::String(text) => !text.is_empty(),
        Value::Array(_) | Value::Object(_) => true,
    }
}

#[cfg(test)]
mod tests {
    //! Expected values pinned by `lanes/t8/step26_probe.ts` against the original: every path
    //! before the ports are called (the context has no port, so a call that passes the checks
    //! ends at "unavailable on this runtime").
    use super::*;
    use serde_json::json;
    use zc_rt::CancelToken;

    fn ident(command: &str, extra: Value) -> Value {
        let mut source = json!({"authorizationId": "a1", "botId": "b", "chatId": "c",
            "threadId": "t"});
        for (key, field) in extra.as_object().into_iter().flatten() {
            source[key] = field.clone();
        }
        json!({"botGroupSource": source, "sourceCommandId": command})
    }

    fn msg(id: &str, metadata: Value) -> MessageWithParts {
        serde_json::from_value(json!({"info": {"agent": "a", "id": id, "role": "user",
            "sessionID": "s", "time": {"created": 1}, "metadata": metadata}, "parts": []}))
        .expect("message")
    }

    fn q(attachment: Option<Value>, session_id: &str) -> ReadSessionContextInput {
        let mut value = json!({"query": "q", "sessionId": session_id, "strategy": "topic"});
        if let Some(attachment) = attachment {
            value["attachment"] = attachment;
        }
        serde_json::from_value(value).expect("input")
    }

    #[test]
    fn checks_before_the_ports_match_the_original() {
        let context = ToolExecutionContext::new("tc", "s", "/w", "/w", CancelToken::new());
        let valid = vec![
            msg(
                "m1",
                json!({"inputIntent": ident("cmd1", json!({"topicHistory":
                    {"resourceMessages": [{"count": 2, "messageId": "r1"}]}}))}),
            ),
            msg(
                "m2",
                json!({"inputIntent": ident("cmd2", json!({"topicContext":
                    {"messages": [{"attachments": [{}], "id": "r2"}]}}))}),
            ),
        ];
        let with = |extra: MessageWithParts| {
            let mut list = valid.clone();
            list.push(extra);
            list
        };
        const SESSION: &str = "Topic attachments require the current session";
        const NO_IDENTITY: &str = "No admitted topic authorization is available for this input";
        const NOT_INDEXED: &str = "Resource is not indexed in the selected history snapshot";
        const UNAVAILABLE: &str = "Topic attachment retrieval is unavailable on this runtime";
        let r1 = json!({"messageId": "r1"});
        let cases: Vec<(&str, Vec<MessageWithParts>, ReadSessionContextInput, &str)> = vec![
            (
                "other_session",
                valid.clone(),
                q(Some(r1.clone()), "s2"),
                SESSION,
            ),
            ("no_attachment", valid.clone(), q(None, "s"), SESSION),
            (
                "no_identity",
                vec![msg("x", json!({"inputIntent": {"foo": 1}}))],
                q(Some(r1.clone()), "s"),
                NO_IDENTITY,
            ),
            (
                "blocked_by_bad_source",
                with(msg(
                    "m3",
                    json!({"inputIntent": {"botGroupSource": {"botId": ""}}}),
                )),
                q(Some(r1.clone()), "s"),
                NO_IDENTITY,
            ),
            (
                "blocked_by_legacy",
                with(msg(
                    "m4",
                    json!({"conversationInputIntent": {"foo": 1}, "inputIntent": {"x": 1}}),
                )),
                q(Some(r1.clone()), "s"),
                NO_IDENTITY,
            ),
            (
                "skip_canonical_no_legacy",
                with(msg("m5", json!({"conversationInputIntent": {"foo": 1}}))),
                q(Some(r1.clone()), "s"),
                UNAVAILABLE,
            ),
            (
                "latest_unavailable",
                valid.clone(),
                q(Some(r1), "s"),
                UNAVAILABLE,
            ),
            (
                "history_indexed",
                valid.clone(),
                q(
                    Some(json!({"index": 1, "inputId": "cmd1", "messageId": "r1"})),
                    "s",
                ),
                UNAVAILABLE,
            ),
            (
                "history_not_indexed",
                valid.clone(),
                q(
                    Some(json!({"index": 2, "inputId": "cmd1", "messageId": "r1"})),
                    "s",
                ),
                NOT_INDEXED,
            ),
            (
                "context_indexed",
                valid.clone(),
                q(Some(json!({"inputId": "cmd2", "messageId": "r2"})), "s"),
                UNAVAILABLE,
            ),
            (
                "context_not_indexed",
                valid.clone(),
                q(
                    Some(json!({"index": 1, "inputId": "cmd2", "messageId": "r2"})),
                    "s",
                ),
                NOT_INDEXED,
            ),
            (
                "unknown_input",
                valid.clone(),
                q(Some(json!({"inputId": "cmd9", "messageId": "r1"})), "s"),
                NO_IDENTITY,
            ),
        ];
        for (label, messages, input, want) in cases {
            let error =
                read_topic_resource_from_session(&messages, &input, &context).expect_err(label);
            assert_eq!(error.message, want, "{label}");
        }
    }
}
