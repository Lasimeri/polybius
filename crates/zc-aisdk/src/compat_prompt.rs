//! `convertToOpenAICompatibleChatMessages` of `@ai-sdk/openai-compatible` 2.0.60
//! (`src/chat/convert-to-openai-compatible-chat-messages.ts`), with ZCodium's patch
//! (`patches/@ai-sdk__openai-compatible@2.0.60.patch`): a `video/*` file part becomes a
//! `video_url` content part carrying a base64 data URL.
//!
//! The messages are built as JSON objects in the SDK's key order; `providerOptions.openaiCompatible`
//! of a message or part is spread into its object last (a spread key that already exists keeps
//! its place and takes the new value, as in JavaScript).

use serde_json::{Map, Value, json};

use crate::error::AiError;
use crate::types::{
    AssistantPart, FileData, FilePart, Message, ProviderOptions, ToolPart, ToolResultOutput,
    UserPart,
};
use crate::util::{base64_decode, base64_encode};

/// `getOpenAIMetadata`: `providerOptions.openaiCompatible` as an object (empty when absent).
pub fn openai_compatible_metadata(options: Option<&ProviderOptions>) -> Map<String, Value> {
    match options.and_then(|o| o.get("openaiCompatible")) {
        Some(Value::Object(map)) => map.clone(),
        _ => Map::new(),
    }
}

/// Object spread: every entry of `extra` is assigned into `target`.
pub fn spread(target: &mut Map<String, Value>, extra: &Map<String, Value>) {
    for (key, value) in extra {
        target.insert(key.clone(), value.clone());
    }
}

/// `getAudioFormat`.
pub fn audio_format(media_type: &str) -> Option<&'static str> {
    match media_type {
        "audio/wav" => Some("wav"),
        "audio/mp3" | "audio/mpeg" => Some("mp3"),
        _ => None,
    }
}

/// `convertToBase64(part.data)` inside a template string: bytes are encoded, a base64 string is
/// used as it is, a URL becomes its `href`.
fn data_text(data: &FileData) -> String {
    match data {
        FileData::Bytes(bytes) => base64_encode(bytes),
        FileData::Base64(text) | FileData::Url(text) => text.clone(),
    }
}

/// `String(value)` of JavaScript for a JSON value.
pub fn js_string(value: &Value) -> String {
    match value {
        Value::String(text) => text.clone(),
        Value::Null => "null".into(),
        Value::Bool(flag) => flag.to_string(),
        Value::Number(number) => match number.as_f64() {
            Some(n) => zc_json::number::to_js_string(n),
            None => number.to_string(),
        },
        Value::Array(items) => items
            .iter()
            .map(|item| {
                if item.is_null() {
                    String::new()
                } else {
                    js_string(item)
                }
            })
            .collect::<Vec<_>>()
            .join(","),
        Value::Object(_) => "[object Object]".into(),
    }
}

/// JavaScript truthiness of a JSON value.
pub fn js_truthy(value: &Value) -> bool {
    match value {
        Value::Null => false,
        Value::Bool(flag) => *flag,
        Value::Number(number) => number.as_f64().is_some_and(|n| n != 0.0 && !n.is_nan()),
        Value::String(text) => !text.is_empty(),
        Value::Array(_) | Value::Object(_) => true,
    }
}

fn file_part(part: &FilePart) -> Result<Value, AiError> {
    let metadata = openai_compatible_metadata(part.provider_options.as_ref());
    let media_type = part.media_type.as_str();
    let mut object = Map::new();
    if media_type.starts_with("image/") {
        let media = if media_type == "image/*" {
            "image/jpeg"
        } else {
            media_type
        };
        let url = match &part.data {
            FileData::Url(url) => url.clone(),
            other => format!("data:{media};base64,{}", data_text(other)),
        };
        object.insert("type".into(), "image_url".into());
        object.insert("image_url".into(), json!({ "url": url }));
    } else if media_type.starts_with("audio/") {
        if matches!(part.data, FileData::Url(_)) {
            return Err(AiError::UnsupportedFunctionality {
                functionality: "audio file parts with URLs".into(),
            });
        }
        let Some(format) = audio_format(media_type) else {
            return Err(AiError::UnsupportedFunctionality {
                functionality: format!("audio media type {media_type}"),
            });
        };
        object.insert("type".into(), "input_audio".into());
        object.insert(
            "input_audio".into(),
            json!({ "data": data_text(&part.data), "format": format }),
        );
    } else if media_type.starts_with("video/") {
        object.insert("type".into(), "video_url".into());
        object.insert(
            "video_url".into(),
            json!({ "url": format!("data:{media_type};base64,{}", data_text(&part.data)) }),
        );
    } else if media_type == "application/pdf" {
        if matches!(part.data, FileData::Url(_)) {
            return Err(AiError::UnsupportedFunctionality {
                functionality: "PDF file parts with URLs".into(),
            });
        }
        object.insert("type".into(), "file".into());
        object.insert(
            "file".into(),
            json!({
                "filename": part.filename.clone().unwrap_or_else(|| "document.pdf".into()),
                "file_data": format!("data:application/pdf;base64,{}", data_text(&part.data)),
            }),
        );
    } else if media_type.starts_with("text/") {
        let text = match &part.data {
            FileData::Url(url) => url.clone(),
            FileData::Base64(text) => {
                let bytes = base64_decode(text).ok_or_else(|| {
                    AiError::Message("The string to be decoded is not correctly encoded.".into())
                })?;
                zc_net::fetch::decode_text(&bytes)
            }
            FileData::Bytes(bytes) => zc_net::fetch::decode_text(bytes),
        };
        object.insert("type".into(), "text".into());
        object.insert("text".into(), Value::String(text));
    } else {
        return Err(AiError::UnsupportedFunctionality {
            functionality: format!("file part media type {media_type}"),
        });
    }
    spread(&mut object, &metadata);
    Ok(Value::Object(object))
}

/// `content` of a tool message for one tool result.
fn tool_output_content(output: &ToolResultOutput) -> String {
    match output {
        ToolResultOutput::Text { value, .. } | ToolResultOutput::ErrorText { value, .. } => {
            value.clone()
        }
        ToolResultOutput::ExecutionDenied { reason, .. } => reason
            .clone()
            .unwrap_or_else(|| "Tool call execution denied.".into()),
        ToolResultOutput::Content { value } => {
            zc_json::stringify::to_string(&Value::Array(value.clone()))
        }
        ToolResultOutput::Json { value, .. } | ToolResultOutput::ErrorJson { value, .. } => {
            zc_json::stringify::to_string(value)
        }
    }
}

/// `convertToOpenAICompatibleChatMessages(prompt)`.
pub fn convert_to_openai_compatible_chat_messages(
    prompt: &[Message],
) -> Result<Vec<Value>, AiError> {
    let mut messages = Vec::new();
    for message in prompt {
        let metadata = openai_compatible_metadata(message.provider_options());
        match message {
            Message::System { content, .. } => {
                let mut object = Map::new();
                object.insert("role".into(), "system".into());
                object.insert("content".into(), Value::String(content.clone()));
                spread(&mut object, &metadata);
                messages.push(Value::Object(object));
            }
            Message::User { content, .. } => {
                if let [UserPart::Text(part)] = content.as_slice() {
                    let mut object = Map::new();
                    object.insert("role".into(), "user".into());
                    object.insert("content".into(), Value::String(part.text.clone()));
                    spread(
                        &mut object,
                        &openai_compatible_metadata(part.provider_options.as_ref()),
                    );
                    messages.push(Value::Object(object));
                    continue;
                }
                let mut parts = Vec::with_capacity(content.len());
                for part in content {
                    match part {
                        UserPart::Text(text) => {
                            let mut object = Map::new();
                            object.insert("type".into(), "text".into());
                            object.insert("text".into(), Value::String(text.text.clone()));
                            spread(
                                &mut object,
                                &openai_compatible_metadata(text.provider_options.as_ref()),
                            );
                            parts.push(Value::Object(object));
                        }
                        UserPart::File(file) => parts.push(file_part(file)?),
                    }
                }
                let mut object = Map::new();
                object.insert("role".into(), "user".into());
                object.insert("content".into(), Value::Array(parts));
                spread(&mut object, &metadata);
                messages.push(Value::Object(object));
            }
            Message::Assistant { content, .. } => {
                let mut text = String::new();
                let mut reasoning = String::new();
                let mut tool_calls = Vec::new();
                for part in content {
                    match part {
                        AssistantPart::Text(part) => text.push_str(&part.text),
                        AssistantPart::Reasoning(part) => reasoning.push_str(&part.text),
                        AssistantPart::ToolCall(call) => {
                            let part_metadata =
                                openai_compatible_metadata(call.provider_options.as_ref());
                            let signature = call
                                .provider_options
                                .as_ref()
                                .and_then(|o| o.get("google"))
                                .and_then(|g| g.get("thoughtSignature"))
                                .cloned();
                            let mut object = Map::new();
                            object.insert("id".into(), Value::String(call.tool_call_id.clone()));
                            object.insert("type".into(), "function".into());
                            object.insert(
                                "function".into(),
                                json!({
                                    "name": call.tool_name,
                                    "arguments": zc_json::stringify::to_string(&call.input),
                                }),
                            );
                            spread(&mut object, &part_metadata);
                            if let Some(signature) = signature.filter(js_truthy) {
                                object.insert(
                                    "extra_content".into(),
                                    json!({ "google": { "thought_signature": js_string(&signature) } }),
                                );
                            }
                            tool_calls.push(Value::Object(object));
                        }
                        AssistantPart::File(_) | AssistantPart::ToolResult(_) => {}
                    }
                }
                let mut object = Map::new();
                object.insert("role".into(), "assistant".into());
                let content_value = if !tool_calls.is_empty() && text.is_empty() {
                    Value::Null
                } else {
                    Value::String(text)
                };
                object.insert("content".into(), content_value);
                if !reasoning.is_empty() {
                    object.insert("reasoning_content".into(), Value::String(reasoning));
                }
                if !tool_calls.is_empty() {
                    object.insert("tool_calls".into(), Value::Array(tool_calls));
                }
                spread(&mut object, &metadata);
                messages.push(Value::Object(object));
            }
            Message::Tool { content, .. } => {
                for part in content {
                    let ToolPart::ToolResult(result) = part else {
                        continue;
                    };
                    let mut object = Map::new();
                    object.insert("role".into(), "tool".into());
                    object.insert(
                        "tool_call_id".into(),
                        Value::String(result.tool_call_id.clone()),
                    );
                    object.insert(
                        "content".into(),
                        Value::String(tool_output_content(&result.output)),
                    );
                    spread(
                        &mut object,
                        &openai_compatible_metadata(result.provider_options.as_ref()),
                    );
                    messages.push(Value::Object(object));
                }
            }
        }
    }
    Ok(messages)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::types::Prompt;

    fn convert(prompt: &str) -> Result<String, AiError> {
        let prompt: Prompt = serde_json::from_str(prompt).expect("valid prompt");
        convert_to_openai_compatible_chat_messages(&prompt)
            .map(|m| zc_json::stringify::to_string(&Value::Array(m)))
    }

    #[test]
    fn single_text_user_message_is_a_string() {
        assert_eq!(
            convert(r#"[{"role":"user","content":[{"type":"text","text":"Hi"}]}]"#)
                .ok()
                .as_deref(),
            Some(r#"[{"role":"user","content":"Hi"}]"#)
        );
    }

    #[test]
    fn unsupported_media_is_an_error() {
        let error = convert(r#"[{"role":"user","content":[{"type":"text","text":"a"},{"type":"file","mediaType":"application/zip","data":"AA=="}]}]"#)
            .err()
            .map(|e| e.message());
        assert_eq!(
            error.as_deref(),
            Some("'file part media type application/zip' functionality not supported.")
        );
        let error = convert(r#"[{"role":"user","content":[{"type":"text","text":"a"},{"type":"file","mediaType":"audio/ogg","data":"AA=="}]}]"#)
            .err()
            .map(|e| e.message());
        assert_eq!(
            error.as_deref(),
            Some("'audio media type audio/ogg' functionality not supported.")
        );
    }

    #[test]
    fn assistant_with_only_tool_calls_has_null_content() {
        assert_eq!(
            convert(r#"[{"role":"assistant","content":[{"type":"tool-call","toolCallId":"c","toolName":"t","input":{"a":1}}]}]"#).ok().as_deref(),
            Some(r#"[{"role":"assistant","content":null,"tool_calls":[{"id":"c","type":"function","function":{"name":"t","arguments":"{\"a\":1}"}}]}]"#)
        );
    }

    #[test]
    fn js_string_and_truthiness() {
        assert_eq!(js_string(&json!(1.5)), "1.5");
        assert_eq!(js_string(&json!({"a": 1})), "[object Object]");
        assert_eq!(js_string(&json!([1, null, "x"])), "1,,x");
        assert!(!js_truthy(&json!("")));
        assert!(!js_truthy(&json!(0)));
        assert!(js_truthy(&json!("sig")));
    }
}
