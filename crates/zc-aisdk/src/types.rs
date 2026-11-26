//! The provider-independent core: the `LanguageModelV3` specification of `@ai-sdk/provider`
//! 3.0.x as Rust types and a trait.
//!
//! Every provider (OpenAI-compatible chat here; Anthropic messages and OpenAI responses in later
//! lanes) implements [`LanguageModel`]; `stream_text` and `generate_text` only talk to that trait.
//! The serde shapes are the TypeScript object shapes (camelCase keys, `type` / `role` tags), so a
//! value printed with `zc_json::stringify::to_string` reads like the JSON of the TypeScript object
//! and the differential tests can compare both.
//!
//! Differences from the TypeScript interfaces:
//! - `doGenerate` / `doStream` are blocking and take a `&CancelToken` (the `abortSignal`).
//! - The stream of `doStream` is a pull iterator ([`LanguageModelStream`]) instead of a
//!   `ReadableStream`; an `Err` from `next` is a stream that errored (the `ReadableStream` error).
//! - `Date` values are milliseconds since the epoch (`i64`), printed as ISO strings.
//! - `supportedUrls` is a list of (media type pattern, URL regex sources); this crate never
//!   downloads URLs (see `prompt.rs`), so only its emptiness matters today.

use serde::ser::SerializeMap;
use serde::{Deserialize, Serialize, Serializer};
use serde_json::{Map, Value};
use zc_rt::CancelToken;

use crate::error::AiError;

/// `SharedV3ProviderOptions`: provider name to provider-specific JSON options.
pub type ProviderOptions = Map<String, Value>;

/// `SharedV3ProviderMetadata`: provider name to provider-specific JSON metadata.
pub type ProviderMetadata = Map<String, Value>;

/// `SharedV3Headers` as sent: header name and value, in insertion order. A `None` value is an
/// `undefined` entry (dropped by `combineHeaders` / `normalizeHeaders`).
pub type HeaderList = Vec<(String, Option<String>)>;

// ---------------------------------------------------------------------------------------------
// Prompt
// ---------------------------------------------------------------------------------------------

/// `LanguageModelV3DataContent`: file bytes, a base64 string, or a URL.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FileData {
    /// Raw bytes (`Uint8Array`).
    Bytes(Vec<u8>),
    /// A base64 string.
    Base64(String),
    /// A URL (`URL`), as its `href`.
    Url(String),
}

impl Serialize for FileData {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        match self {
            FileData::Base64(text) | FileData::Url(text) => serializer.serialize_str(text),
            FileData::Bytes(bytes) => {
                let mut map = serializer.serialize_map(Some(1))?;
                map.serialize_entry("$bytes", &crate::util::base64_encode(bytes))?;
                map.end()
            }
        }
    }
}

impl<'de> Deserialize<'de> for FileData {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let value = Value::deserialize(deserializer)?;
        match value {
            Value::String(text) => Ok(FileData::Base64(text)),
            Value::Object(map) => match map.get("$bytes").and_then(Value::as_str) {
                Some(text) => crate::util::base64_decode(text)
                    .map(FileData::Bytes)
                    .ok_or_else(|| serde::de::Error::custom("invalid base64 in $bytes")),
                None => Err(serde::de::Error::custom(
                    "expected a string or {\"$bytes\"}",
                )),
            },
            _ => Err(serde::de::Error::custom("expected file data")),
        }
    }
}

/// `LanguageModelV3TextPart`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TextPart {
    /// The text.
    pub text: String,
    /// Provider options of the part.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub provider_options: Option<ProviderOptions>,
}

/// `LanguageModelV3ReasoningPart`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ReasoningPart {
    /// The reasoning text.
    pub text: String,
    /// Provider options of the part.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub provider_options: Option<ProviderOptions>,
}

/// `LanguageModelV3FilePart`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FilePart {
    /// The IANA media type (may contain a `*` wildcard such as `image/*`).
    pub media_type: String,
    /// An optional file name.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub filename: Option<String>,
    /// The data.
    pub data: FileData,
    /// Provider options of the part.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub provider_options: Option<ProviderOptions>,
}

/// `LanguageModelV3ToolCallPart` (in an assistant message of the prompt).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ToolCallPart {
    /// The id of the call.
    pub tool_call_id: String,
    /// The tool name.
    pub tool_name: String,
    /// The input (any JSON).
    #[serde(default)]
    pub input: Value,
    /// Whether the provider executed the tool.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub provider_executed: Option<bool>,
    /// Provider options of the part.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub provider_options: Option<ProviderOptions>,
}

/// The output of a tool result (`LanguageModelV3ToolResultOutput`, identical in `ai`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "kebab-case")]
pub enum ToolResultOutput {
    /// Text for the model.
    #[serde(rename_all = "camelCase")]
    Text {
        /// The text.
        value: String,
        /// Provider options.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        provider_options: Option<ProviderOptions>,
    },
    /// JSON for the model.
    #[serde(rename_all = "camelCase")]
    Json {
        /// The value.
        value: Value,
        /// Provider options.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        provider_options: Option<ProviderOptions>,
    },
    /// The user denied the execution.
    #[serde(rename_all = "camelCase")]
    ExecutionDenied {
        /// The reason given.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        reason: Option<String>,
        /// Provider options.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        provider_options: Option<ProviderOptions>,
    },
    /// An error as text.
    #[serde(rename_all = "camelCase")]
    ErrorText {
        /// The text.
        value: String,
        /// Provider options.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        provider_options: Option<ProviderOptions>,
    },
    /// An error as JSON.
    #[serde(rename_all = "camelCase")]
    ErrorJson {
        /// The value.
        value: Value,
        /// Provider options.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        provider_options: Option<ProviderOptions>,
    },
    /// Multi-part content (`text`, `image-data`, `file-data`, `image-url`, `file-url`,
    /// `custom`, ...), kept as the caller's JSON objects so their key order survives.
    Content {
        /// The parts.
        value: Vec<Value>,
    },
}

/// `LanguageModelV3ToolResultPart`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ToolResultPart {
    /// The id of the call this answers.
    pub tool_call_id: String,
    /// The tool name.
    pub tool_name: String,
    /// The result.
    pub output: ToolResultOutput,
    /// Provider options of the part.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub provider_options: Option<ProviderOptions>,
}

/// `LanguageModelV3ToolApprovalResponsePart`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ToolApprovalResponsePart {
    /// The approval request this answers.
    pub approval_id: String,
    /// Whether the user approved.
    pub approved: bool,
    /// The reason given.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
}

/// A part of a user message.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "kebab-case")]
pub enum UserPart {
    /// Text.
    Text(TextPart),
    /// A file.
    File(FilePart),
}

/// A part of an assistant message.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "kebab-case")]
pub enum AssistantPart {
    /// Text.
    Text(TextPart),
    /// A file.
    File(FilePart),
    /// Reasoning.
    Reasoning(ReasoningPart),
    /// A tool call.
    ToolCall(ToolCallPart),
    /// A provider-executed tool result.
    ToolResult(ToolResultPart),
}

/// A part of a tool message.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "kebab-case")]
pub enum ToolPart {
    /// A tool result.
    ToolResult(Box<ToolResultPart>),
    /// An approval response for a provider-executed tool.
    ToolApprovalResponse(ToolApprovalResponsePart),
}

/// `LanguageModelV3Message`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "role", rename_all = "lowercase")]
pub enum Message {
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
        /// The parts.
        content: Vec<UserPart>,
        /// Provider options.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        provider_options: Option<ProviderOptions>,
    },
    /// An assistant message.
    #[serde(rename_all = "camelCase")]
    Assistant {
        /// The parts.
        content: Vec<AssistantPart>,
        /// Provider options.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        provider_options: Option<ProviderOptions>,
    },
    /// A tool message.
    #[serde(rename_all = "camelCase")]
    Tool {
        /// The parts.
        content: Vec<ToolPart>,
        /// Provider options.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        provider_options: Option<ProviderOptions>,
    },
}

impl Message {
    /// The `providerOptions` of the message.
    pub fn provider_options(&self) -> Option<&ProviderOptions> {
        match self {
            Message::System {
                provider_options, ..
            }
            | Message::User {
                provider_options, ..
            }
            | Message::Assistant {
                provider_options, ..
            }
            | Message::Tool {
                provider_options, ..
            } => provider_options.as_ref(),
        }
    }
}

/// `LanguageModelV3Prompt`.
pub type Prompt = Vec<Message>;

// ---------------------------------------------------------------------------------------------
// Call options
// ---------------------------------------------------------------------------------------------

/// `LanguageModelV3FunctionTool` / `LanguageModelV3ProviderTool`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "kebab-case")]
pub enum Tool {
    /// A function tool the model may call.
    #[serde(rename_all = "camelCase")]
    Function {
        /// The name.
        name: String,
        /// The description.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        description: Option<String>,
        /// The JSON Schema of the input.
        input_schema: Value,
        /// Example inputs.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        input_examples: Option<Vec<Value>>,
        /// Provider options.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        provider_options: Option<ProviderOptions>,
        /// Strict schema adherence.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        strict: Option<bool>,
    },
    /// A provider-defined tool.
    Provider {
        /// The name in the tool set.
        name: String,
        /// The provider id (`anthropic.web_search_20260209`, ...).
        id: String,
        /// Its arguments.
        args: Map<String, Value>,
    },
}

impl Tool {
    /// The tool's name.
    pub fn name(&self) -> &str {
        match self {
            Tool::Function { name, .. } | Tool::Provider { name, .. } => name,
        }
    }
}

/// `LanguageModelV3ToolChoice`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "lowercase")]
pub enum ToolChoice {
    /// The model decides.
    Auto,
    /// No tool calls.
    None,
    /// At least one tool call.
    Required,
    /// This tool.
    #[serde(rename_all = "camelCase")]
    Tool {
        /// The tool name.
        tool_name: String,
    },
}

/// `responseFormat` of the call options.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "lowercase")]
pub enum ResponseFormat {
    /// Free text.
    Text,
    /// JSON, optionally with a schema.
    Json {
        /// The JSON Schema.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        schema: Option<Value>,
        /// A name for the output.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        name: Option<String>,
        /// A description of the output.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        description: Option<String>,
    },
}

/// `LanguageModelV3CallOptions` (without `abortSignal`, which is the `&CancelToken` argument).
/// Field order is the order `stream_text` builds the object in.
#[derive(Debug, Clone, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CallOptions {
    /// Maximum number of tokens to generate.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub max_output_tokens: Option<i64>,
    /// Temperature.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub temperature: Option<f64>,
    /// Nucleus sampling.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub top_p: Option<f64>,
    /// Top-k sampling.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub top_k: Option<f64>,
    /// Presence penalty.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub presence_penalty: Option<f64>,
    /// Frequency penalty.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub frequency_penalty: Option<f64>,
    /// Stop sequences.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub stop_sequences: Option<Vec<String>>,
    /// Sampling seed.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub seed: Option<i64>,
    /// The tools.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tools: Option<Vec<Tool>>,
    /// The tool choice.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tool_choice: Option<ToolChoice>,
    /// The response format.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub response_format: Option<ResponseFormat>,
    /// The prompt.
    pub prompt: Prompt,
    /// Provider options.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub provider_options: Option<ProviderOptions>,
    /// Additional HTTP headers (`None` values are `undefined` entries).
    #[serde(
        skip_serializing_if = "Option::is_none",
        serialize_with = "serialize_header_list"
    )]
    pub headers: Option<HeaderList>,
    /// Whether to emit `raw` stream parts (streaming only; `None` for `doGenerate`).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub include_raw_chunks: Option<bool>,
}

fn serialize_header_list<S: Serializer>(
    headers: &Option<HeaderList>,
    serializer: S,
) -> Result<S::Ok, S::Error> {
    let list = headers.as_deref().unwrap_or(&[]);
    let mut map = serializer.serialize_map(None)?;
    for (name, value) in list {
        if let Some(value) = value {
            map.serialize_entry(name, value)?;
        }
    }
    map.end()
}

// ---------------------------------------------------------------------------------------------
// Results
// ---------------------------------------------------------------------------------------------

/// The unified finish reason.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum UnifiedFinishReason {
    /// The model stopped by itself.
    Stop,
    /// The token limit was reached.
    Length,
    /// A content filter stopped the output.
    ContentFilter,
    /// The model called tools.
    ToolCalls,
    /// The provider reported an error.
    Error,
    /// Anything else.
    Other,
}

impl UnifiedFinishReason {
    /// The string form.
    pub fn as_str(self) -> &'static str {
        match self {
            UnifiedFinishReason::Stop => "stop",
            UnifiedFinishReason::Length => "length",
            UnifiedFinishReason::ContentFilter => "content-filter",
            UnifiedFinishReason::ToolCalls => "tool-calls",
            UnifiedFinishReason::Error => "error",
            UnifiedFinishReason::Other => "other",
        }
    }
}

/// `LanguageModelV3FinishReason`: the unified reason and the provider's raw string.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FinishReason {
    /// The unified reason.
    pub unified: UnifiedFinishReason,
    /// The provider's raw reason.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub raw: Option<String>,
}

/// The input side of [`Usage`].
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct InputTokens {
    /// All input tokens.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub total: Option<i64>,
    /// Input tokens not read from a cache.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub no_cache: Option<i64>,
    /// Input tokens read from a cache.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cache_read: Option<i64>,
    /// Input tokens written to a cache.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cache_write: Option<i64>,
}

/// The output side of [`Usage`].
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OutputTokens {
    /// All output tokens.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub total: Option<i64>,
    /// Text tokens.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub text: Option<i64>,
    /// Reasoning tokens.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reasoning: Option<i64>,
}

/// `LanguageModelV3Usage`. Token counts are integers; a fractional count from a provider is
/// truncated (the TypeScript `number` would keep it).
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Usage {
    /// Input tokens.
    pub input_tokens: InputTokens,
    /// Output tokens.
    pub output_tokens: OutputTokens,
    /// The provider's raw usage object.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub raw: Option<Value>,
}

/// `SharedV3Warning`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "lowercase")]
pub enum Warning {
    /// A feature the provider does not support.
    Unsupported {
        /// The feature.
        feature: String,
        /// Details.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        details: Option<String>,
    },
    /// A feature used in a compatibility mode.
    Compatibility {
        /// The feature.
        feature: String,
        /// Details.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        details: Option<String>,
    },
    /// Anything else.
    Other {
        /// The message.
        message: String,
    },
}

/// A `source` part (`LanguageModelV3Source`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "sourceType", rename_all = "lowercase")]
pub enum Source {
    /// A URL source.
    #[serde(rename_all = "camelCase")]
    Url {
        /// The id.
        id: String,
        /// The URL.
        url: String,
        /// The title.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        title: Option<String>,
        /// Provider metadata.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        provider_metadata: Option<ProviderMetadata>,
    },
    /// A document source.
    #[serde(rename_all = "camelCase")]
    Document {
        /// The id.
        id: String,
        /// The media type.
        media_type: String,
        /// The title.
        title: String,
        /// The file name.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        filename: Option<String>,
        /// Provider metadata.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        provider_metadata: Option<ProviderMetadata>,
    },
}

/// A generated tool call (`LanguageModelV3ToolCall`); `input` is the raw JSON text.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ToolCall {
    /// The id.
    pub tool_call_id: String,
    /// The tool name.
    pub tool_name: String,
    /// The input as JSON text.
    pub input: String,
    /// Whether the provider executed it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub provider_executed: Option<bool>,
    /// Whether the tool is dynamic (not in the tool set).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dynamic: Option<bool>,
    /// Provider metadata.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub provider_metadata: Option<ProviderMetadata>,
}

/// A provider-executed tool result (`LanguageModelV3ToolResult`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ToolResult {
    /// The id of the call.
    pub tool_call_id: String,
    /// The tool name.
    pub tool_name: String,
    /// The result.
    pub result: Value,
    /// Whether the result is an error.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub is_error: Option<bool>,
    /// Whether the tool is dynamic.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dynamic: Option<bool>,
    /// Provider metadata.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub provider_metadata: Option<ProviderMetadata>,
}

/// A tool approval request emitted by a provider (`LanguageModelV3ToolApprovalRequest`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ToolApprovalRequest {
    /// The approval id.
    pub approval_id: String,
    /// The tool call it is about.
    pub tool_call_id: String,
}

/// `LanguageModelV3Content`: what `doGenerate` returns.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "kebab-case")]
pub enum Content {
    /// Text.
    #[serde(rename_all = "camelCase")]
    Text {
        /// The text.
        text: String,
        /// Provider metadata.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        provider_metadata: Option<ProviderMetadata>,
    },
    /// Reasoning.
    #[serde(rename_all = "camelCase")]
    Reasoning {
        /// The text.
        text: String,
        /// Provider metadata.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        provider_metadata: Option<ProviderMetadata>,
    },
    /// A generated file.
    #[serde(rename_all = "camelCase")]
    File {
        /// The media type.
        media_type: String,
        /// The data.
        data: FileData,
        /// Provider metadata.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        provider_metadata: Option<ProviderMetadata>,
    },
    /// A source.
    Source(Source),
    /// A tool call.
    ToolCall(ToolCall),
    /// A provider-executed tool result.
    ToolResult(ToolResult),
    /// A tool approval request.
    ToolApprovalRequest(ToolApprovalRequest),
}

/// `LanguageModelV3ResponseMetadata`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ResponseMetadata {
    /// The response id.
    pub id: Option<String>,
    /// The response timestamp (ms since the epoch).
    pub timestamp: Option<i64>,
    /// The model that answered.
    pub model_id: Option<String>,
}

/// `request` of a result: the body as sent (JSON text for `doGenerate`, the body object for
/// `doStream`, as the OpenAI-compatible provider returns them).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct RequestInfo {
    /// The body.
    pub body: Option<Value>,
}

/// `response` of a `doGenerate` result.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct GenerateResponseInfo {
    /// The metadata.
    pub metadata: ResponseMetadata,
    /// The response headers (lowercase names).
    pub headers: Option<Vec<(String, String)>>,
    /// The raw parsed response body.
    pub body: Option<Value>,
}

/// The result of [`LanguageModel::do_generate`].
#[derive(Debug, Clone, PartialEq)]
pub struct GenerateResult {
    /// The generated content, in order.
    pub content: Vec<Content>,
    /// Why generation stopped.
    pub finish_reason: FinishReason,
    /// Token usage.
    pub usage: Usage,
    /// Provider metadata.
    pub provider_metadata: Option<ProviderMetadata>,
    /// The request as sent.
    pub request: RequestInfo,
    /// The response.
    pub response: GenerateResponseInfo,
    /// Warnings about unsupported settings.
    pub warnings: Vec<Warning>,
}

/// `LanguageModelV3StreamPart`.
#[derive(Debug, Clone)]
pub enum StreamPart {
    /// The stream started (first part).
    StreamStart {
        /// Warnings about unsupported settings.
        warnings: Vec<Warning>,
    },
    /// Response metadata (usually from the first chunk).
    ResponseMetadata(ResponseMetadata),
    /// A text block starts.
    TextStart {
        /// The block id.
        id: String,
        /// Provider metadata.
        provider_metadata: Option<ProviderMetadata>,
    },
    /// Text.
    TextDelta {
        /// The block id.
        id: String,
        /// The text.
        delta: String,
        /// Provider metadata.
        provider_metadata: Option<ProviderMetadata>,
    },
    /// A text block ends.
    TextEnd {
        /// The block id.
        id: String,
        /// Provider metadata.
        provider_metadata: Option<ProviderMetadata>,
    },
    /// A reasoning block starts.
    ReasoningStart {
        /// The block id.
        id: String,
        /// Provider metadata.
        provider_metadata: Option<ProviderMetadata>,
    },
    /// Reasoning text.
    ReasoningDelta {
        /// The block id.
        id: String,
        /// The text.
        delta: String,
        /// Provider metadata.
        provider_metadata: Option<ProviderMetadata>,
    },
    /// A reasoning block ends.
    ReasoningEnd {
        /// The block id.
        id: String,
        /// Provider metadata.
        provider_metadata: Option<ProviderMetadata>,
    },
    /// The input of a tool call starts streaming.
    ToolInputStart {
        /// The tool call id.
        id: String,
        /// The tool name.
        tool_name: String,
        /// Provider metadata.
        provider_metadata: Option<ProviderMetadata>,
        /// Whether the provider executes the tool.
        provider_executed: Option<bool>,
        /// Whether the tool is dynamic.
        dynamic: Option<bool>,
        /// A display title.
        title: Option<String>,
    },
    /// A piece of tool input JSON.
    ToolInputDelta {
        /// The tool call id.
        id: String,
        /// The JSON text piece.
        delta: String,
        /// Provider metadata.
        provider_metadata: Option<ProviderMetadata>,
    },
    /// The input of a tool call is complete.
    ToolInputEnd {
        /// The tool call id.
        id: String,
        /// Provider metadata.
        provider_metadata: Option<ProviderMetadata>,
    },
    /// A tool approval request.
    ToolApprovalRequest(ToolApprovalRequest),
    /// A complete tool call.
    ToolCall(ToolCall),
    /// A provider-executed tool result.
    ToolResult(ToolResult),
    /// A generated file.
    File {
        /// The media type.
        media_type: String,
        /// The data.
        data: FileData,
        /// Provider metadata.
        provider_metadata: Option<ProviderMetadata>,
    },
    /// A source.
    Source(Source),
    /// The last part: finish reason, usage, metadata.
    Finish {
        /// Token usage.
        usage: Usage,
        /// Why generation stopped.
        finish_reason: FinishReason,
        /// Provider metadata.
        provider_metadata: Option<ProviderMetadata>,
    },
    /// A raw provider chunk (`includeRawChunks`).
    Raw {
        /// The chunk as JSON (`None` when the chunk was not valid JSON).
        raw_value: Option<Value>,
    },
    /// An error inside the stream (the stream continues).
    Error {
        /// The error.
        error: AiError,
    },
}

impl StreamPart {
    /// The JSON of the TypeScript part object (the differential tests compare it).
    pub fn to_json(&self) -> Value {
        let mut out = Map::new();
        let mut put = |key: &str, value: Value| {
            out.insert(key.to_string(), value);
        };
        let opt_meta = |meta: &Option<ProviderMetadata>| meta.clone().map(Value::Object);
        match self {
            StreamPart::StreamStart { warnings } => {
                put("type", "stream-start".into());
                put("warnings", to_value(warnings));
            }
            StreamPart::ResponseMetadata(meta) => {
                put("type", "response-metadata".into());
                if let Some(id) = &meta.id {
                    put("id", id.clone().into());
                }
                if let Some(model) = &meta.model_id {
                    put("modelId", model.clone().into());
                }
                if let Some(ts) = meta.timestamp {
                    put("timestamp", zc_json::date::to_iso(ts).into());
                }
            }
            StreamPart::TextStart {
                id,
                provider_metadata,
            }
            | StreamPart::TextEnd {
                id,
                provider_metadata,
            }
            | StreamPart::ReasoningStart {
                id,
                provider_metadata,
            }
            | StreamPart::ReasoningEnd {
                id,
                provider_metadata,
            }
            | StreamPart::ToolInputEnd {
                id,
                provider_metadata,
            } => {
                let kind = match self {
                    StreamPart::TextStart { .. } => "text-start",
                    StreamPart::TextEnd { .. } => "text-end",
                    StreamPart::ReasoningStart { .. } => "reasoning-start",
                    StreamPart::ReasoningEnd { .. } => "reasoning-end",
                    _ => "tool-input-end",
                };
                put("type", kind.into());
                put("id", id.clone().into());
                if let Some(meta) = opt_meta(provider_metadata) {
                    put("providerMetadata", meta);
                }
            }
            StreamPart::TextDelta {
                id,
                delta,
                provider_metadata,
            }
            | StreamPart::ReasoningDelta {
                id,
                delta,
                provider_metadata,
            }
            | StreamPart::ToolInputDelta {
                id,
                delta,
                provider_metadata,
            } => {
                let kind = match self {
                    StreamPart::TextDelta { .. } => "text-delta",
                    StreamPart::ReasoningDelta { .. } => "reasoning-delta",
                    _ => "tool-input-delta",
                };
                put("type", kind.into());
                put("id", id.clone().into());
                put("delta", delta.clone().into());
                if let Some(meta) = opt_meta(provider_metadata) {
                    put("providerMetadata", meta);
                }
            }
            StreamPart::ToolInputStart {
                id,
                tool_name,
                provider_metadata,
                provider_executed,
                dynamic,
                title,
            } => {
                put("type", "tool-input-start".into());
                put("id", id.clone().into());
                put("toolName", tool_name.clone().into());
                if let Some(meta) = opt_meta(provider_metadata) {
                    put("providerMetadata", meta);
                }
                if let Some(flag) = provider_executed {
                    put("providerExecuted", (*flag).into());
                }
                if let Some(flag) = dynamic {
                    put("dynamic", (*flag).into());
                }
                if let Some(title) = title {
                    put("title", title.clone().into());
                }
            }
            StreamPart::ToolApprovalRequest(request) => {
                put("type", "tool-approval-request".into());
                merge_into(&mut out, to_value(request));
            }
            StreamPart::ToolCall(call) => {
                put("type", "tool-call".into());
                merge_into(&mut out, to_value(call));
            }
            StreamPart::ToolResult(result) => {
                put("type", "tool-result".into());
                merge_into(&mut out, to_value(result));
            }
            StreamPart::File {
                media_type,
                data,
                provider_metadata,
            } => {
                put("type", "file".into());
                put("mediaType", media_type.clone().into());
                put("data", to_value(data));
                if let Some(meta) = opt_meta(provider_metadata) {
                    put("providerMetadata", meta);
                }
            }
            StreamPart::Source(source) => {
                put("type", "source".into());
                merge_into(&mut out, to_value(source));
            }
            StreamPart::Finish {
                usage,
                finish_reason,
                provider_metadata,
            } => {
                put("type", "finish".into());
                put("finishReason", to_value(finish_reason));
                put("usage", to_value(usage));
                if let Some(meta) = opt_meta(provider_metadata) {
                    put("providerMetadata", meta);
                }
            }
            StreamPart::Raw { raw_value } => {
                put("type", "raw".into());
                if let Some(raw) = raw_value {
                    put("rawValue", raw.clone());
                }
            }
            StreamPart::Error { error } => {
                put("type", "error".into());
                put("error", error.to_json());
            }
        }
        Value::Object(out)
    }
}

/// The stream of a `doStream` call: a pull iterator of parts.
pub trait LanguageModelStream: Send {
    /// The next part; `Ok(None)` at the end; `Err` when the stream failed (no parts follow).
    /// Blocks on the HTTP body; returns `Err(AiError::Cancelled)` promptly once `cancel` fires.
    fn next(&mut self, cancel: &CancelToken) -> Result<Option<StreamPart>, AiError>;
}

/// `response` of a `doStream` result.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct StreamResponseInfo {
    /// The response headers (lowercase names).
    pub headers: Option<Vec<(String, String)>>,
}

/// The result of [`LanguageModel::do_stream`].
pub struct StreamResult {
    /// The parts.
    pub stream: Box<dyn LanguageModelStream>,
    /// The request as sent.
    pub request: RequestInfo,
    /// The response headers.
    pub response: StreamResponseInfo,
}

impl std::fmt::Debug for StreamResult {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("StreamResult")
            .field("request", &self.request)
            .field("response", &self.response)
            .finish_non_exhaustive()
    }
}

/// `supportedUrls`: media type pattern (`image/*`) to URL regular expression sources.
pub type SupportedUrls = Vec<(String, Vec<String>)>;

/// `LanguageModelV3`: one model of one provider.
pub trait LanguageModel: Send + Sync {
    /// Always `"v3"`.
    fn specification_version(&self) -> &'static str {
        "v3"
    }

    /// The provider id (`<name>.chat`, `anthropic.messages`, `openai.responses`).
    fn provider(&self) -> &str;

    /// The model id.
    fn model_id(&self) -> &str;

    /// URLs the model accepts without download.
    fn supported_urls(&self) -> SupportedUrls {
        Vec::new()
    }

    /// One non-streaming call.
    fn do_generate(
        &self,
        options: CallOptions,
        cancel: &CancelToken,
    ) -> Result<GenerateResult, AiError>;

    /// One streaming call. Returns once the response headers arrived; the parts are read from
    /// the returned stream.
    fn do_stream(
        &self,
        options: CallOptions,
        cancel: &CancelToken,
    ) -> Result<StreamResult, AiError>;
}

/// `serde_json::to_value` for this crate's own types, which always serialize.
pub(crate) fn to_value<T: Serialize>(value: &T) -> Value {
    serde_json::to_value(value).unwrap_or(Value::Null)
}

fn merge_into(out: &mut Map<String, Value>, value: Value) {
    if let Value::Object(map) = value {
        for (key, item) in map {
            out.insert(key, item);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn prompt_round_trips_through_the_typescript_shape() {
        let text = r#"[{"role":"system","content":"s"},{"role":"user","content":[{"type":"text","text":"Hi"},{"type":"file","mediaType":"image/png","data":"AAAA"}]},{"role":"assistant","content":[{"type":"reasoning","text":"r"},{"type":"tool-call","toolCallId":"c","toolName":"t","input":{"a":1}}]},{"role":"tool","content":[{"type":"tool-result","toolCallId":"c","toolName":"t","output":{"type":"execution-denied"}}]}]"#;
        let prompt: Prompt = serde_json::from_str(text).expect("valid prompt JSON");
        assert_eq!(zc_json::stringify::to_string(&to_value(&prompt)), text);
    }

    #[test]
    fn call_options_print_in_stream_text_order() {
        let options = CallOptions {
            temperature: Some(1.0),
            prompt: vec![Message::System {
                content: "x".into(),
                provider_options: None,
            }],
            headers: Some(vec![("a".into(), Some("1".into())), ("b".into(), None)]),
            include_raw_chunks: Some(false),
            ..CallOptions::default()
        };
        assert_eq!(
            zc_json::stringify::to_string(&to_value(&options)),
            r#"{"temperature":1,"prompt":[{"role":"system","content":"x"}],"headers":{"a":"1"},"includeRawChunks":false}"#
        );
    }

    #[test]
    fn stream_parts_print_like_the_typescript_objects() {
        let part = StreamPart::Finish {
            usage: Usage {
                input_tokens: InputTokens {
                    total: Some(3),
                    no_cache: Some(3),
                    cache_read: Some(0),
                    cache_write: None,
                },
                output_tokens: OutputTokens {
                    total: Some(1),
                    text: Some(1),
                    reasoning: Some(0),
                },
                raw: Some(json!({"prompt_tokens": 3})),
            },
            finish_reason: FinishReason {
                unified: UnifiedFinishReason::Stop,
                raw: Some("stop".into()),
            },
            provider_metadata: Some(Map::new()),
        };
        assert_eq!(
            zc_json::stringify::to_string(&part.to_json()),
            r#"{"type":"finish","finishReason":{"unified":"stop","raw":"stop"},"usage":{"inputTokens":{"total":3,"noCache":3,"cacheRead":0},"outputTokens":{"total":1,"text":1,"reasoning":0},"raw":{"prompt_tokens":3}},"providerMetadata":{}}"#
        );
    }
}
