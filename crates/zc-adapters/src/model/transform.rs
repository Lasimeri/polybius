//! Port of `apps/zcode-cli/packages/adapters/src/model/transform.ts` (550 lines): the contracts'
//! input messages become `zc_aisdk` model messages.
//!
//! Differences from the TypeScript: the parts of a `content` tool result output are JSON values
//! (`zc_aisdk::types::ToolResultOutput::Content` holds `Vec<Value>`), built with the TypeScript's
//! key order.

use serde_json::{Map, Value, json};
use zc_aisdk::prompt::{
    AssistantContentPart, Content, DataContent, ImagePart, MessageFilePart, ModelMessage,
    ToolContentPart, UserContentPart,
};
use zc_aisdk::types::{ReasoningPart, TextPart, ToolCallPart, ToolResultOutput, ToolResultPart};
use zc_contracts::model::index::{
    ModelCacheControl, ModelErrorCode, ModelInputMessage, ModelMessageContent,
    ModelMessageContentBlock, ModelMessageRole, ModelToolCall, model_message_content_to_text,
};
use zc_contracts::model::model::ModelInputFormat;

use super::anthropic_reasoning_metadata::{
    ReasoningTransformOptions, provider_options_for_reasoning_block,
};
use super::errors::{AiSdkModelAdapterError, AiSdkModelAdapterErrorOptions};
use super::media_transform_policy::{data_url_to_data_content, unsupported_input_media_text};
use super::system_message_compat::normalize_open_ai_compatible_system_messages;
use super::tool_result_media_projection::{
    ToolResultMediaProjectionOptions, should_textify_structured_tool_results,
    to_structured_tool_result_text, to_tool_result_media_user_parts, tool_result_has_video_media,
    undeliverable_frame_reference_text,
};
use super::tool_transform::ToolTransformProviderKind;

/// `AiSdkMessageTransformOptions`.
#[derive(Debug, Clone, Default)]
pub struct AiSdkMessageTransformOptions {
    /// Whether tool search is on.
    pub tool_search_enabled: Option<bool>,
    /// The wire API format.
    pub api_format: Option<String>,
    /// The provider options of the request.
    pub provider_options: Option<Map<String, Value>>,
    /// The provider API kind.
    pub provider_kind: Option<ToolTransformProviderKind>,
    /// Whether media is stripped.
    pub strip_media: Option<bool>,
    /// The model's input formats.
    pub input_format: Option<ModelInputFormat>,
}

type AdapterResult<T> = Result<T, Box<AiSdkModelAdapterError>>;

fn invalid_request(
    message: &str,
    context: Option<Map<String, Value>>,
) -> Box<AiSdkModelAdapterError> {
    Box::new(AiSdkModelAdapterError::new(
        ModelErrorCode::InvalidModelRequest,
        message,
        context.map(|context| AiSdkModelAdapterErrorOptions {
            context: Some(context),
            ..Default::default()
        }),
    ))
}

fn text_of(block: &ModelMessageContentBlock) -> String {
    model_message_content_to_text(&ModelMessageContent::Blocks(vec![block.clone()]))
}

/// `toAiSdkMessages`.
pub fn to_ai_sdk_messages(
    messages: &[ModelInputMessage],
    options: &AiSdkMessageTransformOptions,
) -> AdapterResult<Vec<ModelMessage>> {
    let normalized_messages =
        if options.provider_kind == Some(ToolTransformProviderKind::OpenaiCompatible) {
            normalize_open_ai_compatible_system_messages(messages)
        } else {
            messages.to_vec()
        };
    let strip_stored_reasoning =
        should_strip_stored_reasoning_for_open_ai_responses_stateless_replay(options);

    let mut transformed: Vec<ModelMessage> = Vec::new();
    let mut pending_tool_media_parts: Vec<UserContentPart> = Vec::new();
    let textify_structured_tool_results = should_textify_structured_tool_results(
        options.api_format.as_deref(),
        options.provider_kind,
    );
    let flush = |transformed: &mut Vec<ModelMessage>, pending: &mut Vec<UserContentPart>| {
        if pending.is_empty() {
            return;
        }
        transformed.push(ModelMessage::User {
            content: Content::Parts(std::mem::take(pending)),
            provider_options: None,
        });
    };

    for message in &normalized_messages {
        if message.role != ModelMessageRole::Tool {
            flush(&mut transformed, &mut pending_tool_media_parts);
        }

        match message.role {
            ModelMessageRole::System => transformed.push(ModelMessage::System {
                content: model_message_content_to_text(&message.content),
                provider_options: provider_options_for_cache_control(
                    message.cache_control.as_ref(),
                ),
            }),
            ModelMessageRole::User => transformed.push(ModelMessage::User {
                content: to_ai_sdk_user_content(&message.content, options)?,
                provider_options: provider_options_for_cache_control(
                    message.cache_control.as_ref(),
                ),
            }),
            ModelMessageRole::Assistant => transformed.push(ModelMessage::Assistant {
                content: to_ai_sdk_assistant_content(
                    &message.content,
                    message.tool_calls.as_deref(),
                    options,
                    strip_stored_reasoning,
                )?,
                provider_options: provider_options_for_cache_control(
                    message.cache_control.as_ref(),
                ),
            }),
            ModelMessageRole::Tool => {
                let (Some(tool_call_id), Some(raw_tool_name)) = (
                    message.tool_call_id.as_ref().filter(|id| !id.is_empty()),
                    message.tool_name.as_ref(),
                ) else {
                    let mut context = Map::new();
                    context.insert("role".into(), json!("tool"));
                    return Err(invalid_request(
                        "Tool model messages require toolCallId and toolName",
                        Some(context),
                    ));
                };
                let tool_name = project_tool_name_for_provider(raw_tool_name, options);
                // A tool result with video is textified with a following projection on every
                // provider kind: AI SDK tool result parts have no video variant, and the
                // anthropic inline path would lose the video as well.
                let textify = textify_structured_tool_results
                    || tool_result_has_video_media(&message.content);

                // Generic fail-closed: a frame reference result whose media cannot be delivered
                // becomes an error as a whole (reference text must never appear next to a
                // "media unavailable" placeholder).
                let frame_reference_failure = undeliverable_frame_reference_text(
                    &message.content,
                    options.strip_media,
                    options.input_format.as_ref(),
                );

                let tool_media_parts = if frame_reference_failure.is_none()
                    && textify
                    && message.is_error != Some(true)
                {
                    to_tool_result_media_user_parts(
                        &message.content,
                        &ToolResultMediaProjectionOptions {
                            api_format: options.api_format.clone(),
                            provider_kind: options.provider_kind,
                            strip_media: options.strip_media,
                            input_format: options.input_format,
                            tool_name: tool_name.clone(),
                        },
                    )
                } else {
                    Vec::new()
                };
                let output = match frame_reference_failure {
                    Some(value) => ToolResultOutput::ErrorText {
                        value,
                        provider_options: None,
                    },
                    None => to_ai_sdk_tool_result_output(
                        &message.content,
                        options,
                        message.is_error == Some(true),
                        textify,
                    )?,
                };
                transformed.push(ModelMessage::Tool {
                    content: vec![ToolContentPart::ToolResult(Box::new(ToolResultPart {
                        tool_call_id: tool_call_id.clone(),
                        tool_name,
                        output,
                        // The SDK keeps only the first providerOptions when it merges
                        // consecutive tool messages; the cache marker must follow its own
                        // result part so the last marker of a batch is never lost or moved.
                        provider_options: provider_options_for_cache_control(
                            message.cache_control.as_ref(),
                        ),
                    }))],
                    provider_options: None,
                });
                pending_tool_media_parts.extend(tool_media_parts);
            }
        }
    }

    flush(&mut transformed, &mut pending_tool_media_parts);
    Ok(transformed)
}

fn text_value(text: String) -> Value {
    json!({"type": "text", "text": text})
}

fn to_ai_sdk_tool_result_output(
    content: &ModelMessageContent,
    options: &AiSdkMessageTransformOptions,
    is_error: bool,
    textify_structured_content: bool,
) -> AdapterResult<ToolResultOutput> {
    let text_output = |value: String| ToolResultOutput::Text {
        value,
        provider_options: None,
    };
    if is_error {
        return Ok(ToolResultOutput::ErrorText {
            value: model_message_content_to_text(content),
            provider_options: None,
        });
    }

    let blocks = match content {
        ModelMessageContent::Text(text) => return Ok(text_output(text.clone())),
        ModelMessageContent::Blocks(blocks) => blocks,
    };

    let has_tool_references = blocks
        .iter()
        .any(|block| matches!(block, ModelMessageContentBlock::ToolReference(_)));
    if textify_structured_content && !has_tool_references {
        return Ok(text_output(to_structured_tool_result_text(
            content,
            options.input_format.as_ref(),
        )));
    }

    let strip_media = options.strip_media == Some(true);
    if strip_media && !has_tool_references {
        return Ok(text_output(model_message_content_to_text(content)));
    }

    // Tool references are not media: degrading media must not turn a reference into its name
    // as text, or the server could not expand the definition.
    let mut value: Vec<Value> = Vec::new();
    for block in blocks {
        if !matches!(block, ModelMessageContentBlock::ToolReference(_))
            && (textify_structured_content || strip_media)
        {
            let text = if textify_structured_content {
                to_structured_tool_result_text(
                    &ModelMessageContent::Blocks(vec![block.clone()]),
                    options.input_format.as_ref(),
                )
            } else {
                text_of(block)
            };
            if !text.is_empty() {
                value.push(text_value(text));
            }
            continue;
        }
        value.extend(content_block_to_ai_sdk_tool_result_parts(block, options)?);
    }
    Ok(if value.is_empty() {
        text_output(model_message_content_to_text(content))
    } else {
        ToolResultOutput::Content { value }
    })
}

fn content_block_to_ai_sdk_tool_result_parts(
    block: &ModelMessageContentBlock,
    options: &AiSdkMessageTransformOptions,
) -> AdapterResult<Vec<Value>> {
    let unsupported = || unsupported_input_media_text(block, options.input_format.as_ref());
    Ok(match block {
        ModelMessageContentBlock::Text(text) => {
            if text.text.is_empty() {
                Vec::new()
            } else {
                vec![text_value(text.text.clone())]
            }
        }
        ModelMessageContentBlock::ToolReference(reference) => {
            if options.provider_kind != Some(ToolTransformProviderKind::Anthropic)
                || options.tool_search_enabled != Some(true)
            {
                return Err(invalid_request(
                    "Tool references require active Anthropic ToolSearch",
                    None,
                ));
            }
            vec![json!({
                "type": "custom",
                "providerOptions": {
                    "anthropic": {"type": "tool-reference", "toolName": reference.tool_name}
                }
            })]
        }
        ModelMessageContentBlock::Reasoning(_) => Vec::new(),
        ModelMessageContentBlock::Image(image) => {
            if let Some(text) = unsupported().filter(|t| !t.is_empty()) {
                return Ok(vec![text_value(text)]);
            }
            match data_url_to_data_content(&image.data_url) {
                None => vec![text_value(
                    "ERROR: Image file is empty or corrupted. Inform the user.".into(),
                )],
                Some(data) => vec![json!({
                    "type": "image-data", "data": data.data, "mediaType": image.media_type
                })],
            }
        }
        ModelMessageContentBlock::Video(_) => {
            if let Some(text) = unsupported().filter(|t| !t.is_empty()) {
                return Ok(vec![text_value(text)]);
            }
            // AI SDK tool result parts have no video variant: video media is split into a
            // following user part by tool-result-media-projection (toolResultHasVideoMedia
            // forces textify for every provider kind), so no inline part here.
            Vec::new()
        }
        ModelMessageContentBlock::File(file) => {
            if let Some(text) = file.text.as_ref().filter(|t| !t.is_empty()) {
                return Ok(vec![text_value(text.clone())]);
            }
            if let Some(text) = unsupported().filter(|t| !t.is_empty()) {
                return Ok(vec![text_value(text)]);
            }
            match file.data_url.as_deref().and_then(data_url_to_data_content) {
                Some(data) => {
                    let mut part = Map::new();
                    part.insert("type".into(), json!("file-data"));
                    part.insert("data".into(), json!(data.data));
                    part.insert("mediaType".into(), json!(file.media_type));
                    if let Some(name) = file.name.as_ref().filter(|n| !n.is_empty()) {
                        part.insert("filename".into(), json!(name));
                    }
                    vec![Value::Object(part)]
                }
                None => vec![text_value(text_of(block))],
            }
        }
        ModelMessageContentBlock::ResourceLink(_) => vec![text_value(text_of(block))],
    })
}

fn to_ai_sdk_assistant_content(
    content: &ModelMessageContent,
    tool_calls: Option<&[ModelToolCall]>,
    options: &AiSdkMessageTransformOptions,
    strip_stored_reasoning: bool,
) -> AdapterResult<Content<AssistantContentPart>> {
    let tool_call_parts: Vec<AssistantContentPart> = tool_calls
        .unwrap_or_default()
        .iter()
        .map(|tool_call| {
            AssistantContentPart::ToolCall(ToolCallPart {
                tool_call_id: tool_call.id.clone(),
                tool_name: project_tool_name_for_provider(&tool_call.name, options),
                input: tool_call.input.clone(),
                provider_executed: None,
                provider_options: None,
            })
        })
        .collect();

    let mut content_parts: Vec<AssistantContentPart> = match content {
        ModelMessageContent::Text(text) if tool_call_parts.is_empty() => {
            return Ok(Content::Text(text.clone()));
        }
        ModelMessageContent::Text(text) if text.is_empty() => Vec::new(),
        ModelMessageContent::Text(text) => vec![AssistantContentPart::Text(TextPart {
            text: text.clone(),
            provider_options: None,
        })],
        ModelMessageContent::Blocks(blocks) => {
            let mut parts = Vec::new();
            for block in blocks {
                parts.extend(content_block_to_ai_sdk_assistant_parts(
                    block,
                    options,
                    strip_stored_reasoning,
                )?);
            }
            parts
        }
    };
    content_parts.extend(tool_call_parts);
    Ok(Content::Parts(content_parts))
}

fn assistant_text(text: String) -> Vec<AssistantContentPart> {
    if text.is_empty() {
        Vec::new()
    } else {
        vec![AssistantContentPart::Text(TextPart {
            text,
            provider_options: None,
        })]
    }
}

fn content_block_to_ai_sdk_assistant_parts(
    block: &ModelMessageContentBlock,
    options: &AiSdkMessageTransformOptions,
    strip_stored_reasoning: bool,
) -> AdapterResult<Vec<AssistantContentPart>> {
    Ok(match block {
        ModelMessageContentBlock::ToolReference(_) => {
            return Err(invalid_request(
                "Tool references must appear inside tool results",
                None,
            ));
        }
        ModelMessageContentBlock::Text(text) => assistant_text(text.text.clone()),
        ModelMessageContentBlock::Reasoning(reasoning) => {
            if strip_stored_reasoning
                && has_open_ai_stored_reasoning_item_id(reasoning.provider_options.as_ref())
            {
                // Some Responses-compatible endpoints cannot replay a store=true reasoning
                // item_reference without previousResponseId; only at the stateless Responses
                // replay boundary is that reference dropped, so tool result turns do not 5xx.
                return Ok(Vec::new());
            }
            // An empty streamed reasoning shell without text or provider metadata would be
            // taken for valid thinking by the Anthropic metadata completion on replay; the exact
            // empty shell is removed only at the request projection boundary.
            if reasoning.text.is_empty()
                && reasoning
                    .provider_options
                    .as_ref()
                    .is_none_or(Map::is_empty)
            {
                return Ok(Vec::new());
            }
            let provider_options = provider_options_for_reasoning_block(
                reasoning,
                ReasoningTransformOptions {
                    provider_kind: options.provider_kind,
                },
            );
            vec![AssistantContentPart::Reasoning(ReasoningPart {
                text: reasoning.text.clone(),
                provider_options,
            })]
        }
        ModelMessageContentBlock::Image(_)
        | ModelMessageContentBlock::Video(_)
        | ModelMessageContentBlock::File(_)
        | ModelMessageContentBlock::ResourceLink(_) => assistant_text(text_of(block)),
    })
}

fn should_strip_stored_reasoning_for_open_ai_responses_stateless_replay(
    options: &AiSdkMessageTransformOptions,
) -> bool {
    if options.provider_kind != Some(ToolTransformProviderKind::Openai) {
        return false;
    }
    if resolve_api_format(options).as_deref() != Some("openai-responses") {
        return false;
    }
    let openai_options = options
        .provider_options
        .as_ref()
        .and_then(|o| o.get("openai"))
        .and_then(Value::as_object);
    let get = |key: &str| openai_options.and_then(|o| o.get(key));
    if get("previousResponseId").is_some_and(Value::is_string) {
        return false;
    }
    if get("conversation").is_some_and(Value::is_string) {
        return false;
    }
    if get("store") == Some(&Value::Bool(false)) {
        return false;
    }
    true
}

fn resolve_api_format(options: &AiSdkMessageTransformOptions) -> Option<String> {
    if let Some(api_format) = &options.api_format {
        return Some(api_format.clone());
    }
    options
        .provider_options
        .as_ref()
        .and_then(|o| o.get("apiFormat"))
        .and_then(Value::as_str)
        .map(str::to_string)
}

/// `projectToolNameForProvider` (the name is always a string here: the contracts type it).
fn project_tool_name_for_provider(
    tool_name: &str,
    options: &AiSdkMessageTransformOptions,
) -> String {
    if !tool_name.trim().is_empty() {
        return tool_name.to_string();
    }

    if let Some(api_format) = resolve_api_format(options) {
        return if api_format == "anthropic-messages" {
            tool_name.to_string()
        } else {
            "empty_tool_name".into()
        };
    }

    // OpenAI-compatible wires do not reliably accept an empty function name, but the original
    // name stays in history for Anthropic replay; the placeholder exists only at the provider
    // projection boundary.
    if options.provider_kind == Some(ToolTransformProviderKind::Anthropic) {
        tool_name.to_string()
    } else {
        "empty_tool_name".into()
    }
}

fn has_open_ai_stored_reasoning_item_id(provider_options: Option<&Map<String, Value>>) -> bool {
    provider_options
        .and_then(|o| o.get("openai"))
        .and_then(Value::as_object)
        .and_then(|o| o.get("itemId"))
        .and_then(Value::as_str)
        .is_some_and(|id| !id.is_empty())
}

const EMPTY_USER_CONTENT_FALLBACK: &str = "(no content)";

fn to_ai_sdk_user_content(
    content: &ModelMessageContent,
    options: &AiSdkMessageTransformOptions,
) -> AdapterResult<Content<UserContentPart>> {
    // An attachment-only query can leave empty user content once the prompt attachment is split
    // off, and a blank placeholder may be trimmed by the provider into a missing prompt. The
    // fixed fallback exists only at the wire serialization boundary.
    let blocks = match content {
        ModelMessageContent::Text(text) if text.is_empty() => {
            return Ok(Content::Text(EMPTY_USER_CONTENT_FALLBACK.into()));
        }
        ModelMessageContent::Text(text) => return Ok(Content::Text(text.clone())),
        ModelMessageContent::Blocks(blocks) => blocks,
    };
    let mut parts = Vec::new();
    for block in blocks {
        parts.extend(content_block_to_ai_sdk_user_parts(block, options)?);
    }
    Ok(if parts.is_empty() {
        Content::Text(EMPTY_USER_CONTENT_FALLBACK.into())
    } else {
        Content::Parts(parts)
    })
}

fn user_text(text: String) -> UserContentPart {
    UserContentPart::Text(TextPart {
        text,
        provider_options: None,
    })
}

fn content_block_to_ai_sdk_user_parts(
    block: &ModelMessageContentBlock,
    options: &AiSdkMessageTransformOptions,
) -> AdapterResult<Vec<UserContentPart>> {
    let strip_media = options.strip_media == Some(true);
    let unsupported = || {
        unsupported_input_media_text(block, options.input_format.as_ref()).filter(|t| !t.is_empty())
    };
    Ok(match block {
        ModelMessageContentBlock::ToolReference(_) => {
            return Err(invalid_request(
                "Tool references must appear inside tool results",
                None,
            ));
        }
        ModelMessageContentBlock::Text(text) if text.text.is_empty() => Vec::new(),
        ModelMessageContentBlock::Text(text) => vec![user_text(text.text.clone())],
        ModelMessageContentBlock::Reasoning(reasoning) if reasoning.text.is_empty() => Vec::new(),
        ModelMessageContentBlock::Reasoning(reasoning) => vec![user_text(reasoning.text.clone())],
        ModelMessageContentBlock::Image(image) => {
            if strip_media {
                return Ok(vec![user_text(text_of(block))]);
            }
            if let Some(text) = unsupported() {
                return Ok(vec![user_text(text)]);
            }
            match data_url_to_data_content(&image.data_url) {
                None => vec![user_text(
                    "ERROR: Image file is empty or corrupted. Inform the user.".into(),
                )],
                Some(data) => vec![UserContentPart::Image(ImagePart {
                    image: DataContent::Text(data.data),
                    media_type: Some(image.media_type.clone()),
                    provider_options: None,
                })],
            }
        }
        ModelMessageContentBlock::Video(video) => {
            if strip_media {
                return Ok(vec![user_text(text_of(block))]);
            }
            if let Some(text) = unsupported() {
                return Ok(vec![user_text(text)]);
            }
            match data_url_to_data_content(&video.data_url) {
                None => vec![user_text(
                    "ERROR: Video file is empty or corrupted. Inform the user.".into(),
                )],
                // The AI SDK has no video part; a video/* file part is turned into a video_url
                // or video block by the patched provider packages.
                Some(data) => vec![UserContentPart::File(MessageFilePart {
                    data: DataContent::Text(data.data),
                    filename: None,
                    media_type: video.media_type.clone(),
                    provider_options: None,
                })],
            }
        }
        ModelMessageContentBlock::File(file) => {
            if let Some(text) = file.text.as_ref().filter(|t| !t.is_empty()) {
                return Ok(vec![user_text(text.clone())]);
            }
            if strip_media {
                return Ok(vec![user_text(text_of(block))]);
            }
            if let Some(text) = unsupported() {
                return Ok(vec![user_text(text)]);
            }
            match file.data_url.as_deref().and_then(data_url_to_data_content) {
                Some(data) => vec![UserContentPart::File(MessageFilePart {
                    data: DataContent::Text(data.data),
                    filename: file.name.clone(),
                    media_type: file.media_type.clone(),
                    provider_options: None,
                })],
                None => vec![user_text(text_of(block))],
            }
        }
        ModelMessageContentBlock::ResourceLink(_) => vec![user_text(text_of(block))],
    })
}

fn provider_options_for_cache_control(
    cache_control: Option<&ModelCacheControl>,
) -> Option<Map<String, Value>> {
    let cache_control = cache_control?;
    let mut anthropic = Map::new();
    anthropic.insert(
        "cacheControl".into(),
        serde_json::to_value(cache_control).unwrap_or(Value::Null),
    );
    let mut provider_options = Map::new();
    provider_options.insert("anthropic".into(), Value::Object(anthropic));
    Some(provider_options)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn messages(value: Value) -> Vec<ModelInputMessage> {
        serde_json::from_value(value).unwrap_or_else(|e| panic!("message fixture: {e}"))
    }

    #[test]
    fn projects_a_tool_turn_for_an_openai_compatible_provider() {
        let input = messages(json!([
            {"role": "system", "content": "sys"},
            {"role": "user", "content": ""},
            {"role": "assistant", "content": "", "toolCalls": [
                {"id": "c1", "name": "Read", "input": {"path": "a"}}
            ]},
            {"role": "tool", "content": "ok", "toolCallId": "c1", "toolName": "Read"}
        ]));
        let options = AiSdkMessageTransformOptions {
            provider_kind: Some(ToolTransformProviderKind::OpenaiCompatible),
            ..Default::default()
        };
        let out = to_ai_sdk_messages(&input, &options).unwrap_or_else(|e| panic!("{e}"));
        assert_eq!(
            serde_json::to_string(&out).unwrap_or_default(),
            concat!(
                r#"[{"role":"system","content":"sys"},{"role":"user","content":"(no content)"},"#,
                r#"{"role":"assistant","content":[{"type":"tool-call","toolCallId":"c1","toolName":"Read","input":{"path":"a"}}]},"#,
                r#"{"role":"tool","content":[{"type":"tool-result","toolCallId":"c1","toolName":"Read","output":{"type":"text","value":"ok"}}]}]"#
            )
        );
        let missing = messages(json!([{"role": "tool", "content": "x"}]));
        assert_eq!(
            to_ai_sdk_messages(&missing, &options)
                .err()
                .map(|e| e.message),
            Some("Tool model messages require toolCallId and toolName".into())
        );
    }
}
