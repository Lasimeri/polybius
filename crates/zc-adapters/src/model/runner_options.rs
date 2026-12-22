//! Port of `apps/zcode-cli/packages/adapters/src/model/runner-options.ts` (255 lines): the
//! `generateText` / `streamText` options of one attempt.
//!
//! Differences from the TypeScript:
//! - The options are the typed `zc_aisdk` structs; `removeUndefined` is the absence of an
//!   `Option`. The message and tool transforms can fail (they throw in the TypeScript), so both
//!   builders return a `Result`.
//! - `shouldIncludeStreamResponseBody` reads the account access mode `start-plan`, an account
//!   feature (docs/PORTING.md section 7, `accountAccess` is not ported): it is always false, so
//!   the response body is included only when model IO is recorded.
//! - `env` is not read by either builder in the TypeScript; it is left out.

use serde_json::{Map, Value, json};
use zc_aisdk::generate_text::Include;
use zc_aisdk::output::Output;
use zc_aisdk::prompt::CallSettings;
use zc_aisdk::types::ToolChoice;
use zc_contracts::model::index::{ModelToolChoice, ModelToolChoiceMode};

use super::errors::AiSdkModelAdapterError;
use super::model_execution::AiSdkProviderKind;
use super::model_request_headers::{HeaderRecord, without_model_query_source_header};
use super::runner_runtime::{
    AiSdkGenerateTextOptions, AiSdkModelTextRequest, AiSdkStreamTextOptions, ResolvedAiSdkModel,
};
use super::runner_status::{ModelStatusContext, create_model_request_attribution_headers};
use super::tool_search::tool_search_headers;
use super::tool_transform::{
    AiSdkToolTransformOptions, ToolTransformProviderKind, to_ai_sdk_tools,
};
use super::transform::{AiSdkMessageTransformOptions, to_ai_sdk_messages};

type AdapterResult<T> = Result<T, Box<AiSdkModelAdapterError>>;

/// zcode-plan business codes often appear only in the finish chunk's `response.body`; the
/// streaming path must enable it explicitly. The condition is the account mode `start-plan`
/// (not ported), so it never holds.
pub fn should_include_stream_response_body(_resolved: &ResolvedAiSdkModel) -> bool {
    false
}

fn merge_request_headers(
    provider_headers: Option<&HeaderRecord>,
    attribution_headers: HeaderRecord,
) -> HeaderRecord {
    // A generic case-insensitive dedupe would change how the SDK merges legacy attribution
    // headers; only the static query-source value is removed here.
    let mut merged = without_model_query_source_header(provider_headers);
    for (name, value) in attribution_headers {
        match merged.iter_mut().find(|(key, _)| *key == name) {
            Some(entry) => entry.1 = value,
            None => merged.push((name, value)),
        }
    }
    merged
}

/// The input of [`create_generate_text_options`] and [`create_stream_text_options`].
pub struct CreateTextOptionsInput<'a> {
    /// `anthropicMetadataUserId`.
    pub anthropic_metadata_user_id: Option<String>,
    /// `includeModelIO`.
    pub include_model_io: bool,
    /// `request`.
    pub request: &'a AiSdkModelTextRequest,
    /// `resolved`.
    pub resolved: &'a ResolvedAiSdkModel,
    /// `statusContext`.
    pub status_context: &'a ModelStatusContext,
}

struct CommonOptions {
    messages: Vec<zc_aisdk::prompt::ModelMessage>,
    tools: Option<zc_aisdk::tools::ToolSet>,
    tool_choice: Option<ToolChoice>,
    settings: CallSettings,
    headers: zc_aisdk::types::HeaderList,
}

fn tool_transform_kind(kind: AiSdkProviderKind) -> ToolTransformProviderKind {
    match kind {
        AiSdkProviderKind::OpenAI => ToolTransformProviderKind::Openai,
        AiSdkProviderKind::Anthropic => ToolTransformProviderKind::Anthropic,
        AiSdkProviderKind::OpenAICompatible => ToolTransformProviderKind::OpenaiCompatible,
    }
}

fn common_options(
    input: &CreateTextOptionsInput<'_>,
    provider_options: Option<&Map<String, Value>>,
) -> AdapterResult<CommonOptions> {
    let request = input.request;
    let resolved = input.resolved;
    let messages = to_ai_sdk_messages(
        &request.messages,
        &AiSdkMessageTransformOptions {
            tool_search_enabled: request.tool_search_enabled,
            api_format: resolve_provider_api_format(provider_options),
            provider_options: provider_options.cloned(),
            provider_kind: Some(tool_transform_kind(resolved.provider_kind)),
            strip_media: None,
            input_format: Some(resolved.properties.input_format),
        },
    )?;
    let tools = to_ai_sdk_tools(
        request.tools.as_deref(),
        &AiSdkToolTransformOptions {
            tool_search_enabled: request.tool_search_enabled,
            requires_mfjs_tool_schema: Some(resolved.properties.requires_mfjs_tool_schema),
            supports_native_web_search: Some(resolved.properties.supports_native_web_search),
            provider_kind: Some(tool_transform_kind(resolved.provider_kind)),
            model_id: Some(resolved.model_id.clone()),
        },
    )?;
    let settings = CallSettings {
        temperature: request.settings.temperature,
        top_p: request.settings.top_p,
        top_k: request.settings.top_k.map(|k| k as f64),
        presence_penalty: request.settings.presence_penalty,
        frequency_penalty: request.settings.frequency_penalty,
        stop_sequences: request.settings.stop_sequences.clone(),
        seed: request.settings.seed.map(|s| s as f64),
        ..CallSettings::default()
    };
    let headers = merge_request_headers(
        tool_search_headers(resolved.headers.clone(), request.tool_search_enabled).as_ref(),
        create_model_request_attribution_headers(input.status_context),
    );
    Ok(CommonOptions {
        messages,
        tools,
        tool_choice: to_ai_sdk_tool_choice(request.tool_choice.as_ref()),
        settings,
        headers: headers
            .into_iter()
            .map(|(name, value)| (name, Some(value)))
            .collect(),
    })
}

/// `createGenerateTextOptions`.
pub fn create_generate_text_options(
    input: CreateTextOptionsInput<'_>,
) -> AdapterResult<AiSdkGenerateTextOptions> {
    let provider_options = merge_provider_options(
        input.resolved.provider_options.as_ref(),
        input.request.provider_options.as_ref(),
    );
    let provider_options_with_metadata = merge_anthropic_request_metadata(
        input.anthropic_metadata_user_id.as_deref(),
        input.resolved.provider_kind,
        provider_options.clone(),
    );
    let request_provider_options = with_native_generate_output_format(
        provider_options_with_metadata,
        input.resolved,
        input.request.response_json_schema.is_some(),
    );
    let common = common_options(&input, provider_options.as_ref())?;
    let mut options = AiSdkGenerateTextOptions::new(input.resolved.model.clone(), common.messages);
    options.tools = common.tools;
    options.tool_choice = common.tool_choice;
    options.settings = common.settings;
    options.output = input
        .request
        .response_json_schema
        .as_ref()
        .map(|schema| Output::object(json!(schema)));
    options.provider_options = request_provider_options;
    if let Some(cancel) = &input.request.cancel {
        options.abort = cancel.clone();
    }
    options.headers = Some(common.headers);
    // ZCode owns system-message construction in core/context; the AI SDK must not print its
    // generic system-message warning to process stderr.
    options.allow_system_in_messages = Some(true);
    options.max_retries = Some(0.0);
    if input.include_model_io {
        options.include = Include {
            request_body: Some(true),
            response_body: Some(true),
        };
    }
    Ok(options)
}

/// `createStreamTextOptions`.
pub fn create_stream_text_options(
    input: CreateTextOptionsInput<'_>,
) -> AdapterResult<AiSdkStreamTextOptions> {
    let provider_options = merge_provider_options(
        input.resolved.provider_options.as_ref(),
        input.request.provider_options.as_ref(),
    );
    let request_provider_options = merge_anthropic_request_metadata(
        input.anthropic_metadata_user_id.as_deref(),
        input.resolved.provider_kind,
        provider_options.clone(),
    );
    let common = common_options(&input, provider_options.as_ref())?;
    let mut options = AiSdkStreamTextOptions::new(input.resolved.model.clone(), common.messages);
    options.tools = common.tools;
    options.tool_choice = common.tool_choice;
    options.settings = common.settings;
    options.provider_options = request_provider_options;
    if let Some(cancel) = &input.request.cancel {
        options.abort = cancel.clone();
    }
    options.headers = Some(common.headers);
    // ZCode owns system-message construction in core/context.
    options.allow_system_in_messages = Some(true);
    options.max_retries = Some(0.0);
    // The AI SDK swallows metadata events such as Anthropic message_start; compaction must see
    // raw events in the adapter to end the SSE retry exactly. Raw chunks never reach core or UI.
    options.include_raw_chunks = input.request.preserve_provider_stream_boundaries == Some(true);
    // zcode-plan business codes may be only in the streamed response's tail body; the response
    // body is kept for error classification.
    if let Some(include) =
        create_stream_experimental_include(input.include_model_io, input.resolved)
    {
        options.include = include;
    }
    Ok(options)
}

fn create_stream_experimental_include(
    include_model_io: bool,
    resolved: &ResolvedAiSdkModel,
) -> Option<Include> {
    if include_model_io {
        return Some(Include {
            request_body: Some(true),
            response_body: Some(true),
        });
    }
    should_include_stream_response_body(resolved).then_some(Include {
        request_body: None,
        response_body: Some(true),
    })
}

fn to_ai_sdk_tool_choice(tool_choice: Option<&ModelToolChoice>) -> Option<ToolChoice> {
    Some(match tool_choice? {
        ModelToolChoice::Mode(ModelToolChoiceMode::Auto) => ToolChoice::Auto,
        ModelToolChoice::Mode(ModelToolChoiceMode::None) => ToolChoice::None,
        ModelToolChoice::Mode(ModelToolChoiceMode::Required) => ToolChoice::Required,
        ModelToolChoice::Tool { tool_name, .. } => ToolChoice::Tool {
            tool_name: tool_name.clone(),
        },
    })
}

fn merge_provider_options(
    base: Option<&Map<String, Value>>,
    override_: Option<&Map<String, Value>>,
) -> Option<Map<String, Value>> {
    if base.is_none() && override_.is_none() {
        return None;
    }
    let mut merged = base.cloned().unwrap_or_default();
    for (key, value) in override_.into_iter().flatten() {
        merged.insert(key.clone(), value.clone());
    }
    Some(merged)
}

fn with_native_generate_output_format(
    provider_options: Option<Map<String, Value>>,
    resolved: &ResolvedAiSdkModel,
    has_response_json_schema: bool,
) -> Option<Map<String, Value>> {
    if !has_response_json_schema || resolved.provider_kind != AiSdkProviderKind::Anthropic {
        return provider_options;
    }
    let mut anthropic_options = provider_options
        .as_ref()
        .and_then(|options| as_plain_record(options.get("anthropic")))
        .unwrap_or_default();
    // The real model id of a lite role may be missing from the AI SDK's static capability
    // table; an explicit schema must still produce the target output_config instead of falling
    // back to a JSON tool.
    anthropic_options.insert("structuredOutputMode".into(), json!("outputFormat"));
    let mut merged = provider_options.unwrap_or_default();
    merged.insert("anthropic".into(), Value::Object(anthropic_options));
    Some(merged)
}

fn merge_anthropic_request_metadata(
    metadata_user_id: Option<&str>,
    provider_kind: AiSdkProviderKind,
    provider_options: Option<Map<String, Value>>,
) -> Option<Map<String, Value>> {
    let Some(user_id) = metadata_user_id.filter(|_| provider_kind == AiSdkProviderKind::Anthropic)
    else {
        return provider_options;
    };
    let mut anthropic_options = provider_options
        .as_ref()
        .and_then(|options| as_plain_record(options.get("anthropic")))
        .unwrap_or_default();
    let mut metadata = as_plain_record(anthropic_options.get("metadata")).unwrap_or_default();
    metadata.insert("userId".into(), json!(user_id));
    anthropic_options.insert("metadata".into(), Value::Object(metadata));
    let mut merged = provider_options.unwrap_or_default();
    merged.insert("anthropic".into(), Value::Object(anthropic_options));
    Some(merged)
}

fn as_plain_record(value: Option<&Value>) -> Option<Map<String, Value>> {
    value.and_then(Value::as_object).cloned()
}

fn resolve_provider_api_format(provider_options: Option<&Map<String, Value>>) -> Option<String> {
    provider_options?
        .get("apiFormat")
        .and_then(Value::as_str)
        .map(str::to_string)
}
