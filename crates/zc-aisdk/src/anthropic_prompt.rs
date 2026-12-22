//! `convertToAnthropicMessagesPrompt` and `groupIntoBlocks` of `@ai-sdk/anthropic` 3.0.81
//! (`src/convert-to-anthropic-messages-prompt.ts`) with ZCodium's patch
//! (`patches/@ai-sdk__anthropic@3.0.81.patch`: a `video/*` file part becomes a `video` block
//! with a base64 source, shaped like an image block).
//!
//! Every wire object is built in the SDK's key order; `cache_control: undefined` slots are kept
//! so a later assignment lands where JavaScript puts it.
//!
//! Not ported (no ZCodium caller can produce them; lanes/m1/API.md section 4): the replay of
//! provider-executed tool results of code execution, web fetch, tool search, advisor and MCP
//! tools inside assistant messages, and `mcp_tool_use` tool calls. Such a part produces the
//! SDK's generic warning `provider executed tool result for tool <name> is not supported` (or,
//! for an MCP call, is sent as the plain `server_tool_use` / warning the other branches give).
//! Web search results, which the adapters' provider tool produces, are ported.

use serde_json::{Map, Value, json};
use zc_schema::schema::{Schema, array, boolean, literal, object, string};

use crate::anthropic_tools::{CacheControlValidator, ToolNameMapping};
use crate::error::AiError;
use crate::http::{ParseResult, safe_parse_json, validate_types};
use crate::types::{
    AssistantPart, FileData, Message, Prompt, ProviderOptions, ToolPart, ToolResultOutput,
    UserPart, Warning,
};
use crate::util::{JsObject, base64_decode, base64_encode};

/// The converted prompt: the system blocks and the messages.
#[derive(Debug, Clone, Default)]
pub struct AnthropicMessagesPrompt {
    /// The top-level `system` (`None` = `undefined`).
    pub system: Option<Vec<Value>>,
    /// The messages.
    pub messages: Vec<Value>,
}

/// The result of [`convert_to_anthropic_messages_prompt`].
#[derive(Debug, Clone, Default)]
pub struct ConvertedPrompt {
    /// The prompt.
    pub prompt: AnthropicMessagesPrompt,
    /// Betas the prompt needs, in insertion order.
    pub betas: Vec<String>,
}

/// `anthropicFilePartProviderOptions`.
pub fn anthropic_file_part_options_schema() -> Schema {
    object([
        ("citations", object([("enabled", boolean())]).optional()),
        ("title", string().optional()),
        ("context", string().optional()),
    ])
}

/// `anthropicReasoningMetadataSchema`.
pub fn anthropic_reasoning_metadata_schema() -> Schema {
    object([
        ("signature", string().optional()),
        ("redactedData", string().optional()),
    ])
}

/// `webSearch_20250305OutputSchema`.
pub fn web_search_output_schema() -> Schema {
    array(object([
        ("url", string()),
        ("title", string().nullable()),
        ("pageAge", string().nullable()),
        ("encryptedContent", string()),
        ("type", literal("web_search_result")),
    ]))
}

/// `parseProviderOptions({ provider: "anthropic", providerOptions, schema })`.
pub(crate) fn parse_anthropic_options(
    provider: &str,
    options: Option<&ProviderOptions>,
    schema: &Schema,
) -> Result<Option<Map<String, Value>>, AiError> {
    let Some(value) = options
        .and_then(|o| o.get(provider))
        .filter(|v| !v.is_null())
    else {
        return Ok(None);
    };
    match validate_types(value, schema) {
        Ok(Value::Object(map)) => Ok(Some(map)),
        Ok(_) => Ok(Some(Map::new())),
        Err(cause) => Err(AiError::InvalidArgument {
            argument: "providerOptions".into(),
            message: format!("invalid {provider} provider options"),
            value: None,
            cause: Some(Box::new(cause)),
        }),
    }
}

fn add_beta(betas: &mut Vec<String>, beta: &str) {
    if !betas.iter().any(|b| b == beta) {
        betas.push(beta.to_string());
    }
}

/// `isUrlData`: a URL value or a string starting with `http://` / `https://`.
fn url_of(data: &FileData) -> Option<String> {
    match data {
        FileData::Url(url) => Some(url.clone()),
        FileData::Base64(text) => {
            let lower = text.get(..8).unwrap_or(text).to_ascii_lowercase();
            (lower.starts_with("http://") || lower.starts_with("https://")).then(|| text.clone())
        }
        FileData::Bytes(_) => None,
    }
}

/// `convertToBase64`: strings pass through, bytes are encoded.
fn to_base64(data: &FileData) -> String {
    match data {
        FileData::Bytes(bytes) => base64_encode(bytes),
        FileData::Base64(text) | FileData::Url(text) => text.clone(),
    }
}

/// `convertToString`: base64 text or bytes decoded as UTF-8 (invalid sequences replaced).
fn to_text(data: &FileData) -> Result<String, AiError> {
    match data {
        FileData::Base64(text) => {
            let bytes = base64_decode(text).ok_or_else(|| {
                AiError::Message("The string to be decoded is not correctly encoded.".into())
            })?;
            Ok(String::from_utf8_lossy(&bytes).into_owned())
        }
        FileData::Bytes(bytes) => Ok(String::from_utf8_lossy(bytes).into_owned()),
        FileData::Url(_) => Err(AiError::UnsupportedFunctionality {
            functionality: "URL-based text documents are not supported for citations".into(),
        }),
    }
}

/// `extractErrorValue`: the `errorCode` of a provider-executed error result.
fn extract_error_code(value: &Value) -> Option<Value> {
    let object = match value {
        Value::String(text) => match safe_parse_json(text, None) {
            ParseResult::Success { value, .. } if value.is_object() => value,
            ParseResult::Success { value, .. } if value.is_array() => value,
            _ => json!({ "errorCode": "unavailable" }),
        },
        Value::Object(_) | Value::Array(_) => value.clone(),
        _ => json!({}),
    };
    object.get("errorCode").filter(|v| !v.is_null()).cloned()
}

enum Block<'a> {
    System(Vec<&'a Message>),
    Assistant(Vec<&'a Message>),
    User(Vec<&'a Message>),
}

/// `groupIntoBlocks`: consecutive system, assistant, and user-or-tool messages.
fn group_into_blocks(prompt: &Prompt) -> Vec<Block<'_>> {
    let mut blocks: Vec<Block<'_>> = Vec::new();
    for message in prompt {
        match message {
            Message::System { .. } => match blocks.last_mut() {
                Some(Block::System(list)) => list.push(message),
                _ => blocks.push(Block::System(vec![message])),
            },
            Message::Assistant { .. } => match blocks.last_mut() {
                Some(Block::Assistant(list)) => list.push(message),
                _ => blocks.push(Block::Assistant(vec![message])),
            },
            Message::User { .. } | Message::Tool { .. } => match blocks.last_mut() {
                Some(Block::User(list)) => list.push(message),
                _ => blocks.push(Block::User(vec![message])),
            },
        }
    }
    blocks
}

struct Converter<'a> {
    warnings: &'a mut Vec<Warning>,
    validator: &'a mut CacheControlValidator,
    mapping: &'a ToolNameMapping,
    send_reasoning: bool,
    betas: Vec<String>,
}

fn document_options(
    options: Option<&ProviderOptions>,
) -> Result<(bool, Option<Value>, Option<String>), AiError> {
    let parsed =
        parse_anthropic_options("anthropic", options, &anthropic_file_part_options_schema())?;
    let enabled = parsed
        .as_ref()
        .and_then(|o| o.get("citations"))
        .and_then(|c| c.get("enabled"))
        .and_then(Value::as_bool)
        .unwrap_or(false);
    let title = parsed.as_ref().and_then(|o| o.get("title")).cloned();
    let context = parsed
        .as_ref()
        .and_then(|o| o.get("context"))
        .and_then(Value::as_str)
        .filter(|c| !c.is_empty())
        .map(str::to_string);
    Ok((enabled, title, context))
}

impl Converter<'_> {
    fn user_file(
        &mut self,
        part: &crate::types::FilePart,
        cache_control: Option<Value>,
    ) -> Result<Value, AiError> {
        let media_type = part.media_type.as_str();
        let mut block = JsObject::new();
        if media_type.starts_with("image/") {
            block.set("type", Some(json!("image")));
            let source = match url_of(&part.data) {
                Some(url) => json!({ "type": "url", "url": url }),
                None => json!({
                    "type": "base64",
                    "media_type": if media_type == "image/*" { "image/jpeg" } else { media_type },
                    "data": to_base64(&part.data),
                }),
            };
            block.set("source", Some(source));
            block.set("cache_control", cache_control);
        } else if media_type.starts_with("video/") {
            block.set("type", Some(json!("video")));
            block.set(
                "source",
                Some(json!({
                    "type": "base64",
                    "media_type": media_type,
                    "data": to_base64(&part.data),
                })),
            );
            block.set("cache_control", cache_control);
        } else if media_type == "application/pdf" || media_type == "text/plain" {
            let pdf = media_type == "application/pdf";
            if pdf {
                add_beta(&mut self.betas, "pdfs-2024-09-25");
            }
            let (citations, title, context) = document_options(part.provider_options.as_ref())?;
            block.set("type", Some(json!("document")));
            let source = match url_of(&part.data) {
                Some(url) => json!({ "type": "url", "url": url }),
                None if pdf => json!({
                    "type": "base64",
                    "media_type": "application/pdf",
                    "data": to_base64(&part.data),
                }),
                None => json!({
                    "type": "text",
                    "media_type": "text/plain",
                    "data": to_text(&part.data)?,
                }),
            };
            block.set("source", Some(source));
            block.set(
                "title",
                title.or_else(|| part.filename.clone().map(Value::String)),
            );
            if let Some(context) = context {
                block.set("context", Some(json!(context)));
            }
            if citations {
                block.set("citations", Some(json!({ "enabled": true })));
            }
            block.set("cache_control", cache_control);
        } else {
            return Err(AiError::UnsupportedFunctionality {
                functionality: format!("media type: {media_type}"),
            });
        }
        Ok(block.to_value())
    }

    fn tool_result_content(&mut self, output: &ToolResultOutput) -> Value {
        match output {
            ToolResultOutput::Content { value } => {
                let mut items = Vec::new();
                for part in value {
                    let kind = part.get("type").and_then(Value::as_str).unwrap_or_default();
                    let field = |key: &str| part.get(key).cloned().unwrap_or(Value::Null);
                    match kind {
                        "text" => items.push(json!({ "type": "text", "text": field("text") })),
                        "image-data" => items.push(json!({
                            "type": "image",
                            "source": {
                                "type": "base64",
                                "media_type": field("mediaType"),
                                "data": field("data"),
                            },
                        })),
                        "image-url" => items.push(json!({
                            "type": "image",
                            "source": { "type": "url", "url": field("url") },
                        })),
                        "file-url" => items.push(json!({
                            "type": "document",
                            "source": { "type": "url", "url": field("url") },
                        })),
                        "file-data" => {
                            let media_type = field("mediaType");
                            if media_type == "application/pdf" {
                                add_beta(&mut self.betas, "pdfs-2024-09-25");
                                items.push(json!({
                                    "type": "document",
                                    "source": {
                                        "type": "base64",
                                        "media_type": media_type,
                                        "data": field("data"),
                                    },
                                }));
                            } else {
                                self.warnings.push(Warning::Other {
                                    message: format!(
                                        "unsupported tool content part type: {kind} with media type: {}",
                                        media_type.as_str().unwrap_or("undefined")
                                    ),
                                });
                            }
                        }
                        "custom" => {
                            let anthropic =
                                part.get("providerOptions").and_then(|o| o.get("anthropic"));
                            if anthropic
                                .and_then(|a| a.get("type"))
                                .and_then(Value::as_str)
                                == Some("tool-reference")
                            {
                                let mut reference = JsObject::new();
                                reference.set("type", Some(json!("tool_reference")));
                                reference.set(
                                    "tool_name",
                                    anthropic.and_then(|a| a.get("toolName")).cloned(),
                                );
                                items.push(reference.to_value());
                            } else {
                                self.warnings.push(Warning::Other {
                                    message: "unsupported custom tool content part".into(),
                                });
                            }
                        }
                        _ => self.warnings.push(Warning::Other {
                            message: format!("unsupported tool content part type: {kind}"),
                        }),
                    }
                }
                Value::Array(items)
            }
            ToolResultOutput::Text { value, .. } | ToolResultOutput::ErrorText { value, .. } => {
                json!(value)
            }
            ToolResultOutput::ExecutionDenied { reason, .. } => json!(
                reason
                    .clone()
                    .unwrap_or_else(|| "Tool execution denied.".to_string())
            ),
            ToolResultOutput::Json { value, .. } | ToolResultOutput::ErrorJson { value, .. } => {
                json!(zc_json::stringify::to_string(value))
            }
        }
    }

    fn user_block(&mut self, messages: &[&Message]) -> Result<Value, AiError> {
        let mut content = Vec::new();
        for message in messages {
            match message {
                Message::User {
                    content: parts,
                    provider_options,
                } => {
                    for (j, part) in parts.iter().enumerate() {
                        let is_last = j + 1 == parts.len();
                        let part_options = match part {
                            UserPart::Text(t) => t.provider_options.as_ref(),
                            UserPart::File(f) => f.provider_options.as_ref(),
                        };
                        let cache_control = self
                            .validator
                            .get_cache_control(part_options, "user message part", true)
                            .or_else(|| {
                                if is_last {
                                    self.validator.get_cache_control(
                                        provider_options.as_ref(),
                                        "user message",
                                        true,
                                    )
                                } else {
                                    None
                                }
                            });
                        match part {
                            UserPart::Text(text) => {
                                let mut block = JsObject::new();
                                block.set("type", Some(json!("text")));
                                block.set("text", Some(json!(text.text)));
                                block.set("cache_control", cache_control);
                                content.push(block.to_value());
                            }
                            UserPart::File(file) => {
                                content.push(self.user_file(file, cache_control)?)
                            }
                        }
                    }
                }
                Message::Tool {
                    content: parts,
                    provider_options,
                } => {
                    for (i, part) in parts.iter().enumerate() {
                        let ToolPart::ToolResult(part) = part else {
                            continue;
                        };
                        let is_last = i + 1 == parts.len();
                        let output_options = output_provider_options(&part.output);
                        let cache_control = self
                            .validator
                            .get_cache_control(
                                part.provider_options.as_ref(),
                                "tool result part",
                                true,
                            )
                            .or_else(|| {
                                self.validator.get_cache_control(
                                    output_options.as_ref(),
                                    "tool result output",
                                    true,
                                )
                            })
                            .or_else(|| {
                                if is_last {
                                    self.validator.get_cache_control(
                                        provider_options.as_ref(),
                                        "tool result message",
                                        true,
                                    )
                                } else {
                                    None
                                }
                            });
                        let value = self.tool_result_content(&part.output);
                        let is_error = matches!(
                            part.output,
                            ToolResultOutput::ErrorText { .. } | ToolResultOutput::ErrorJson { .. }
                        );
                        let mut block = JsObject::new();
                        block.set("type", Some(json!("tool_result")));
                        block.set("tool_use_id", Some(json!(part.tool_call_id)));
                        block.set("content", Some(value));
                        block.set("is_error", is_error.then_some(json!(true)));
                        block.set("cache_control", cache_control);
                        content.push(block.to_value());
                    }
                }
                _ => {}
            }
        }
        Ok(json!({ "role": "user", "content": content }))
    }

    fn reasoning(
        &mut self,
        part: &crate::types::ReasoningPart,
        content: &mut Vec<Value>,
    ) -> Result<(), AiError> {
        if !self.send_reasoning {
            self.warnings.push(Warning::Other {
                message: "sending reasoning content is disabled for this model".into(),
            });
            return Ok(());
        }
        let metadata = parse_anthropic_options(
            "anthropic",
            part.provider_options.as_ref(),
            &anthropic_reasoning_metadata_schema(),
        )?;
        let signature = metadata.as_ref().and_then(|m| m.get("signature")).cloned();
        let redacted = metadata
            .as_ref()
            .and_then(|m| m.get("redactedData"))
            .cloned();
        match (metadata.is_some(), signature, redacted) {
            (true, Some(signature), _) => {
                self.validator.get_cache_control(
                    part.provider_options.as_ref(),
                    "thinking block",
                    false,
                );
                content.push(json!({
                    "type": "thinking",
                    "thinking": part.text,
                    "signature": signature,
                }));
            }
            (true, None, Some(data)) => {
                self.validator.get_cache_control(
                    part.provider_options.as_ref(),
                    "redacted thinking block",
                    false,
                );
                content.push(json!({ "type": "redacted_thinking", "data": data }));
            }
            _ => self.warnings.push(Warning::Other {
                message: "unsupported reasoning metadata".into(),
            }),
        }
        Ok(())
    }

    fn provider_executed_call(
        &mut self,
        part: &crate::types::ToolCallPart,
        cache_control: Option<Value>,
        content: &mut Vec<Value>,
    ) {
        let provider_name = self.mapping.to_provider_tool_name(&part.tool_name);
        let input_type = part
            .input
            .as_object()
            .and_then(|o| o.get("type"))
            .and_then(Value::as_str);
        let server_tool_use = |name: Value, input: Value, cache_control: Option<Value>| {
            let mut block = JsObject::new();
            block.set("type", Some(json!("server_tool_use")));
            block.set("id", Some(json!(part.tool_call_id)));
            block.set("name", Some(name));
            block.set("input", Some(input));
            block.set("cache_control", cache_control);
            block.to_value()
        };
        if provider_name == "code_execution"
            && matches!(
                input_type,
                Some("bash_code_execution" | "text_editor_code_execution")
            )
        {
            content.push(server_tool_use(
                json!(input_type),
                part.input.clone(),
                cache_control,
            ));
        } else if provider_name == "code_execution" && input_type == Some("programmatic-tool-call")
        {
            let mut input = part.input.as_object().cloned().unwrap_or_default();
            input.remove("type");
            content.push(server_tool_use(
                json!("code_execution"),
                Value::Object(input),
                cache_control,
            ));
        } else if matches!(
            provider_name.as_str(),
            "code_execution"
                | "web_fetch"
                | "web_search"
                | "tool_search_tool_regex"
                | "tool_search_tool_bm25"
        ) {
            content.push(server_tool_use(
                json!(provider_name),
                part.input.clone(),
                cache_control,
            ));
        } else if provider_name == "advisor" {
            content.push(server_tool_use(json!("advisor"), json!({}), cache_control));
        } else {
            self.warnings.push(Warning::Other {
                message: format!(
                    "provider executed tool call for tool {} is not supported",
                    part.tool_name
                ),
            });
        }
    }

    fn provider_executed_result(
        &mut self,
        part: &crate::types::ToolResultPart,
        cache_control: Option<Value>,
        content: &mut Vec<Value>,
    ) -> Result<(), AiError> {
        let provider_name = self.mapping.to_provider_tool_name(&part.tool_name);
        if provider_name != "web_search" {
            self.warnings.push(Warning::Other {
                message: format!(
                    "provider executed tool result for tool {} is not supported",
                    part.tool_name
                ),
            });
            return Ok(());
        }
        let mut block = JsObject::new();
        block.set("type", Some(json!("web_search_tool_result")));
        block.set("tool_use_id", Some(json!(part.tool_call_id)));
        match &part.output {
            ToolResultOutput::ErrorJson { value, .. } => {
                let code = extract_error_code(value).unwrap_or_else(|| json!("unavailable"));
                block.set(
                    "content",
                    Some(json!({ "type": "web_search_tool_result_error", "error_code": code })),
                );
            }
            ToolResultOutput::Json { value, .. } => {
                let results = validate_types(value, &web_search_output_schema())?;
                let mapped: Vec<Value> = results
                    .as_array()
                    .map(|items| {
                        items
                            .iter()
                            .map(|r| {
                                let mut item = JsObject::new();
                                for (to, from) in [
                                    ("url", "url"),
                                    ("title", "title"),
                                    ("page_age", "pageAge"),
                                    ("encrypted_content", "encryptedContent"),
                                    ("type", "type"),
                                ] {
                                    item.set(to, r.get(from).cloned());
                                }
                                item.to_value()
                            })
                            .collect()
                    })
                    .unwrap_or_default();
                block.set("content", Some(Value::Array(mapped)));
            }
            other => {
                self.warnings.push(Warning::Other {
                    message: format!(
                        "provider executed tool result output type {} for tool {} is not supported",
                        output_type(other),
                        part.tool_name
                    ),
                });
                return Ok(());
            }
        }
        block.set("cache_control", cache_control);
        content.push(block.to_value());
        Ok(())
    }

    fn assistant_block(
        &mut self,
        messages: &[&Message],
        is_last_block: bool,
    ) -> Result<Value, AiError> {
        let mut content = Vec::new();
        for (j, message) in messages.iter().enumerate() {
            let Message::Assistant {
                content: parts,
                provider_options,
            } = message
            else {
                continue;
            };
            let is_last_message = j + 1 == messages.len();
            for (k, part) in parts.iter().enumerate() {
                let is_last_part = k + 1 == parts.len();
                let part_options = match part {
                    AssistantPart::Text(p) => p.provider_options.as_ref(),
                    AssistantPart::File(p) => p.provider_options.as_ref(),
                    AssistantPart::Reasoning(p) => p.provider_options.as_ref(),
                    AssistantPart::ToolCall(p) => p.provider_options.as_ref(),
                    AssistantPart::ToolResult(p) => p.provider_options.as_ref(),
                };
                let cache_control = self
                    .validator
                    .get_cache_control(part_options, "assistant message part", true)
                    .or_else(|| {
                        if is_last_part {
                            self.validator.get_cache_control(
                                provider_options.as_ref(),
                                "assistant message",
                                true,
                            )
                        } else {
                            None
                        }
                    });
                match part {
                    AssistantPart::Text(text) => {
                        let compaction = text
                            .provider_options
                            .as_ref()
                            .and_then(|o| o.get("anthropic"))
                            .and_then(|a| a.get("type"))
                            .and_then(Value::as_str)
                            == Some("compaction");
                        let mut block = JsObject::new();
                        if compaction {
                            block.set("type", Some(json!("compaction")));
                            block.set("content", Some(json!(text.text)));
                        } else {
                            let value = if is_last_block && is_last_message && is_last_part {
                                js_trim(&text.text).to_string()
                            } else {
                                text.text.clone()
                            };
                            block.set("type", Some(json!("text")));
                            block.set("text", Some(json!(value)));
                        }
                        block.set("cache_control", cache_control);
                        content.push(block.to_value());
                    }
                    AssistantPart::Reasoning(reasoning) => {
                        self.reasoning(reasoning, &mut content)?
                    }
                    AssistantPart::ToolCall(call) => {
                        if call.provider_executed == Some(true) {
                            self.provider_executed_call(call, cache_control, &mut content);
                            continue;
                        }
                        let caller = call
                            .provider_options
                            .as_ref()
                            .and_then(|o| o.get("anthropic"))
                            .and_then(|a| a.get("caller"))
                            .filter(|c| truthy_value(c))
                            .and_then(|caller| {
                                let kind = caller.get("type").and_then(Value::as_str);
                                let tool_id = caller.get("toolId").filter(|t| truthy_value(t));
                                match (kind, tool_id) {
                                    (
                                        Some(
                                            kind @ ("code_execution_20250825"
                                            | "code_execution_20260120"),
                                        ),
                                        Some(tool_id),
                                    ) => Some(json!({ "type": kind, "tool_id": tool_id })),
                                    (Some("direct"), _) => Some(json!({ "type": "direct" })),
                                    _ => None,
                                }
                            });
                        let mut block = JsObject::new();
                        block.set("type", Some(json!("tool_use")));
                        block.set("id", Some(json!(call.tool_call_id)));
                        block.set("name", Some(json!(call.tool_name)));
                        block.set("input", Some(call.input.clone()));
                        if let Some(caller) = caller {
                            block.set("caller", Some(caller));
                        }
                        block.set("cache_control", cache_control);
                        content.push(block.to_value());
                    }
                    AssistantPart::ToolResult(result) => {
                        self.provider_executed_result(result, cache_control, &mut content)?
                    }
                    AssistantPart::File(_) => {}
                }
            }
        }
        Ok(json!({ "role": "assistant", "content": content }))
    }
}

fn truthy_value(value: &Value) -> bool {
    crate::anthropic_tools::truthy(value)
}

/// `String.prototype.trim` (JavaScript whitespace).
fn js_trim(text: &str) -> &str {
    text.trim_matches(zc_json::number::is_js_whitespace)
}

fn output_type(output: &ToolResultOutput) -> &'static str {
    match output {
        ToolResultOutput::Text { .. } => "text",
        ToolResultOutput::Json { .. } => "json",
        ToolResultOutput::ExecutionDenied { .. } => "execution-denied",
        ToolResultOutput::ErrorText { .. } => "error-text",
        ToolResultOutput::ErrorJson { .. } => "error-json",
        ToolResultOutput::Content { .. } => "content",
    }
}

/// The provider options of a tool result output: its own, or those of the first content part
/// that has some.
fn output_provider_options(output: &ToolResultOutput) -> Option<ProviderOptions> {
    match output {
        ToolResultOutput::Text {
            provider_options, ..
        }
        | ToolResultOutput::Json {
            provider_options, ..
        }
        | ToolResultOutput::ExecutionDenied {
            provider_options, ..
        }
        | ToolResultOutput::ErrorText {
            provider_options, ..
        }
        | ToolResultOutput::ErrorJson {
            provider_options, ..
        } => provider_options.clone(),
        ToolResultOutput::Content { value } => value
            .iter()
            .find_map(|part| part.get("providerOptions").filter(|o| !o.is_null()))
            .and_then(Value::as_object)
            .cloned(),
    }
}

/// `convertToAnthropicMessagesPrompt`.
pub fn convert_to_anthropic_messages_prompt(
    prompt: &Prompt,
    send_reasoning: bool,
    warnings: &mut Vec<Warning>,
    validator: &mut CacheControlValidator,
    mapping: &ToolNameMapping,
) -> Result<ConvertedPrompt, AiError> {
    let blocks = group_into_blocks(prompt);
    let count = blocks.len();
    let mut converter = Converter {
        warnings,
        validator,
        mapping,
        send_reasoning,
        betas: Vec::new(),
    };
    let mut system: Option<Vec<Value>> = None;
    let mut messages = Vec::new();
    for (i, block) in blocks.iter().enumerate() {
        match block {
            Block::System(list) => {
                let content: Vec<Value> = list
                    .iter()
                    .map(|message| {
                        let (text, options) = match message {
                            Message::System {
                                content,
                                provider_options,
                            } => (content.clone(), provider_options.as_ref()),
                            _ => (String::new(), None),
                        };
                        let mut block = JsObject::new();
                        block.set("type", Some(json!("text")));
                        block.set("text", Some(json!(text)));
                        block.set(
                            "cache_control",
                            converter
                                .validator
                                .get_cache_control(options, "system message", true),
                        );
                        block.to_value()
                    })
                    .collect();
                if system.is_none() {
                    system = Some(content);
                } else {
                    messages.push(json!({ "role": "system", "content": content }));
                    add_beta(&mut converter.betas, "mid-conversation-system-2026-04-07");
                }
            }
            Block::User(list) => messages.push(converter.user_block(list)?),
            Block::Assistant(list) => {
                messages.push(converter.assistant_block(list, i + 1 == count)?)
            }
        }
    }
    Ok(ConvertedPrompt {
        prompt: AnthropicMessagesPrompt { system, messages },
        betas: converter.betas,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::types::{FilePart, TextPart};

    #[test]
    fn video_parts_follow_the_patch_and_unknown_media_types_fail() {
        let prompt = vec![Message::User {
            content: vec![
                UserPart::File(FilePart {
                    media_type: "video/mp4".into(),
                    filename: None,
                    data: FileData::Bytes(vec![1, 2, 3]),
                    provider_options: None,
                }),
                UserPart::Text(TextPart {
                    text: "t".into(),
                    provider_options: None,
                }),
            ],
            provider_options: None,
        }];
        let mut warnings = Vec::new();
        let mut validator = CacheControlValidator::new();
        let converted = convert_to_anthropic_messages_prompt(
            &prompt,
            true,
            &mut warnings,
            &mut validator,
            &ToolNameMapping::default(),
        )
        .expect("converts");
        assert_eq!(
            zc_json::stringify::to_string(&converted.prompt.messages[0]["content"][0]),
            r#"{"type":"video","source":{"type":"base64","media_type":"video/mp4","data":"AQID"}}"#
        );
        let bad = vec![Message::User {
            content: vec![UserPart::File(FilePart {
                media_type: "application/zip".into(),
                filename: None,
                data: FileData::Base64("AA==".into()),
                provider_options: None,
            })],
            provider_options: None,
        }];
        let error = convert_to_anthropic_messages_prompt(
            &bad,
            true,
            &mut warnings,
            &mut validator,
            &ToolNameMapping::default(),
        )
        .expect_err("unsupported");
        assert_eq!(
            error.message(),
            "'media type: application/zip' functionality not supported."
        );
    }
}
