//! `convertToOpenAIResponsesInput` of `@ai-sdk/openai` 3.0.65
//! (`src/responses/convert-to-openai-responses-input.ts`): the prompt as Responses API input
//! items, in the SDK's key order.
//!
//! The branches that need an OpenAI provider tool in the request (`local_shell`, `shell`,
//! `apply_patch`, `tool_search`, custom tools) are not ported: they are reachable only when such a
//! tool is passed, and no ZCodium caller passes one (the adapters encode provider-native tools for
//! the Anthropic kind only; lanes/m1/API.md section 4). Without those tools the SDK takes the
//! function-call branches ported here.

use std::collections::HashMap;

use serde_json::{Map, Value, json};
use zc_schema::schema::{Schema, object, string};

use crate::anthropic_prompt::parse_anthropic_options;
use crate::error::AiError;
use crate::types::{
    AssistantPart, FileData, Message, Prompt, ProviderOptions, ToolPart, ToolResultOutput,
    UserPart, Warning,
};
use crate::util::{JsObject, base64_encode};

/// How system messages are sent (`systemMessageMode`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SystemMessageMode {
    /// `{ role: "system" }`.
    System,
    /// `{ role: "developer" }`.
    Developer,
    /// Dropped with a warning.
    Remove,
}

/// The inputs of [`convert_to_openai_responses_input`].
pub struct ResponsesInputOptions<'a> {
    /// How system messages are sent.
    pub system_message_mode: SystemMessageMode,
    /// `openai` (or `azure`).
    pub provider_options_name: &'a str,
    /// Prefixes of file ids (`file-`).
    pub file_id_prefixes: Option<&'a [String]>,
    /// `passThroughUnsupportedFiles`.
    pub pass_through_unsupported_files: bool,
    /// `store` (default true).
    pub store: bool,
    /// `conversation` is set.
    pub has_conversation: bool,
    /// `previousResponseId` is set.
    pub has_previous_response_id: bool,
}

/// `openaiResponsesReasoningProviderOptionsSchema`.
pub fn openai_responses_reasoning_options_schema() -> Schema {
    object([
        ("itemId", string().nullish()),
        ("reasoningEncryptedContent", string().nullish()),
    ])
}

fn is_file_id(data: &str, prefixes: Option<&[String]>) -> bool {
    prefixes.is_some_and(|p| p.iter().any(|prefix| data.starts_with(prefix.as_str())))
}

fn base64_of(data: &FileData) -> String {
    match data {
        FileData::Bytes(bytes) => base64_encode(bytes),
        FileData::Base64(text) | FileData::Url(text) => text.clone(),
    }
}

/// `JSON.stringify(input === undefined ? {} : input)`.
fn serialize_arguments(input: &Value) -> String {
    zc_json::stringify::to_string(input)
}

fn option_of<'a>(options: Option<&'a ProviderOptions>, name: &str, key: &str) -> Option<&'a Value> {
    options
        .and_then(|o| o.get(name))
        .and_then(|o| o.get(key))
        .filter(|v| !v.is_null())
}

fn content_item(
    item: &Value,
    name: &str,
    warnings: &mut Vec<Warning>,
    custom: bool,
) -> Option<Value> {
    let field = |key: &str| item.get(key).cloned().unwrap_or(Value::Null);
    let text = |key: &str| {
        item.get(key)
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string()
    };
    let detail = item
        .get("providerOptions")
        .and_then(|o| o.get(name))
        .and_then(|o| o.get("imageDetail"))
        .cloned();
    let kind = item.get("type").and_then(Value::as_str).unwrap_or_default();
    let mut out = JsObject::new();
    match kind {
        "text" => {
            out.set("type", Some(json!("input_text")));
            out.set("text", Some(field("text")));
        }
        "image-data" => {
            out.set("type", Some(json!("input_image")));
            out.set(
                "image_url",
                Some(json!(format!(
                    "data:{};base64,{}",
                    text("mediaType"),
                    text("data")
                ))),
            );
            out.set("detail", detail);
        }
        "image-url" => {
            out.set("type", Some(json!("input_image")));
            out.set("image_url", Some(field("url")));
            out.set("detail", detail);
        }
        "file-data" => {
            out.set("type", Some(json!("input_file")));
            out.set(
                "filename",
                Some(
                    item.get("filename")
                        .filter(|f| !f.is_null())
                        .cloned()
                        .unwrap_or(json!("data")),
                ),
            );
            out.set(
                "file_data",
                Some(json!(format!(
                    "data:{};base64,{}",
                    text("mediaType"),
                    text("data")
                ))),
            );
        }
        "file-url" => {
            out.set("type", Some(json!("input_file")));
            out.set("file_url", Some(field("url")));
        }
        _ => {
            let prefix = if custom {
                "unsupported custom tool content part type"
            } else {
                "unsupported tool content part type"
            };
            warnings.push(Warning::Other {
                message: format!("{prefix}: {kind}"),
            });
            return None;
        }
    }
    Some(out.to_value())
}

/// The JSON of a reasoning prompt part, as `JSON.stringify(part)` prints it.
fn reasoning_part_json(part: &crate::types::ReasoningPart) -> String {
    let mut out = Map::new();
    out.insert("type".into(), json!("reasoning"));
    out.insert("text".into(), json!(part.text));
    if let Some(options) = &part.provider_options {
        out.insert("providerOptions".into(), Value::Object(options.clone()));
    }
    zc_json::stringify::to_string(&Value::Object(out))
}

/// `convertToOpenAIResponsesInput`: the input items and warnings.
pub fn convert_to_openai_responses_input(
    prompt: &Prompt,
    options: &ResponsesInputOptions<'_>,
) -> Result<(Vec<Value>, Vec<Warning>), AiError> {
    let name = options.provider_options_name;
    let store = options.store;
    let mut input: Vec<JsObject> = Vec::new();
    let mut warnings = Vec::new();
    let mut processed_approvals: Vec<String> = Vec::new();
    let item = |pairs: &[(&str, Option<Value>)]| {
        let mut object = JsObject::new();
        for (key, value) in pairs {
            object.set(key, value.clone());
        }
        object
    };
    for message in prompt {
        match message {
            Message::System { content, .. } => match options.system_message_mode {
                SystemMessageMode::System => input.push(item(&[
                    ("role", Some(json!("system"))),
                    ("content", Some(json!(content))),
                ])),
                SystemMessageMode::Developer => input.push(item(&[
                    ("role", Some(json!("developer"))),
                    ("content", Some(json!(content))),
                ])),
                SystemMessageMode::Remove => warnings.push(Warning::Other {
                    message: "system messages are removed for this model".into(),
                }),
            },
            Message::User { content, .. } => {
                let mut parts = Vec::new();
                for (index, part) in content.iter().enumerate() {
                    match part {
                        UserPart::Text(text) => {
                            parts.push(json!({ "type": "input_text", "text": text.text }));
                        }
                        UserPart::File(file) => {
                            let media_type = if file.media_type == "image/*" {
                                "image/jpeg"
                            } else {
                                file.media_type.as_str()
                            };
                            let file_id = match &file.data {
                                FileData::Base64(text)
                                    if is_file_id(text, options.file_id_prefixes) =>
                                {
                                    Some(text.clone())
                                }
                                _ => None,
                            };
                            let mut out = JsObject::new();
                            if media_type.starts_with("image/") {
                                out.set("type", Some(json!("input_image")));
                                match (&file.data, &file_id) {
                                    (FileData::Url(url), _) => {
                                        out.set("image_url", Some(json!(url)))
                                    }
                                    (_, Some(id)) => out.set("file_id", Some(json!(id))),
                                    _ => out.set(
                                        "image_url",
                                        Some(json!(format!(
                                            "data:{media_type};base64,{}",
                                            base64_of(&file.data)
                                        ))),
                                    ),
                                }
                                out.set(
                                    "detail",
                                    option_of(file.provider_options.as_ref(), name, "imageDetail")
                                        .cloned(),
                                );
                            } else if let FileData::Url(url) = &file.data {
                                out.set("type", Some(json!("input_file")));
                                out.set("file_url", Some(json!(url)));
                            } else {
                                if media_type != "application/pdf"
                                    && !options.pass_through_unsupported_files
                                {
                                    return Err(AiError::UnsupportedFunctionality {
                                        functionality: format!("file part media type {media_type}"),
                                    });
                                }
                                out.set("type", Some(json!("input_file")));
                                match &file_id {
                                    Some(id) => out.set("file_id", Some(json!(id))),
                                    None => {
                                        let filename = file.filename.clone().unwrap_or_else(|| {
                                            if media_type == "application/pdf" {
                                                format!("part-{index}.pdf")
                                            } else {
                                                format!("part-{index}")
                                            }
                                        });
                                        out.set("filename", Some(json!(filename)));
                                        out.set(
                                            "file_data",
                                            Some(json!(format!(
                                                "data:{media_type};base64,{}",
                                                base64_of(&file.data)
                                            ))),
                                        );
                                    }
                                }
                            }
                            parts.push(out.to_value());
                        }
                    }
                }
                input.push(item(&[
                    ("role", Some(json!("user"))),
                    ("content", Some(Value::Array(parts))),
                ]));
            }
            Message::Assistant { content, .. } => {
                let mut reasoning_items: HashMap<String, usize> = HashMap::new();
                for part in content {
                    match part {
                        AssistantPart::Text(text) => {
                            let options_of = |key: &str| {
                                option_of(text.provider_options.as_ref(), name, key).cloned()
                            };
                            let id = options_of("itemId");
                            let phase = options_of("phase");
                            if options.has_conversation && id.is_some() {
                                continue;
                            }
                            if store && let Some(id) = &id {
                                input.push(item(&[
                                    ("type", Some(json!("item_reference"))),
                                    ("id", Some(id.clone())),
                                ]));
                                continue;
                            }
                            let mut out = item(&[
                                ("role", Some(json!("assistant"))),
                                (
                                    "content",
                                    Some(json!([{ "type": "output_text", "text": text.text }])),
                                ),
                                ("id", id),
                            ]);
                            if let Some(phase) = phase {
                                out.set("phase", Some(phase));
                            }
                            input.push(out);
                        }
                        AssistantPart::ToolCall(call) => {
                            let id =
                                option_of(call.provider_options.as_ref(), name, "itemId").cloned();
                            if options.has_conversation && id.is_some() {
                                continue;
                            }
                            if call.provider_executed == Some(true) {
                                if store && let Some(id) = &id {
                                    input.push(item(&[
                                        ("type", Some(json!("item_reference"))),
                                        ("id", Some(id.clone())),
                                    ]));
                                }
                                continue;
                            }
                            if store && let Some(id) = &id {
                                if options.has_previous_response_id {
                                    continue;
                                }
                                input.push(item(&[
                                    ("type", Some(json!("item_reference"))),
                                    ("id", Some(id.clone())),
                                ]));
                                continue;
                            }
                            input.push(item(&[
                                ("type", Some(json!("function_call"))),
                                ("call_id", Some(json!(call.tool_call_id))),
                                ("name", Some(json!(call.tool_name))),
                                ("arguments", Some(json!(serialize_arguments(&call.input)))),
                                ("id", id),
                            ]));
                        }
                        AssistantPart::ToolResult(result) => {
                            let denied = matches!(
                                result.output,
                                ToolResultOutput::ExecutionDenied { .. }
                            ) || matches!(&result.output, ToolResultOutput::Json { value, .. }
                                    if value.get("type").and_then(Value::as_str) == Some("execution-denied"));
                            if denied || options.has_conversation {
                                continue;
                            }
                            if store {
                                let id =
                                    option_of(result.provider_options.as_ref(), name, "itemId")
                                        .cloned()
                                        .unwrap_or_else(|| json!(result.tool_call_id));
                                input.push(item(&[
                                    ("type", Some(json!("item_reference"))),
                                    ("id", Some(id)),
                                ]));
                            } else {
                                warnings.push(Warning::Other {
                                    message: format!(
                                        "Results for OpenAI tool {} are not sent to the API when store is false",
                                        result.tool_name
                                    ),
                                });
                            }
                        }
                        AssistantPart::Reasoning(reasoning) => {
                            let parsed = parse_anthropic_options(
                                name,
                                reasoning.provider_options.as_ref(),
                                &openai_responses_reasoning_options_schema(),
                            )?;
                            let field = |key: &str| {
                                parsed
                                    .as_ref()
                                    .and_then(|p| p.get(key))
                                    .filter(|v| !v.is_null())
                                    .cloned()
                            };
                            let reasoning_id = field("itemId");
                            let encrypted = field("reasoningEncryptedContent");
                            if (options.has_conversation || options.has_previous_response_id)
                                && reasoning_id.is_some()
                            {
                                continue;
                            }
                            match reasoning_id {
                                Some(id_value) => {
                                    let id = id_value.as_str().unwrap_or_default().to_string();
                                    let existing = reasoning_items.get(&id).copied();
                                    if store {
                                        if existing.is_none() {
                                            input.push(item(&[
                                                ("type", Some(json!("item_reference"))),
                                                ("id", Some(id_value.clone())),
                                            ]));
                                            reasoning_items.insert(id, usize::MAX);
                                        }
                                        continue;
                                    }
                                    let mut summary = Vec::new();
                                    if !reasoning.text.is_empty() {
                                        summary.push(json!({ "type": "summary_text", "text": reasoning.text }));
                                    } else if existing.is_some() {
                                        warnings.push(Warning::Other {
                                            message: format!(
                                                "Cannot append empty reasoning part to existing reasoning sequence. Skipping reasoning part: {}.",
                                                reasoning_part_json(reasoning)
                                            ),
                                        });
                                    }
                                    match existing {
                                        None => {
                                            reasoning_items.insert(id, input.len());
                                            input.push(item(&[
                                                ("type", Some(json!("reasoning"))),
                                                ("id", Some(id_value.clone())),
                                                ("encrypted_content", encrypted.clone()),
                                                ("summary", Some(Value::Array(summary))),
                                            ]));
                                        }
                                        Some(index) => {
                                            let target = &mut input[index];
                                            let mut all = target
                                                .get("summary")
                                                .and_then(Value::as_array)
                                                .cloned()
                                                .unwrap_or_default();
                                            all.extend(summary);
                                            target.set("summary", Some(Value::Array(all)));
                                            if let Some(encrypted) = encrypted {
                                                target.set("encrypted_content", Some(encrypted));
                                            }
                                        }
                                    }
                                }
                                None => match encrypted {
                                    Some(encrypted) => {
                                        let mut summary = Vec::new();
                                        if !reasoning.text.is_empty() {
                                            summary.push(json!({ "type": "summary_text", "text": reasoning.text }));
                                        }
                                        input.push(item(&[
                                            ("type", Some(json!("reasoning"))),
                                            ("encrypted_content", Some(encrypted)),
                                            ("summary", Some(Value::Array(summary))),
                                        ]));
                                    }
                                    None => warnings.push(Warning::Other {
                                        message: format!(
                                            "Non-OpenAI reasoning parts are not supported. Skipping reasoning part: {}.",
                                            reasoning_part_json(reasoning)
                                        ),
                                    }),
                                },
                            }
                        }
                        AssistantPart::File(_) => {}
                    }
                }
            }
            Message::Tool { content, .. } => {
                for part in content {
                    match part {
                        ToolPart::ToolApprovalResponse(response) => {
                            if processed_approvals.contains(&response.approval_id) {
                                continue;
                            }
                            processed_approvals.push(response.approval_id.clone());
                            if store {
                                input.push(item(&[
                                    ("type", Some(json!("item_reference"))),
                                    ("id", Some(json!(response.approval_id))),
                                ]));
                            }
                            input.push(item(&[
                                ("type", Some(json!("mcp_approval_response"))),
                                ("approval_request_id", Some(json!(response.approval_id))),
                                ("approve", Some(json!(response.approved))),
                            ]));
                        }
                        ToolPart::ToolResult(result) => {
                            if let ToolResultOutput::ExecutionDenied {
                                provider_options, ..
                            } = &result.output
                                && option_of(provider_options.as_ref(), "openai", "approvalId")
                                    .is_some_and(crate::anthropic_tools::truthy)
                            {
                                continue;
                            }
                            let output = match &result.output {
                                ToolResultOutput::Text { value, .. }
                                | ToolResultOutput::ErrorText { value, .. } => json!(value),
                                ToolResultOutput::ExecutionDenied { reason, .. } => json!(
                                    reason
                                        .clone()
                                        .unwrap_or_else(|| "Tool execution denied.".into())
                                ),
                                ToolResultOutput::Json { value, .. }
                                | ToolResultOutput::ErrorJson { value, .. } => {
                                    json!(zc_json::stringify::to_string(value))
                                }
                                ToolResultOutput::Content { value } => Value::Array(
                                    value
                                        .iter()
                                        .filter_map(|v| content_item(v, name, &mut warnings, false))
                                        .collect(),
                                ),
                            };
                            input.push(item(&[
                                ("type", Some(json!("function_call_output"))),
                                ("call_id", Some(json!(result.tool_call_id))),
                                ("output", Some(output)),
                            ]));
                        }
                    }
                }
            }
        }
    }
    let unencrypted = |object: &JsObject| {
        object.get("type").and_then(Value::as_str) == Some("reasoning")
            && object.get("encrypted_content").is_none_or(Value::is_null)
    };
    if !store && input.iter().any(unencrypted) {
        warnings.push(Warning::Other {
            message: "Reasoning parts without encrypted content are not supported when store is false. Skipping reasoning parts.".into(),
        });
        input.retain(|object| !unencrypted(object));
    }
    Ok((input.iter().map(JsObject::to_value).collect(), warnings))
}
