//! Port of `apps/zcode-cli/packages/core/src/runtime/methods/sample-model.ts` (125 lines):
//! `sampleModel`, the independent model call of an MCP App (`sampling/createMessage`).
//!
//! Differences: `runWithModelInvocationContext` is the explicit invocation argument of
//! `Model::generate_text` (deps.rs C1). The original's `try/catch/finally` is one call of the
//! inner request followed by `record_model_usage_fact` on every outcome. The trait files declare
//! no `sampleModel`; the parameters follow PORTING section 3 (`SampleModelInput`,
//! `SampleModelOptions`).
//!
//! The usage fact takes the runtime's `RuntimeModelTextResult`: the model's `ModelTextResult`
//! is copied field for field into it (the original passes the same object). A rejected model
//! call is the `ModelProtocolError` rethrown with its name, message, code and context.

use std::sync::{Arc, Mutex};

use serde_json::{Map, Value, json};
use zc_contracts::events::session_events::SessionEvent;
use zc_contracts::model::index::{
    ModelImageContentBlock, ModelInputMessage, ModelMessageContent, ModelMessageContentBlock,
    ModelMessageRole, ModelRequestSessionType, ModelTextContentBlock,
};
use zc_contracts::model::invocation_context::ModelInvocationContext;
use zc_contracts::model::model::{ModelOptions, ModelRequest, ModelResult};
use zc_contracts::telemetry::index::{ModelApiCallObservation, ModelApiOperation};
use zc_contracts::tracing::tracer::{CreateChildTraceContextOptions, TraceContext};
use zc_rt::{CancelToken, Clock, SystemClock};
use zc_shared::mcp_apps::sampling::{
    McpAppsSamplingBlock, McpAppsSamplingContent, McpAppsSamplingParams, McpAppsSamplingResult,
    McpAppsSamplingRole, mcp_apps_sampling_params_schema, mcp_apps_sampling_result_schema,
};

use crate::runtime::agent_runtime::AgentRuntime;
use crate::runtime::deps::{create_child_trace_context, trace_context_to_log_context};
use crate::runtime::internal_turn_methods::CreateModelStatusSinkOptions;
use crate::runtime::methods::config::on_runtime::get_session_model_selection;
use crate::runtime::methods::context::extract_tool_calls_from_result;
use crate::runtime::methods::events::ensure_session_persisted;
use crate::runtime::methods::model_runtime_headers::{
    CreateRefreshRuntimeHeadersInput, create_refresh_runtime_headers_before_model_attempt,
};
use crate::runtime::methods::model_status::create_model_status_sink;
use crate::runtime::methods::runtime_model::{CreateRuntimeModelInput, create_runtime_model};
use crate::runtime::methods::usage_observability::{
    ModelUsageFactStatus, RecordModelUsageFactInput, record_model_usage_fact,
};
use crate::runtime::types::{RuntimeError, RuntimeModelTextResult};

/// `SampleModelInput`.
pub struct SampleModelInput {
    /// `request`.
    pub request: Value,
    /// `source`.
    pub source: SampleModelSource,
}

/// `SampleModelInput.source`.
pub struct SampleModelSource {
    /// `pluginId`.
    pub plugin_id: String,
    /// `serverName`.
    pub server_name: String,
    /// `appIdentity`.
    pub app_identity: String,
}

/// The `options` parameter of `sampleModel`.
pub struct SampleModelOptions {
    /// `abortSignal`.
    pub abort_signal: CancelToken,
    /// `traceContext`.
    pub trace_context: Option<TraceContext>,
}

const QUERY_SOURCE: &str = "mcp_app_sampling";

fn plain_error(message: &str) -> RuntimeError {
    RuntimeError::new(message)
}

/// A `{ role, content }` literal of the original (every other field absent).
fn plain_message(role: ModelMessageRole, content: ModelMessageContent) -> ModelInputMessage {
    ModelInputMessage {
        role,
        content,
        cache_control: None,
        tool_calls: None,
        tool_call_id: None,
        tool_name: None,
        is_error: None,
        provider_id: None,
        model_id: None,
    }
}

/// The model's result as the usage fact reads it (the original passes the same object).
fn usage_result(result: &ModelResult) -> RuntimeModelTextResult {
    RuntimeModelTextResult {
        context_usage_breakdown: None,
        finish_reason: result.finish_reason.clone(),
        provider_metadata: result.provider_metadata.clone(),
        reasoning: result.reasoning.clone(),
        text: result.text.clone(),
        tool_calls: result.tool_calls.clone(),
        usage: result.usage,
    }
}

/// `sampleModel(input, options)`: an independent model call that keeps the task's
/// factory, admission and authentication; it creates no turn and writes no session message
/// or event.
pub fn sample_model(
    runtime: &AgentRuntime,
    input: SampleModelInput,
    options: SampleModelOptions,
) -> Result<McpAppsSamplingResult, RuntimeError> {
    let parsed = mcp_apps_sampling_params_schema()
        .parse(&input.request)
        .map_err(|error| plain_error(&error.to_string()))?;
    let params: McpAppsSamplingParams =
        zc_schema::typed::from_value(parsed).map_err(|error| plain_error(&error.to_string()))?;
    let signal = &options.abort_signal;
    signal.check()?;
    // The task's model is fixed before the first await; the page's hints can neither pick
    // another account nor change a call in flight.
    let model = create_runtime_model(
        runtime,
        CreateRuntimeModelInput {
            selection: get_session_model_selection(runtime),
            request_dependencies: None,
            scope: None,
            retry_budget: None,
        },
    )?;
    let input_format = model.properties().input_format;
    let mut messages: Vec<ModelInputMessage> = Vec::with_capacity(params.messages.len() + 1);
    for message in &params.messages {
        let content: &[McpAppsSamplingBlock] = match &message.content {
            McpAppsSamplingContent::Block(block) => std::slice::from_ref(block),
            McpAppsSamplingContent::Blocks(blocks) => blocks,
        };
        let mut blocks = Vec::with_capacity(content.len());
        for block in content {
            match block {
                McpAppsSamplingBlock::Text(block) => {
                    if !input_format.supports_text {
                        return Err(plain_error("Selected model does not support text input"));
                    }
                    blocks.push(ModelMessageContentBlock::Text(ModelTextContentBlock {
                        text: block.text.clone(),
                    }));
                }
                McpAppsSamplingBlock::Image(block) => {
                    if !input_format.supports_image {
                        return Err(plain_error("Selected model does not support image input"));
                    }
                    blocks.push(ModelMessageContentBlock::Image(ModelImageContentBlock {
                        media_type: block.mime_type.clone(),
                        data_url: format!("data:{};base64,{}", block.mime_type, block.data),
                        detail: None,
                        source: None,
                    }));
                }
            }
        }
        messages.push(plain_message(
            match message.role {
                McpAppsSamplingRole::User => ModelMessageRole::User,
                McpAppsSamplingRole::Assistant => ModelMessageRole::Assistant,
            },
            ModelMessageContent::Blocks(blocks),
        ));
    }
    if let Some(system_prompt) = &params.system_prompt {
        messages.insert(
            0,
            plain_message(
                ModelMessageRole::System,
                ModelMessageContent::Text(system_prompt.clone()),
            ),
        );
    }
    let parent = options
        .trace_context
        .clone()
        .unwrap_or_else(|| runtime.lock().root_trace_context.clone());
    let mut attributes = Map::new();
    attributes.insert("querySource".to_string(), json!(QUERY_SOURCE));
    attributes.insert("pluginId".to_string(), json!(input.source.plugin_id));
    attributes.insert("serverName".to_string(), json!(input.source.server_name));
    attributes.insert("appIdentity".to_string(), json!(input.source.app_identity));
    attributes.insert(
        "providerId".to_string(),
        json!(model.provider_id().to_string()),
    );
    attributes.insert("modelId".to_string(), json!(model.model_id().to_string()));
    let trace_context = create_child_trace_context(
        &parent,
        CreateChildTraceContextOptions {
            attributes: Some(attributes),
            ..CreateChildTraceContextOptions::default()
        },
    );
    // model_usage references the current task row; an empty task is accounted too, but the
    // App's prompt is never written as the main chat or the title.
    ensure_session_persisted(runtime, "MCP App sampling", &trace_context)?;
    signal.check()?;
    let events: Arc<Mutex<Vec<SessionEvent>>> = Arc::new(Mutex::new(Vec::new()));
    let started_at = SystemClock::new().wall_ms();
    let mut result: Option<ModelResult> = None;
    let outcome = (|| -> Result<McpAppsSamplingResult, RuntimeError> {
        let invocation = ModelInvocationContext {
            metadata: serde_json::to_value(trace_context_to_log_context(&trace_context))
                .ok()
                .and_then(|value| match value {
                    Value::Object(map) => Some(map),
                    _ => None,
                }),
            model_request_session_type: Some(ModelRequestSessionType::Other),
            model_call: Some(ModelApiCallObservation {
                operation: Some(ModelApiOperation::WorkspaceGenerateText),
                ..ModelApiCallObservation::default()
            }),
            status_sink: Some(create_model_status_sink(
                runtime,
                &trace_context,
                &events,
                Some(CreateModelStatusSinkOptions {
                    persist: Some(false),
                    on_status: None,
                    stream_recovery: None,
                }),
            )),
            trace_context: Some(trace_context.clone()),
            refresh_runtime_headers_before_attempt:
                create_refresh_runtime_headers_before_model_attempt(
                    runtime,
                    CreateRefreshRuntimeHeadersInput {
                        abort_signal: Some(signal.clone()),
                        model: model.as_ref(),
                        trace_context: trace_context.clone(),
                    },
                ),
            ..ModelInvocationContext::default()
        };
        let max_output_tokens = params
            .max_tokens
            .min(model.option_specs().max_output_tokens.max);
        let request = ModelRequest {
            tool_search_enabled: None,
            messages: messages.clone(),
            tools: None,
            response_json_schema: None,
            options: Some(ModelOptions {
                max_output_tokens: Some(max_output_tokens as i64),
                ..ModelOptions::default()
            }),
            cancel: Some(signal.clone()),
        };
        let generated = model
            .generate_text(&request, &invocation)
            .map_err(RuntimeError::from)?;
        result = Some(generated.clone());
        signal.check()?;
        let finish_reason = generated.finish_reason.as_str();
        let result_value = serde_json::to_value(&generated).unwrap_or(Value::Null);
        if finish_reason.is_empty()
            || finish_reason == "error"
            || finish_reason == "unknown"
            || finish_reason == "tool-calls"
            || !extract_tool_calls_from_result(runtime, &result_value).is_empty()
        {
            return Err(plain_error(
                "Sampling did not produce a supported completion",
            ));
        }
        let stop_reason = match finish_reason {
            "length" => "maxTokens",
            "stop" => "endTurn",
            other => other,
        };
        let value = mcp_apps_sampling_result_schema()
            .parse(&json!({
                "role": "assistant",
                "model": model.model_id().to_string(),
                "content": { "type": "text", "text": generated.text },
                "stopReason": stop_reason,
            }))
            .map_err(|error| plain_error(&error.to_string()))?;
        zc_schema::typed::from_value(value).map_err(|error| plain_error(&error.to_string()))
    })();
    let status = if signal.is_cancelled() {
        ModelUsageFactStatus::Cancelled
    } else if outcome.is_err() {
        ModelUsageFactStatus::Error
    } else {
        ModelUsageFactStatus::Completed
    };
    let events = events
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
        .clone();
    record_model_usage_fact(
        runtime,
        RecordModelUsageFactInput {
            assistant_message_id: None,
            attempt_index: None,
            error: outcome.as_ref().err().cloned(),
            events: &events,
            model: Arc::clone(&model),
            network_event_start_index: 0,
            parent_user_message_id: None,
            query_source: QUERY_SOURCE.to_string(),
            result: result.as_ref().map(usage_result),
            started_at,
            status,
            tool_call_count: None,
            trace_context: trace_context.clone(),
        },
    )?;
    outcome
}
