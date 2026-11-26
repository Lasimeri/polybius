//! `generateText` of `ai` 6.0.193 (`src/generate-text/generate-text.ts`) and the step result
//! types shared with `stream_text` (`StepResult`, `src/generate-text/step-result.ts`).
//!
//! One step per call, as ZCodium calls it (no `stopWhen`, so `stepCountIs(1)`): the prompt is
//! standardized and converted, the tools prepared, `doGenerate` runs under the SDK's retries,
//! tool calls are parsed (invalid calls become `tool-error`s), tools with `execute` run, tools
//! that need approval yield `tool-approval-request`s, and the output is parsed when the finish
//! reason is `stop`.
//!
//! Not ported (no caller): multi-step loops (`stopWhen`, `prepareStep`), the tool approval
//! continuation of an earlier step (`collectToolApprovals` executing approved calls), callbacks
//! (`onStepFinish`, `onFinish`, `experimental_on*`), telemetry, `response.messages`. Warnings go
//! to the optional `on_warnings` callback instead of `console.warn`.

use std::sync::Arc;

use serde_json::{Map, Value};
use zc_rt::{CancelToken, Clock, SystemClock};

use crate::error::AiError;
use crate::http::with_user_agent_suffix;
use crate::output::Output;
use crate::prompt::{
    CallSettings, ModelMessage, PromptInput, SystemPrompt, convert_to_language_model_prompt,
    prepare_call_settings, standardize_prompt,
};
use crate::retry::{prepare_retries, retry_with_exponential_backoff};
use crate::tools::{
    ToolSet, TypedToolCall, TypedToolOutput, execute_tool_call, find_tool, invalid_tool_call_error,
    is_approval_needed, parse_tool_call, prepare_tools_and_tool_choice,
};
use crate::types::{
    CallOptions, Content, FileData, HeaderList, LanguageModel, ProviderMetadata, ProviderOptions,
    RequestInfo, Source, ToolChoice, UnifiedFinishReason, Warning,
};
use crate::usage::{
    LanguageModelUsage, add_language_model_usage, as_language_model_usage,
    create_null_language_model_usage,
};
use crate::util::{IdGenerator, create_id_generator};

/// The version of `ai` whose behaviour (and user agent) is ported.
pub const AI_VERSION: &str = "6.0.193";

/// `experimental_include`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Include {
    /// Keep the request body in step results (default true).
    pub request_body: Option<bool>,
    /// Keep the response body in step results (default true; generate only).
    pub response_body: Option<bool>,
}

/// Receives the warnings of a step (`logWarnings`), with the provider and model id.
pub type WarningLogger = Arc<dyn Fn(&[Warning], &str, &str) + Send + Sync>;

/// `formatWarning` of `ai` (what `logWarnings` prints with `console.warn`).
pub fn format_warning(warning: &Warning, provider: &str, model: &str) -> String {
    let prefix = format!("AI SDK Warning ({provider} / {model}):");
    match warning {
        Warning::Unsupported { feature, details } => {
            let mut message = format!("{prefix} The feature \"{feature}\" is not supported.");
            if let Some(details) = details.as_ref().filter(|d| !d.is_empty()) {
                message.push(' ');
                message.push_str(details);
            }
            message
        }
        Warning::Compatibility { feature, details } => {
            let mut message =
                format!("{prefix} The feature \"{feature}\" is used in a compatibility mode.");
            if let Some(details) = details.as_ref().filter(|d| !d.is_empty()) {
                message.push(' ');
                message.push_str(details);
            }
            message
        }
        Warning::Other { message } => format!("{prefix} {message}"),
    }
}

/// The response of a step.
#[derive(Debug, Clone, PartialEq)]
pub struct StepResponse {
    /// The response id (the provider's, or a generated `aitxt-...` id).
    pub id: String,
    /// The timestamp (ms since the epoch).
    pub timestamp: i64,
    /// The model id.
    pub model_id: String,
    /// The response headers.
    pub headers: Option<Vec<(String, String)>>,
    /// The raw response body (generate only, unless excluded).
    pub body: Option<Value>,
}

impl StepResponse {
    /// The JSON of the TypeScript object (`timestamp` as an ISO string).
    pub fn to_json(&self) -> Value {
        let mut out = Map::new();
        out.insert("id".into(), Value::String(self.id.clone()));
        out.insert(
            "timestamp".into(),
            Value::String(zc_json::date::to_iso(self.timestamp)),
        );
        out.insert("modelId".into(), Value::String(self.model_id.clone()));
        if let Some(headers) = &self.headers {
            out.insert("headers".into(), crate::error::headers_to_json(headers));
        }
        if let Some(body) = &self.body {
            out.insert("body".into(), body.clone());
        }
        Value::Object(out)
    }
}

/// The JSON of a request record (`{ body }`, or `{}` without a body).
pub fn request_json(request: &RequestInfo) -> Value {
    let mut out = Map::new();
    if let Some(body) = &request.body {
        out.insert("body".into(), body.clone());
    }
    Value::Object(out)
}

/// One element of a step's content.
#[derive(Debug, Clone)]
pub enum StepContent {
    /// Text.
    Text {
        /// The text.
        text: String,
        /// Provider metadata.
        provider_metadata: Option<ProviderMetadata>,
    },
    /// Reasoning.
    Reasoning {
        /// The text.
        text: String,
        /// Provider metadata.
        provider_metadata: Option<ProviderMetadata>,
    },
    /// A source.
    Source(Source),
    /// A generated file.
    File {
        /// The media type.
        media_type: String,
        /// The data.
        data: FileData,
        /// Provider metadata.
        provider_metadata: Option<ProviderMetadata>,
    },
    /// A tool call.
    ToolCall(Box<TypedToolCall>),
    /// A tool result or tool error.
    ToolOutput(Box<TypedToolOutput>),
    /// A tool approval request.
    ToolApprovalRequest {
        /// The approval id.
        approval_id: String,
        /// The call.
        tool_call: Box<TypedToolCall>,
    },
}

/// The JSON of a reasoning or text content element.
fn text_like_json(kind: &str, text: &str, provider_metadata: &Option<ProviderMetadata>) -> Value {
    let mut out = Map::new();
    out.insert("type".into(), kind.into());
    out.insert("text".into(), Value::String(text.to_string()));
    if let Some(meta) = provider_metadata {
        out.insert("providerMetadata".into(), Value::Object(meta.clone()));
    }
    Value::Object(out)
}

impl StepContent {
    /// The JSON of the TypeScript content part.
    pub fn to_json(&self) -> Value {
        match self {
            StepContent::Text {
                text,
                provider_metadata,
            } => text_like_json("text", text, provider_metadata),
            StepContent::Reasoning {
                text,
                provider_metadata,
            } => text_like_json("reasoning", text, provider_metadata),
            StepContent::Source(source) => {
                let mut value = crate::types::to_value(source);
                if let Value::Object(map) = &mut value {
                    map.insert("type".into(), "source".into());
                }
                value
            }
            StepContent::File {
                media_type,
                data,
                provider_metadata,
            } => {
                let mut out = Map::new();
                out.insert("type".into(), "file".into());
                out.insert(
                    "file".into(),
                    serde_json::json!({ "mediaType": media_type, "data": crate::types::to_value(data) }),
                );
                if let Some(meta) = provider_metadata {
                    out.insert("providerMetadata".into(), Value::Object(meta.clone()));
                }
                Value::Object(out)
            }
            StepContent::ToolCall(call) => call.to_json(),
            StepContent::ToolOutput(output) => output.to_json(),
            StepContent::ToolApprovalRequest {
                approval_id,
                tool_call,
            } => serde_json::json!({
                "type": "tool-approval-request",
                "approvalId": approval_id,
                "toolCall": tool_call.to_json(),
            }),
        }
    }
}

/// `StepResult`.
#[derive(Debug, Clone)]
pub struct StepResult {
    /// The step number (0-based).
    pub step_number: usize,
    /// The content, in order.
    pub content: Vec<StepContent>,
    /// The unified finish reason.
    pub finish_reason: UnifiedFinishReason,
    /// The provider's raw finish reason.
    pub raw_finish_reason: Option<String>,
    /// The usage of the step (with `raw`).
    pub usage: LanguageModelUsage,
    /// The warnings of the step.
    pub warnings: Vec<Warning>,
    /// The request.
    pub request: RequestInfo,
    /// The response.
    pub response: StepResponse,
    /// Provider metadata.
    pub provider_metadata: Option<ProviderMetadata>,
}

impl StepResult {
    /// `text`: all text parts joined.
    pub fn text(&self) -> String {
        self.content
            .iter()
            .filter_map(|c| match c {
                StepContent::Text { text, .. } => Some(text.as_str()),
                _ => None,
            })
            .collect()
    }

    /// `reasoning`: the reasoning parts.
    pub fn reasoning(&self) -> Vec<&StepContent> {
        self.content
            .iter()
            .filter(|c| matches!(c, StepContent::Reasoning { .. }))
            .collect()
    }

    /// `reasoningText`: `None` without reasoning parts.
    pub fn reasoning_text(&self) -> Option<String> {
        let parts: Vec<&str> = self
            .content
            .iter()
            .filter_map(|c| match c {
                StepContent::Reasoning { text, .. } => Some(text.as_str()),
                _ => None,
            })
            .collect();
        (!parts.is_empty()).then(|| parts.concat())
    }

    /// `toolCalls`.
    pub fn tool_calls(&self) -> Vec<&TypedToolCall> {
        self.content
            .iter()
            .filter_map(|c| match c {
                StepContent::ToolCall(call) => Some(call.as_ref()),
                _ => None,
            })
            .collect()
    }

    /// `toolResults` (successful outputs only).
    pub fn tool_results(&self) -> Vec<&TypedToolOutput> {
        self.content
            .iter()
            .filter_map(|c| match c {
                StepContent::ToolOutput(output) if !output.is_error => Some(output.as_ref()),
                _ => None,
            })
            .collect()
    }

    /// `sources`.
    pub fn sources(&self) -> Vec<&Source> {
        self.content
            .iter()
            .filter_map(|c| match c {
                StepContent::Source(source) => Some(source),
                _ => None,
            })
            .collect()
    }
}

/// The options of [`generate_text`] (the subset ZCodium passes, plus test hooks).
#[derive(Clone)]
pub struct GenerateTextOptions {
    /// The model.
    pub model: Arc<dyn LanguageModel>,
    /// The `system` option.
    pub system: Option<SystemPrompt>,
    /// The `prompt` option.
    pub prompt: Option<PromptInput>,
    /// The `messages` option.
    pub messages: Option<Vec<ModelMessage>>,
    /// `allowSystemInMessages`.
    pub allow_system_in_messages: Option<bool>,
    /// The tools.
    pub tools: Option<ToolSet>,
    /// The tool choice (default `auto` when tools are given).
    pub tool_choice: Option<ToolChoice>,
    /// `activeTools`.
    pub active_tools: Option<Vec<String>>,
    /// Sampling settings.
    pub settings: CallSettings,
    /// `maxRetries` (default 2).
    pub max_retries: Option<f64>,
    /// The abort signal.
    pub abort: CancelToken,
    /// Extra headers.
    pub headers: Option<HeaderList>,
    /// Provider options.
    pub provider_options: Option<ProviderOptions>,
    /// The output (`Output.object` sends a JSON response format).
    pub output: Option<Output>,
    /// `experimental_include`.
    pub include: Include,
    /// The clock of retry delays and default timestamps.
    pub clock: Arc<dyn Clock>,
    /// The id generator (`_internal.generateId`).
    pub generate_id: Option<IdGenerator>,
    /// Receives the warnings of each step.
    pub on_warnings: Option<WarningLogger>,
}

impl GenerateTextOptions {
    /// Options with these messages and every other option at its default.
    pub fn new(model: Arc<dyn LanguageModel>, messages: Vec<ModelMessage>) -> Self {
        GenerateTextOptions {
            model,
            system: None,
            prompt: None,
            messages: Some(messages),
            allow_system_in_messages: None,
            tools: None,
            tool_choice: None,
            active_tools: None,
            settings: CallSettings::default(),
            max_retries: None,
            abort: CancelToken::new(),
            headers: None,
            provider_options: None,
            output: None,
            include: Include::default(),
            clock: Arc::new(SystemClock::new()),
            generate_id: None,
            on_warnings: None,
        }
    }
}

/// The result of [`generate_text`].
#[derive(Debug, Clone)]
pub struct GenerateTextResult {
    /// Every step (one).
    pub steps: Vec<StepResult>,
    /// The usage of all steps.
    pub total_usage: LanguageModelUsage,
    /// The parsed output (`None` unless the finish reason was `stop`).
    pub output: Option<Value>,
}

impl GenerateTextResult {
    /// The last step.
    pub fn final_step(&self) -> &StepResult {
        self.steps
            .last()
            .expect("generate_text returns at least one step")
    }

    /// `text`.
    pub fn text(&self) -> String {
        self.final_step().text()
    }

    /// `finishReason`.
    pub fn finish_reason(&self) -> UnifiedFinishReason {
        self.final_step().finish_reason
    }

    /// `output`: `NoOutputGeneratedError` when there is none.
    pub fn output(&self) -> Result<&Value, AiError> {
        self.output
            .as_ref()
            .ok_or_else(|| AiError::NoOutputGenerated {
                message: "No output generated.".into(),
            })
    }
}

/// The prepared call shared by `generate_text` and `stream_text`.
pub(crate) struct PreparedCall {
    pub(crate) messages: Vec<ModelMessage>,
    pub(crate) options: CallOptions,
}

/// What [`prepare_call`] needs from the options of either function.
pub(crate) struct CallInput<'a> {
    pub(crate) system: Option<SystemPrompt>,
    pub(crate) prompt: Option<PromptInput>,
    pub(crate) messages: Option<Vec<ModelMessage>>,
    pub(crate) allow_system_in_messages: Option<bool>,
    pub(crate) tools: Option<&'a ToolSet>,
    pub(crate) tool_choice: Option<&'a ToolChoice>,
    pub(crate) active_tools: Option<&'a [String]>,
    pub(crate) settings: &'a CallSettings,
}

/// Standardizes and converts the prompt and prepares tools for one step.
pub(crate) fn prepare_call(input: CallInput<'_>) -> Result<PreparedCall, AiError> {
    let standardized = standardize_prompt(
        input.system,
        input.prompt,
        input.messages,
        input.allow_system_in_messages,
    )?;
    let provider_prompt = convert_to_language_model_prompt(&standardized)?;
    let (tools, tool_choice) =
        prepare_tools_and_tool_choice(input.tools, input.tool_choice, input.active_tools);
    let prepared = prepare_call_settings(input.settings)?;
    Ok(PreparedCall {
        messages: standardized.messages,
        options: CallOptions {
            max_output_tokens: prepared.max_output_tokens,
            temperature: prepared.temperature,
            top_p: prepared.top_p,
            top_k: prepared.top_k,
            presence_penalty: prepared.presence_penalty,
            frequency_penalty: prepared.frequency_penalty,
            stop_sequences: prepared.stop_sequences,
            seed: prepared.seed,
            tools,
            tool_choice,
            response_format: None,
            prompt: provider_prompt,
            provider_options: None,
            headers: None,
            include_raw_chunks: None,
        },
    })
}

/// `generateText(options)`.
pub fn generate_text(options: GenerateTextOptions) -> Result<GenerateTextResult, AiError> {
    let max_retries = prepare_retries(options.max_retries)?;
    prepare_call_settings(&options.settings)?;
    let generate_id = options
        .generate_id
        .clone()
        .unwrap_or_else(|| create_id_generator(Some("aitxt"), 24));
    let headers: HeaderList = with_user_agent_suffix(
        &options.headers.clone().unwrap_or_default(),
        &[&format!("ai/{AI_VERSION}")],
    )
    .into_iter()
    .map(|(k, v)| (k, Some(v)))
    .collect();
    let mut prepared = prepare_call(CallInput {
        system: options.system.clone(),
        prompt: options.prompt.clone(),
        messages: options.messages.clone(),
        allow_system_in_messages: options.allow_system_in_messages,
        tools: options.tools.as_ref(),
        tool_choice: options.tool_choice.as_ref(),
        active_tools: options.active_tools.as_deref(),
        settings: &options.settings,
    })?;
    prepared.options.response_format = options.output.as_ref().map(Output::response_format);
    prepared.options.provider_options = options.provider_options.clone();
    prepared.options.headers = Some(headers);
    let model = options.model.clone();
    let cancel = options.abort.clone();
    let result =
        retry_with_exponential_backoff(max_retries, options.clock.as_ref(), &cancel, || {
            model.do_generate(prepared.options.clone(), &cancel)
        })?;
    let response = StepResponse {
        id: result
            .response
            .metadata
            .id
            .clone()
            .unwrap_or_else(|| generate_id()),
        timestamp: result
            .response
            .metadata
            .timestamp
            .unwrap_or_else(|| options.clock.wall_ms()),
        model_id: result
            .response
            .metadata
            .model_id
            .clone()
            .unwrap_or_else(|| model.model_id().to_string()),
        headers: result.response.headers.clone(),
        body: if options.include.response_body.unwrap_or(true) {
            result.response.body.clone()
        } else {
            None
        },
    };
    let tools = options.tools.as_ref();
    let step_tool_calls: Vec<TypedToolCall> = result
        .content
        .iter()
        .filter_map(|c| match c {
            Content::ToolCall(call) => Some(parse_tool_call(call, tools)),
            _ => None,
        })
        .collect();
    let mut approvals: Vec<(String, TypedToolCall)> = Vec::new();
    for call in &step_tool_calls {
        if call.invalid == Some(true) {
            continue;
        }
        if let Some(tool) = find_tool(tools, &call.tool_name)
            && is_approval_needed(tool)
        {
            approvals.push((generate_id(), call.clone()));
        }
    }
    let mut outputs: Vec<TypedToolOutput> = step_tool_calls
        .iter()
        .filter(|c| c.invalid == Some(true) && c.dynamic == Some(true))
        .map(invalid_tool_call_error)
        .collect();
    if tools.is_some() {
        for call in step_tool_calls
            .iter()
            .filter(|c| c.provider_executed != Some(true))
        {
            if call.invalid == Some(true)
                || approvals
                    .iter()
                    .any(|(_, a)| a.tool_call_id == call.tool_call_id)
            {
                continue;
            }
            if let Some(output) = execute_tool_call(call, tools, &prepared.messages, &cancel) {
                outputs.push(output);
            }
        }
    }
    let mut content = Vec::new();
    for part in &result.content {
        match part {
            Content::Text {
                text,
                provider_metadata,
            } => content.push(StepContent::Text {
                text: text.clone(),
                provider_metadata: provider_metadata.clone(),
            }),
            Content::Reasoning {
                text,
                provider_metadata,
            } => content.push(StepContent::Reasoning {
                text: text.clone(),
                provider_metadata: provider_metadata.clone(),
            }),
            Content::Source(source) => content.push(StepContent::Source(source.clone())),
            Content::File {
                media_type,
                data,
                provider_metadata,
            } => content.push(StepContent::File {
                media_type: media_type.clone(),
                data: data.clone(),
                provider_metadata: provider_metadata.clone(),
            }),
            Content::ToolCall(call) => {
                if let Some(parsed) = step_tool_calls
                    .iter()
                    .find(|c| c.tool_call_id == call.tool_call_id)
                {
                    content.push(StepContent::ToolCall(Box::new(parsed.clone())));
                }
            }
            Content::ToolResult(provider_result) => {
                let Some(call) = step_tool_calls
                    .iter()
                    .find(|c| c.tool_call_id == provider_result.tool_call_id)
                else {
                    return Err(AiError::Message(format!(
                        "Tool call {} not found.",
                        provider_result.tool_call_id
                    )));
                };
                let is_error = provider_result.is_error == Some(true);
                content.push(StepContent::ToolOutput(Box::new(TypedToolOutput {
                    is_error,
                    tool_call_id: provider_result.tool_call_id.clone(),
                    tool_name: provider_result.tool_name.clone(),
                    input: call.input.clone(),
                    output: (!is_error).then(|| provider_result.result.clone()),
                    error: is_error.then(|| AiError::Value(provider_result.result.clone())),
                    provider_executed: Some(true),
                    dynamic: call.dynamic,
                    provider_metadata: provider_result.provider_metadata.clone(),
                })));
            }
            Content::ToolApprovalRequest(request) => {
                let Some(call) = step_tool_calls
                    .iter()
                    .find(|c| c.tool_call_id == request.tool_call_id)
                else {
                    return Err(AiError::Message(format!(
                        "Tool call {} not found for approval request {}.",
                        request.tool_call_id, request.approval_id
                    )));
                };
                content.push(StepContent::ToolApprovalRequest {
                    approval_id: request.approval_id.clone(),
                    tool_call: Box::new(call.clone()),
                });
            }
        }
    }
    content.extend(
        outputs
            .into_iter()
            .map(|output| StepContent::ToolOutput(Box::new(output))),
    );
    content.extend(approvals.into_iter().map(|(approval_id, tool_call)| {
        StepContent::ToolApprovalRequest {
            approval_id,
            tool_call: Box::new(tool_call),
        }
    }));
    let request = if options.include.request_body.unwrap_or(true) {
        result.request.clone()
    } else {
        RequestInfo { body: None }
    };
    if let Some(logger) = &options.on_warnings
        && !result.warnings.is_empty()
    {
        logger(&result.warnings, model.provider(), model.model_id());
    }
    let step = StepResult {
        step_number: 0,
        content,
        finish_reason: result.finish_reason.unified,
        raw_finish_reason: result.finish_reason.raw.clone(),
        usage: as_language_model_usage(&result.usage),
        warnings: result.warnings.clone(),
        request,
        response,
        provider_metadata: result.provider_metadata.clone(),
    };
    let total_usage = add_language_model_usage(&create_null_language_model_usage(), &step.usage);
    let output = if step.finish_reason == UnifiedFinishReason::Stop {
        Some(
            options
                .output
                .clone()
                .unwrap_or_default()
                .parse_complete_output(&step.text())?,
        )
    } else {
        None
    };
    Ok(GenerateTextResult {
        steps: vec![step],
        total_usage,
        output,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn warnings_format_like_log_warnings() {
        let warning = Warning::Unsupported {
            feature: "topK".into(),
            details: None,
        };
        assert_eq!(
            format_warning(&warning, "mock.chat", "m"),
            "AI SDK Warning (mock.chat / m): The feature \"topK\" is not supported."
        );
        let other = Warning::Other {
            message: "x".into(),
        };
        assert_eq!(
            format_warning(&other, "p", "m"),
            "AI SDK Warning (p / m): x"
        );
    }
}
