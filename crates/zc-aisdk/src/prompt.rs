//! The prompt side of `ai` 6.0.193: `ModelMessage` (the messages callers pass), call settings
//! (`prepareCallSettings`), `standardizePrompt`, `convertToLanguageModelPrompt` (to the provider
//! prompt of `types.rs`) and `detectMediaType` for image parts.
//!
//! Differences from the TypeScript code:
//! - The message types are Rust enums, so the zod validation of `modelMessageSchema` is done by
//!   construction (deserializing the TypeScript JSON shape checks it).
//! - URLs in file and image parts are not downloaded: they are passed to the provider as URLs.
//!   The SDK downloads URLs a model does not list in `supportedUrls`; ZCodium only sends base64
//!   data, so the download path (and its SSRF checks) is not ported.
//! - The `console.warn` for system messages inside `messages` (when `allowSystemInMessages` is
//!   unset) is not printed; ZCodium always sets it to `true`.

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::error::AiError;
use crate::types::{
    AssistantPart, FileData, FilePart, Message, ProviderOptions, ReasoningPart, TextPart,
    ToolApprovalResponsePart, ToolCallPart, ToolPart, ToolResultOutput, ToolResultPart, UserPart,
};
use crate::util::base64_decode;

/// `DataContent | URL` of a message part: a string (base64, a URL or a data URL) or bytes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DataContent {
    /// A string.
    Text(String),
    /// Bytes.
    Bytes(Vec<u8>),
}

impl Serialize for DataContent {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        match self {
            DataContent::Text(text) => serializer.serialize_str(text),
            DataContent::Bytes(bytes) => FileData::Bytes(bytes.clone()).serialize(serializer),
        }
    }
}

impl<'de> Deserialize<'de> for DataContent {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        Ok(match FileData::deserialize(deserializer)? {
            FileData::Bytes(bytes) => DataContent::Bytes(bytes),
            FileData::Base64(text) | FileData::Url(text) => DataContent::Text(text),
        })
    }
}

/// `ImagePart` of a user message.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ImagePart {
    /// The image.
    pub image: DataContent,
    /// The media type (detected from the bytes when possible).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub media_type: Option<String>,
    /// Provider options.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub provider_options: Option<ProviderOptions>,
}

/// `FilePart` of a message.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MessageFilePart {
    /// The data.
    pub data: DataContent,
    /// The file name.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub filename: Option<String>,
    /// The media type.
    pub media_type: String,
    /// Provider options.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub provider_options: Option<ProviderOptions>,
}

/// A part of a user message.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "kebab-case")]
pub enum UserContentPart {
    /// Text.
    Text(TextPart),
    /// An image.
    Image(ImagePart),
    /// A file.
    File(MessageFilePart),
}

/// `ToolApprovalRequest` in an assistant message.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ToolApprovalRequestPart {
    /// The approval id.
    pub approval_id: String,
    /// The tool call.
    pub tool_call_id: String,
}

/// A part of an assistant message.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "kebab-case")]
pub enum AssistantContentPart {
    /// Text.
    Text(TextPart),
    /// A file.
    File(MessageFilePart),
    /// Reasoning.
    Reasoning(ReasoningPart),
    /// A tool call.
    ToolCall(ToolCallPart),
    /// A provider-executed tool result.
    ToolResult(ToolResultPart),
    /// An approval request (dropped from the provider prompt).
    ToolApprovalRequest(ToolApprovalRequestPart),
}

/// `ToolApprovalResponse` in a tool message.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ToolApprovalResponse {
    /// The approval id.
    pub approval_id: String,
    /// Whether the user approved.
    pub approved: bool,
    /// The reason.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
    /// Whether the tool is provider-executed (only then is the part sent to the provider).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub provider_executed: Option<bool>,
}

/// A part of a tool message.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "kebab-case")]
pub enum ToolContentPart {
    /// A tool result.
    ToolResult(Box<ToolResultPart>),
    /// An approval response.
    ToolApprovalResponse(ToolApprovalResponse),
}

/// String content or parts.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum Content<T> {
    /// A plain string.
    Text(String),
    /// Parts.
    Parts(Vec<T>),
}

/// `ModelMessage`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "role", rename_all = "lowercase")]
pub enum ModelMessage {
    /// A system message.
    #[serde(rename_all = "camelCase")]
    System {
        /// The text.
        content: String,
        /// Provider options.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        provider_options: Option<ProviderOptions>,
    },
    /// A user message.
    #[serde(rename_all = "camelCase")]
    User {
        /// The content.
        content: Content<UserContentPart>,
        /// Provider options.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        provider_options: Option<ProviderOptions>,
    },
    /// An assistant message.
    #[serde(rename_all = "camelCase")]
    Assistant {
        /// The content.
        content: Content<AssistantContentPart>,
        /// Provider options.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        provider_options: Option<ProviderOptions>,
    },
    /// A tool message.
    #[serde(rename_all = "camelCase")]
    Tool {
        /// The parts.
        content: Vec<ToolContentPart>,
        /// Provider options.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        provider_options: Option<ProviderOptions>,
    },
}

impl ModelMessage {
    /// True for a system message.
    pub fn is_system(&self) -> bool {
        matches!(self, ModelMessage::System { .. })
    }
}

/// The `system` option: a string or system messages.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum SystemPrompt {
    /// A string.
    Text(String),
    /// System messages (`SystemModelMessage[]`).
    Messages(Vec<ModelMessage>),
}

/// The `prompt` option: a string or messages.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum PromptInput {
    /// A user message text.
    Text(String),
    /// Messages.
    Messages(Vec<ModelMessage>),
}

/// The result of [`standardize_prompt`].
#[derive(Debug, Clone, PartialEq)]
pub struct StandardizedPrompt {
    /// The messages.
    pub messages: Vec<ModelMessage>,
    /// The system option.
    pub system: Option<SystemPrompt>,
}

fn invalid_prompt(message: &str) -> AiError {
    AiError::InvalidPrompt {
        message: format!("Invalid prompt: {message}"),
    }
}

/// `standardizePrompt({ system, prompt, messages, allowSystemInMessages })`.
pub fn standardize_prompt(
    system: Option<SystemPrompt>,
    prompt: Option<PromptInput>,
    messages: Option<Vec<ModelMessage>>,
    allow_system_in_messages: Option<bool>,
) -> Result<StandardizedPrompt, AiError> {
    if prompt.is_none() && messages.is_none() {
        return Err(invalid_prompt("prompt or messages must be defined"));
    }
    if prompt.is_some() && messages.is_some() {
        return Err(invalid_prompt(
            "prompt and messages cannot be defined at the same time",
        ));
    }
    if let Some(SystemPrompt::Messages(list)) = &system
        && !list.iter().all(ModelMessage::is_system)
    {
        return Err(invalid_prompt(
            "system must be a string, SystemModelMessage, or array of SystemModelMessage",
        ));
    }
    let messages = match (prompt, messages) {
        (Some(PromptInput::Text(text)), _) => {
            vec![ModelMessage::User {
                content: Content::Text(text),
                provider_options: None,
            }]
        }
        (Some(PromptInput::Messages(list)), _) => list,
        (None, Some(list)) => list,
        (None, None) => return Err(invalid_prompt("prompt or messages must be defined")),
    };
    if messages.is_empty() {
        return Err(invalid_prompt("messages must not be empty"));
    }
    if allow_system_in_messages == Some(false) && messages.iter().any(ModelMessage::is_system) {
        return Err(invalid_prompt(
            "System messages are not allowed in the prompt or messages fields. Use the system option instead.",
        ));
    }
    Ok(StandardizedPrompt { messages, system })
}

/// The call settings (`CallSettings` minus headers, retries and the abort signal).
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CallSettings {
    /// `maxOutputTokens`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_output_tokens: Option<f64>,
    /// `temperature`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub temperature: Option<f64>,
    /// `topP`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub top_p: Option<f64>,
    /// `topK`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub top_k: Option<f64>,
    /// `presencePenalty`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub presence_penalty: Option<f64>,
    /// `frequencyPenalty`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub frequency_penalty: Option<f64>,
    /// `stopSequences`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stop_sequences: Option<Vec<String>>,
    /// `seed`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub seed: Option<f64>,
}

/// The validated settings (`prepareCallSettings`): integers where the SDK requires them.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct PreparedSettings {
    /// `maxOutputTokens`.
    pub max_output_tokens: Option<i64>,
    /// `temperature`.
    pub temperature: Option<f64>,
    /// `topP`.
    pub top_p: Option<f64>,
    /// `topK`.
    pub top_k: Option<f64>,
    /// `presencePenalty`.
    pub presence_penalty: Option<f64>,
    /// `frequencyPenalty`.
    pub frequency_penalty: Option<f64>,
    /// `stopSequences`.
    pub stop_sequences: Option<Vec<String>>,
    /// `seed`.
    pub seed: Option<i64>,
}

fn invalid_setting(parameter: &str, value: f64, message: &str) -> AiError {
    AiError::InvalidArgument {
        argument: parameter.into(),
        message: message.into(),
        value: zc_json::number::canonical(value).map(|n| Box::new(Value::Number(n))),
        cause: None,
    }
}

/// `prepareCallSettings`: `maxOutputTokens` must be an integer `>= 1`, `seed` an integer (the
/// other checks of the SDK are type checks that Rust's types already make).
pub fn prepare_call_settings(settings: &CallSettings) -> Result<PreparedSettings, AiError> {
    if let Some(value) = settings.max_output_tokens {
        if !zc_json::number::is_integer(value) {
            return Err(invalid_setting(
                "maxOutputTokens",
                value,
                "maxOutputTokens must be an integer",
            ));
        }
        if value < 1.0 {
            return Err(invalid_setting(
                "maxOutputTokens",
                value,
                "maxOutputTokens must be >= 1",
            ));
        }
    }
    if let Some(value) = settings.seed
        && !zc_json::number::is_integer(value)
    {
        return Err(invalid_setting("seed", value, "seed must be an integer"));
    }
    Ok(PreparedSettings {
        max_output_tokens: settings.max_output_tokens.map(|v| v as i64),
        temperature: settings.temperature,
        top_p: settings.top_p,
        top_k: settings.top_k,
        presence_penalty: settings.presence_penalty,
        frequency_penalty: settings.frequency_penalty,
        stop_sequences: settings.stop_sequences.clone(),
        seed: settings.seed.map(|v| v as i64),
    })
}

/// `imageMediaTypeSignatures` (`None` matches any byte).
const IMAGE_SIGNATURES: &[(&str, &[Option<u8>])] = &[
    ("image/gif", &[Some(71), Some(73), Some(70)]),
    ("image/png", &[Some(137), Some(80), Some(78), Some(71)]),
    ("image/jpeg", &[Some(255), Some(216)]),
    (
        "image/webp",
        &[
            Some(82),
            Some(73),
            Some(70),
            Some(70),
            None,
            None,
            None,
            None,
            Some(87),
            Some(69),
            Some(66),
            Some(80),
        ],
    ),
    ("image/bmp", &[Some(66), Some(77)]),
    ("image/tiff", &[Some(73), Some(73), Some(42), Some(0)]),
    ("image/tiff", &[Some(77), Some(77), Some(0), Some(42)]),
    (
        "image/avif",
        &[
            Some(0),
            Some(0),
            Some(0),
            Some(32),
            Some(102),
            Some(116),
            Some(121),
            Some(112),
            Some(97),
            Some(118),
            Some(105),
            Some(102),
        ],
    ),
    (
        "image/heic",
        &[
            Some(0),
            Some(0),
            Some(0),
            Some(32),
            Some(102),
            Some(116),
            Some(121),
            Some(112),
            Some(104),
            Some(101),
            Some(105),
            Some(99),
        ],
    ),
];

fn atob_error() -> AiError {
    AiError::Message("The string to be decoded is not correctly encoded.".into())
}

/// `detectMediaType({ data, signatures: imageMediaTypeSignatures })`, including the ID3 tag skip.
pub fn detect_image_media_type(data: &FileData) -> Result<Option<&'static str>, AiError> {
    let decoded_full;
    let bytes: Vec<u8> = match data {
        FileData::Url(_) => return Ok(None),
        FileData::Base64(text) if text.starts_with("SUQz") => {
            decoded_full = base64_decode(text).ok_or_else(atob_error)?;
            strip_id3(&decoded_full).to_vec()
        }
        FileData::Base64(text) => {
            let prefix: String = text.chars().take(24).collect();
            base64_decode(&prefix).ok_or_else(atob_error)?
        }
        FileData::Bytes(bytes) => {
            if bytes.len() > 10 && bytes[0] == 73 && bytes[1] == 68 && bytes[2] == 51 {
                strip_id3(bytes).to_vec()
            } else {
                bytes.clone()
            }
        }
    };
    for (media_type, prefix) in IMAGE_SIGNATURES {
        if bytes.len() >= prefix.len()
            && prefix
                .iter()
                .enumerate()
                .all(|(i, b)| b.is_none_or(|b| bytes[i] == b))
        {
            return Ok(Some(media_type));
        }
    }
    Ok(None)
}

fn strip_id3(bytes: &[u8]) -> &[u8] {
    let byte = |i: usize| u32::from(*bytes.get(i).unwrap_or(&0) & 127);
    let size = (byte(6) << 21 | byte(7) << 14 | byte(8) << 7 | byte(9)) as usize;
    bytes.get(size + 10..).unwrap_or(&[])
}

/// `convertToLanguageModelV3DataContent`: bytes stay bytes; a string that parses as a URL is a
/// URL, a `data:` URL is split into its base64 content and media type; anything else is base64.
pub fn convert_data_content(content: &DataContent) -> Result<(FileData, Option<String>), AiError> {
    let text = match content {
        DataContent::Bytes(bytes) => return Ok((FileData::Bytes(bytes.clone()), None)),
        DataContent::Text(text) => text,
    };
    let is_data_url = text
        .get(..5)
        .is_some_and(|scheme| scheme.eq_ignore_ascii_case("data:"));
    if !is_data_url {
        return Ok(match zc_net::url::Url::parse(text) {
            Ok(url) => (FileData::Url(url.href().to_string()), None),
            Err(_) => (FileData::Base64(text.clone()), None),
        });
    }
    let href = text.clone();
    let mut pieces = href.split(',');
    let header = pieces.next().unwrap_or_default();
    let base64 = pieces.next();
    let media_type = header.split(';').next().and_then(|h| h.split(':').nth(1));
    match (media_type, base64) {
        (Some(media), Some(content)) => Ok((
            FileData::Base64(content.to_string()),
            Some(media.to_string()),
        )),
        _ => Err(AiError::InvalidDataContent {
            message: format!("Invalid data URL format in content {href}"),
        }),
    }
}

fn convert_user_part(part: &UserContentPart) -> Result<UserPart, AiError> {
    match part {
        UserContentPart::Text(text) => Ok(UserPart::Text(text.clone())),
        UserContentPart::Image(image) => {
            let (data, converted) = convert_data_content(&image.image)?;
            let mut media_type = converted.or_else(|| image.media_type.clone());
            if !matches!(data, FileData::Url(_))
                && let Some(detected) = detect_image_media_type(&data)?
            {
                media_type = Some(detected.to_string());
            }
            Ok(UserPart::File(FilePart {
                media_type: media_type.unwrap_or_else(|| "image/*".into()),
                filename: None,
                data,
                provider_options: image.provider_options.clone(),
            }))
        }
        UserContentPart::File(file) => {
            let (data, converted) = convert_data_content(&file.data)?;
            Ok(UserPart::File(FilePart {
                media_type: converted.unwrap_or_else(|| file.media_type.clone()),
                filename: file.filename.clone(),
                data,
                provider_options: file.provider_options.clone(),
            }))
        }
    }
}

/// `mapToolResultOutput`: `media` content parts become `image-data` / `file-data`.
pub fn map_tool_result_output(output: &ToolResultOutput) -> ToolResultOutput {
    let ToolResultOutput::Content { value } = output else {
        return output.clone();
    };
    let mapped = value
        .iter()
        .map(|item| {
            if item.get("type").and_then(Value::as_str) != Some("media") {
                return item.clone();
            }
            let media_type = item
                .get("mediaType")
                .and_then(Value::as_str)
                .unwrap_or_default();
            let kind = if media_type.starts_with("image/") {
                "image-data"
            } else {
                "file-data"
            };
            serde_json::json!({
                "type": kind,
                "data": item.get("data").cloned().unwrap_or(Value::Null),
                "mediaType": media_type,
            })
        })
        .collect();
    ToolResultOutput::Content { value: mapped }
}

fn map_tool_result(part: &ToolResultPart) -> ToolResultPart {
    ToolResultPart {
        output: map_tool_result_output(&part.output),
        ..part.clone()
    }
}

fn convert_message(message: &ModelMessage) -> Result<Message, AiError> {
    Ok(match message {
        ModelMessage::System {
            content,
            provider_options,
        } => Message::System {
            content: content.clone(),
            provider_options: provider_options.clone(),
        },
        ModelMessage::User {
            content,
            provider_options,
        } => {
            let content = match content {
                Content::Text(text) => {
                    vec![UserPart::Text(TextPart {
                        text: text.clone(),
                        provider_options: None,
                    })]
                }
                Content::Parts(parts) => parts
                    .iter()
                    .map(convert_user_part)
                    .collect::<Result<Vec<_>, _>>()?
                    .into_iter()
                    .filter(|part| !matches!(part, UserPart::Text(t) if t.text.is_empty()))
                    .collect(),
            };
            Message::User {
                content,
                provider_options: provider_options.clone(),
            }
        }
        ModelMessage::Assistant {
            content,
            provider_options,
        } => {
            let content = match content {
                Content::Text(text) => {
                    vec![AssistantPart::Text(TextPart {
                        text: text.clone(),
                        provider_options: None,
                    })]
                }
                Content::Parts(parts) => {
                    let mut out = Vec::new();
                    for part in parts {
                        match part {
                            AssistantContentPart::Text(text) => {
                                if !text.text.is_empty() || text.provider_options.is_some() {
                                    out.push(AssistantPart::Text(text.clone()));
                                }
                            }
                            AssistantContentPart::File(file) => {
                                let (data, converted) = convert_data_content(&file.data)?;
                                out.push(AssistantPart::File(FilePart {
                                    media_type: converted
                                        .unwrap_or_else(|| file.media_type.clone()),
                                    filename: file.filename.clone(),
                                    data,
                                    provider_options: file.provider_options.clone(),
                                }));
                            }
                            AssistantContentPart::Reasoning(part) => {
                                out.push(AssistantPart::Reasoning(part.clone()))
                            }
                            AssistantContentPart::ToolCall(call) => {
                                out.push(AssistantPart::ToolCall(call.clone()))
                            }
                            AssistantContentPart::ToolResult(result) => {
                                out.push(AssistantPart::ToolResult(map_tool_result(result)))
                            }
                            AssistantContentPart::ToolApprovalRequest(_) => {}
                        }
                    }
                    out
                }
            };
            Message::Assistant {
                content,
                provider_options: provider_options.clone(),
            }
        }
        ModelMessage::Tool {
            content,
            provider_options,
        } => Message::Tool {
            content: content
                .iter()
                .filter_map(|part| match part {
                    ToolContentPart::ToolResult(result) => {
                        Some(ToolPart::ToolResult(Box::new(map_tool_result(result))))
                    }
                    ToolContentPart::ToolApprovalResponse(response)
                        if response.provider_executed == Some(true) =>
                    {
                        Some(ToolPart::ToolApprovalResponse(ToolApprovalResponsePart {
                            approval_id: response.approval_id.clone(),
                            approved: response.approved,
                            reason: response.reason.clone(),
                        }))
                    }
                    ToolContentPart::ToolApprovalResponse(_) => None,
                })
                .collect(),
            provider_options: provider_options.clone(),
        },
    })
}

/// `convertToLanguageModelPrompt({ prompt: { system, messages } })`: the system option first,
/// consecutive tool messages merged, every client tool call checked for a result
/// (`MissingToolResultsError`), empty tool messages dropped.
pub fn convert_to_language_model_prompt(
    prompt: &StandardizedPrompt,
) -> Result<Vec<Message>, AiError> {
    let mut approval_to_call: Vec<(String, String)> = Vec::new();
    for message in &prompt.messages {
        if let ModelMessage::Assistant {
            content: Content::Parts(parts),
            ..
        } = message
        {
            for part in parts {
                if let AssistantContentPart::ToolApprovalRequest(request) = part {
                    approval_to_call
                        .push((request.approval_id.clone(), request.tool_call_id.clone()));
                }
            }
        }
    }
    let mut approved: Vec<String> = Vec::new();
    for message in &prompt.messages {
        if let ModelMessage::Tool { content, .. } = message {
            for part in content {
                if let ToolContentPart::ToolApprovalResponse(response) = part
                    && let Some((_, call)) = approval_to_call
                        .iter()
                        .find(|(a, _)| *a == response.approval_id)
                {
                    approved.push(call.clone());
                }
            }
        }
    }
    let mut messages: Vec<Message> = Vec::new();
    match &prompt.system {
        Some(SystemPrompt::Text(text)) => messages.push(Message::System {
            content: text.clone(),
            provider_options: None,
        }),
        Some(SystemPrompt::Messages(list)) => {
            for message in list {
                if let ModelMessage::System {
                    content,
                    provider_options,
                } = message
                {
                    messages.push(Message::System {
                        content: content.clone(),
                        provider_options: provider_options.clone(),
                    });
                }
            }
        }
        None => {}
    }
    for message in &prompt.messages {
        messages.push(convert_message(message)?);
    }
    let mut combined: Vec<Message> = Vec::new();
    for message in messages {
        if let Message::Tool { content, .. } = &message
            && let Some(Message::Tool { content: last, .. }) = combined.last_mut()
        {
            last.extend(content.iter().cloned());
            continue;
        }
        combined.push(message);
    }
    let mut open: Vec<String> = Vec::new();
    for message in &combined {
        match message {
            Message::Assistant { content, .. } => {
                for part in content {
                    if let AssistantPart::ToolCall(call) = part
                        && call.provider_executed != Some(true)
                        && !open.contains(&call.tool_call_id)
                    {
                        open.push(call.tool_call_id.clone());
                    }
                }
            }
            Message::Tool { content, .. } => {
                for part in content {
                    if let ToolPart::ToolResult(result) = part {
                        open.retain(|id| *id != result.tool_call_id);
                    }
                }
            }
            Message::User { .. } | Message::System { .. } => {
                open.retain(|id| !approved.contains(id));
                if !open.is_empty() {
                    return Err(AiError::MissingToolResults {
                        tool_call_ids: open,
                    });
                }
            }
        }
    }
    open.retain(|id| !approved.contains(id));
    if !open.is_empty() {
        return Err(AiError::MissingToolResults {
            tool_call_ids: open,
        });
    }
    Ok(combined
        .into_iter()
        .filter(|message| !matches!(message, Message::Tool { content, .. } if content.is_empty()))
        .collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn messages(json: &str) -> Vec<ModelMessage> {
        serde_json::from_str(json).expect("valid messages")
    }

    #[test]
    fn standardize_checks() {
        let error = |r: Result<StandardizedPrompt, AiError>| r.err().map(|e| e.message());
        assert_eq!(
            error(standardize_prompt(None, None, None, None)).as_deref(),
            Some("Invalid prompt: prompt or messages must be defined")
        );
        assert_eq!(
            error(standardize_prompt(None, None, Some(Vec::new()), None)).as_deref(),
            Some("Invalid prompt: messages must not be empty")
        );
        let with_system = messages(r#"[{"role":"system","content":"s"}]"#);
        assert!(standardize_prompt(None, None, Some(with_system.clone()), Some(true)).is_ok());
        assert!(standardize_prompt(None, None, Some(with_system), Some(false)).is_err());
        let prompt = standardize_prompt(None, Some(PromptInput::Text("hi".into())), None, None)
            .expect("valid prompt");
        assert_eq!(prompt.messages.len(), 1);
    }

    #[test]
    fn image_media_type_is_detected_from_the_bytes() {
        let cases = [
            ("iVBORw0KGgoAAAANSUhEUg==", Some("image/png")),
            ("/9j/4AAQSkZJRg==", Some("image/jpeg")),
            ("R0lGODlh", Some("image/gif")),
            ("AAAA", None),
        ];
        for (data, expected) in cases {
            let detected =
                detect_image_media_type(&FileData::Base64(data.into())).expect("valid base64");
            assert_eq!(detected, expected, "{data}");
        }
    }

    #[test]
    fn data_urls_are_split() {
        let (data, media) =
            convert_data_content(&DataContent::Text("data:image/png;base64,AAAA".into()))
                .expect("valid data URL");
        assert_eq!(data, FileData::Base64("AAAA".into()));
        assert_eq!(media.as_deref(), Some("image/png"));
        let (data, media) =
            convert_data_content(&DataContent::Text("AAAA".into())).expect("base64");
        assert_eq!((data, media), (FileData::Base64("AAAA".into()), None));
    }

    #[test]
    fn missing_tool_results_are_reported() {
        let list = messages(
            r#"[{"role":"assistant","content":[{"type":"tool-call","toolCallId":"c1","toolName":"t","input":{}}]},{"role":"user","content":"next"}]"#,
        );
        let prompt = StandardizedPrompt {
            messages: list,
            system: None,
        };
        assert_eq!(
            convert_to_language_model_prompt(&prompt)
                .err()
                .map(|e| e.message())
                .as_deref(),
            Some("Tool result is missing for tool call c1.")
        );
    }

    #[test]
    fn settings_validation() {
        let bad = CallSettings {
            max_output_tokens: Some(0.0),
            ..Default::default()
        };
        assert_eq!(
            prepare_call_settings(&bad)
                .err()
                .map(|e| e.message())
                .as_deref(),
            Some("maxOutputTokens must be >= 1")
        );
        let ok = CallSettings {
            max_output_tokens: Some(512.0),
            seed: Some(7.0),
            ..Default::default()
        };
        let prepared = prepare_call_settings(&ok).expect("valid settings");
        assert_eq!(
            (prepared.max_output_tokens, prepared.seed),
            (Some(512), Some(7))
        );
    }
}
