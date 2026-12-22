//! Port of `apps/zcode-cli/packages/core/src/runtime/methods/workspace-generate-text.ts` (275 lines).
//!
//! Not ported: the operation telemetry of `generateWorkspaceText` (`this.agentTelemetry.detached`
//! with its `setResultType` / `finishCompleted` / `finishCancelled` / `finishFailed` calls):
//! docs/PORTING.md section 7, no telemetry. The function runs the implementation directly and
//! returns or throws the same value.
//!
//! `AbortSignal.timeout(ms)` is a child-free `CancelToken::with_deadline` whose timer lives to the
//! end of the call. `runWithModelInvocationContext(context, fn)` is the `ModelInvocationContext`
//! argument of the model call.

use std::sync::{Arc, Mutex};
use std::time::Duration;

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};
use zc_contracts::events::session_events::{SessionEvent, SessionEventType};
use zc_contracts::model::index::{
    ModelInputMessage, ModelMessageContent, ModelMessageRole, ModelStreamEvent, ModelToolCall,
    ModelToolContract, ModelUsage,
};
use zc_contracts::model::invocation_context::ModelInvocationContext;
use zc_contracts::model::model::{Model, ModelOptions, ModelRequest};
use zc_contracts::telemetry::index::{
    ModelApiCallObservation, ModelApiOperation, ModelReasoningCallHint,
};
use zc_contracts::tracing::tracer::{CreateChildTraceContextOptions, TraceContext};
use zc_json::number::is_js_whitespace;
use zc_rt::{CancelToken, Clock, SystemClock};
use zc_shared::model_selection::ModelSelection;

use crate::model::auxiliary_model_options::auxiliary_model_options;
use crate::runtime::agent_runtime::AgentRuntime;
use crate::runtime::deps::{create_child_trace_context, trace_context_to_log_context};
use crate::runtime::helpers::model_errors::normalize_stream_error;
use crate::runtime::internal_turn_methods::CreateModelStatusSinkOptions;
use crate::runtime::methods::context::extract_tool_calls_from_result;
use crate::runtime::methods::events::{append_event, create_event};
use crate::runtime::methods::model_runtime_headers::{
    CreateRefreshRuntimeHeadersInput, create_refresh_runtime_headers_before_model_attempt,
};
use crate::runtime::methods::model_status::create_model_status_sink;
use crate::runtime::methods::runtime_model::{
    CreateRuntimeModelInput, RuntimeModelScope, create_runtime_model,
};
use crate::runtime::methods::usage_observability::{
    ModelUsageFactStatus, RecordModelUsageFactInput, record_model_usage_fact,
};
use crate::runtime::types::{RuntimeError, RuntimeModelTextResult};

const WORKSPACE_GENERATE_TEXT_TIMEOUT_MS: u64 = 60_000;
const CONNECTIVITY_PROBE_MAX_OUTPUT_TOKENS: i64 = 1;
const CONNECTIVITY_PROBE_SYSTEM: &str = "You are ZCode connectivity probe.";
const CONNECTIVITY_PROBE_USER: &str = "hi";
const GIT_COMMIT_MESSAGE_QUERY_SOURCE: &str = "git_commit_message";

/// `WorkspaceGenerateTextInput`.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkspaceGenerateTextInput {
    /// `selection`.
    pub selection: ModelSelection,
    /// `prompt?`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub prompt: Option<String>,
    /// `messages?`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub messages: Option<Vec<ModelInputMessage>>,
    /// `tools?`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tools: Option<Vec<ModelToolContract>>,
    /// `querySource`.
    pub query_source: String,
    /// `maxOutputTokens?`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_output_tokens: Option<i64>,
}

/// `WorkspaceGenerateTextResult`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkspaceGenerateTextResult {
    /// `text`.
    pub text: String,
    /// `selection`.
    pub selection: ModelSelection,
    /// `finishReason`.
    pub finish_reason: String,
    /// `usage?`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub usage: Option<ModelUsage>,
    /// `toolCalls?`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tool_calls: Option<Vec<ModelToolCall>>,
}

/// `ModelConnectivityTestInput`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ModelConnectivityTestInput {
    /// `selection`.
    pub selection: ModelSelection,
}

/// `options?: { abortSignal?, traceContext? }`.
#[derive(Debug, Clone, Default)]
pub struct WorkspaceModelCallOptions {
    /// `abortSignal?`.
    pub abort_signal: Option<CancelToken>,
    /// `traceContext?`.
    pub trace_context: Option<TraceContext>,
}

fn js_trim(text: &str) -> &str {
    text.trim_matches(is_js_whitespace)
}

fn plain_message(role: ModelMessageRole, text: &str) -> ModelInputMessage {
    ModelInputMessage {
        role,
        content: ModelMessageContent::Text(text.to_string()),
        cache_control: None,
        tool_calls: None,
        tool_call_id: None,
        tool_name: None,
        is_error: None,
        provider_id: None,
        model_id: None,
    }
}

fn log_metadata(trace_context: &TraceContext) -> Option<Map<String, Value>> {
    match serde_json::to_value(trace_context_to_log_context(trace_context)) {
        Ok(Value::Object(map)) => Some(map),
        _ => None,
    }
}

/// `options?.abortSignal ?? AbortSignal.timeout(60_000)`; the second value keeps the timer alive.
fn abort_signal_or_timeout<T>(
    provided: Option<CancelToken>,
    timer: impl FnOnce(CancelToken) -> (CancelToken, T),
) -> (CancelToken, Option<T>) {
    match provided {
        Some(signal) => (signal, None),
        None => {
            let (signal, scheduled) = timer(CancelToken::new());
            (signal, Some(scheduled))
        }
    }
}

/// `testModelConnectivity(input, options?)`.
pub fn test_model_connectivity(
    runtime: &AgentRuntime,
    input: ModelConnectivityTestInput,
    options: Option<WorkspaceModelCallOptions>,
) -> Result<(), RuntimeError> {
    let options = options.unwrap_or_default();
    let base_model = create_runtime_model(
        runtime,
        CreateRuntimeModelInput {
            selection: Some(input.selection),
            request_dependencies: None,
            scope: Some(RuntimeModelScope::Workspace),
            retry_budget: None,
        },
    )?;
    let model: Arc<dyn Model> = Arc::from(
        base_model.bind(Some(ModelOptions {
            reasoning_level: base_model
                .option_specs()
                .reasoning_level
                .values
                .first()
                .cloned(),
            max_output_tokens: Some(CONNECTIVITY_PROBE_MAX_OUTPUT_TOKENS),
        })),
    );
    let parent = match options.trace_context {
        Some(trace_context) => trace_context,
        None => runtime.lock().root_trace_context.clone(),
    };
    let mut attributes = Map::new();
    attributes.insert("providerId".into(), json!(model.provider_id().to_string()));
    attributes.insert("modelId".into(), json!(model.model_id().to_string()));
    attributes.insert(
        "querySource".into(),
        json!("provider_settings_connectivity"),
    );
    let trace_context = create_child_trace_context(
        &parent,
        CreateChildTraceContextOptions {
            attributes: Some(attributes),
            ..CreateChildTraceContextOptions::default()
        },
    );
    let (abort_signal, _timer) = abort_signal_or_timeout(options.abort_signal, |token| {
        token.with_deadline(
            &SystemClock::new(),
            Duration::from_millis(WORKSPACE_GENERATE_TEXT_TIMEOUT_MS),
        )
    });
    let request = ModelRequest {
        tool_search_enabled: None,
        messages: vec![
            plain_message(ModelMessageRole::System, CONNECTIVITY_PROBE_SYSTEM),
            plain_message(ModelMessageRole::User, CONNECTIVITY_PROBE_USER),
        ],
        tools: None,
        response_json_schema: None,
        options: None,
        cancel: Some(abort_signal.clone()),
    };
    let events: Arc<Mutex<Vec<SessionEvent>>> = Arc::new(Mutex::new(Vec::new()));
    let invocation = ModelInvocationContext {
        metadata: log_metadata(&trace_context),
        model_call: Some(ModelApiCallObservation {
            operation: Some(ModelApiOperation::WorkspaceGenerateText),
            ..ModelApiCallObservation::default()
        }),
        status_sink: Some(create_model_status_sink(
            runtime,
            &trace_context,
            &events,
            None::<CreateModelStatusSinkOptions>,
        )),
        trace_context: Some(trace_context.clone()),
        refresh_runtime_headers_before_attempt: create_refresh_runtime_headers_before_model_attempt(
            runtime,
            CreateRefreshRuntimeHeadersInput {
                abort_signal: Some(abort_signal.clone()),
                model: model.as_ref(),
                trace_context: trace_context.clone(),
            },
        ),
        ..ModelInvocationContext::default()
    };
    let mut finished = false;
    let mut stream = model
        .stream_text(&request, &invocation)
        .map_err(RuntimeError::from)?;
    while let Some(event) = stream.next(&abort_signal).map_err(RuntimeError::from)? {
        match event {
            ModelStreamEvent::Error { error } => return Err(normalize_stream_error(&error)),
            ModelStreamEvent::Finish { .. } => finished = true,
            _ => {}
        }
    }
    if !finished {
        return Err(RuntimeError::new(
            "\u{6a21}\u{578b}\u{8fde}\u{901a}\u{6027}\u{6d4b}\u{8bd5}\u{6d41}\u{5728} finish \u{4e8b}\u{4ef6}\u{524d}\u{7ed3}\u{675f}",
        ));
    }
    Ok(())
}

/// `generateWorkspaceText(input, options?)` (the operation telemetry is not ported; see the
/// file comment).
pub fn generate_workspace_text(
    runtime: &AgentRuntime,
    input: WorkspaceGenerateTextInput,
    options: Option<WorkspaceModelCallOptions>,
) -> Result<WorkspaceGenerateTextResult, RuntimeError> {
    assert_workspace_model_input(&input)?;
    generate_workspace_text_impl(runtime, input, options.unwrap_or_default())
}

fn generate_workspace_text_impl(
    runtime: &AgentRuntime,
    input: WorkspaceGenerateTextInput,
    options: WorkspaceModelCallOptions,
) -> Result<WorkspaceGenerateTextResult, RuntimeError> {
    assert_workspace_model_input(&input)?;
    let requested_selection = input.selection.clone();
    let query_source = match js_trim(&input.query_source) {
        "" => "workspace_generate_text".to_string(),
        trimmed => trimmed.to_string(),
    };
    let is_git_commit_message = query_source == GIT_COMMIT_MESSAGE_QUERY_SOURCE;
    let base_model = create_runtime_model(
        runtime,
        CreateRuntimeModelInput {
            selection: Some(requested_selection.clone()),
            request_dependencies: None,
            scope: Some(RuntimeModelScope::Workspace),
            retry_budget: None,
        },
    )?;
    let model: Arc<dyn Model> = if is_git_commit_message {
        Arc::from(base_model.bind(Some(auxiliary_model_options(base_model.as_ref()))))
    } else {
        base_model
    };
    let base_trace_context = match options.trace_context {
        Some(trace_context) => trace_context,
        None => runtime.lock().root_trace_context.clone(),
    };
    let mut attributes = Map::new();
    attributes.insert(
        "model".into(),
        json!(format!("{}/{}", model.provider_id(), model.model_id())),
    );
    attributes.insert("querySource".into(), json!(query_source));
    let model_trace_context = create_child_trace_context(
        &base_trace_context,
        CreateChildTraceContextOptions {
            attributes: Some(attributes),
            ..CreateChildTraceContextOptions::default()
        },
    );

    let events: Arc<Mutex<Vec<SessionEvent>>> = Arc::new(Mutex::new(Vec::new()));
    let messages: Vec<ModelInputMessage> = match &input.messages {
        Some(messages) => messages.clone(),
        None => vec![plain_message(
            ModelMessageRole::User,
            js_trim(input.prompt.as_deref().unwrap_or_default()),
        )],
    };
    let tools = input.tools.clone().unwrap_or_default();
    let model_request_event = create_event(
        runtime,
        SessionEventType::ModelRequest,
        json!({
            "messages": messages,
            "providerId": model.provider_id().to_string(),
            "modelId": model.model_id().to_string(),
            "querySource": query_source,
            "toolCount": tools.len(),
        }),
        &model_trace_context,
    );
    append_event(runtime, model_request_event.clone(), &model_trace_context)?;
    let network_event_start_index = {
        let mut events = events
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        events.push(model_request_event);
        events.len()
    };

    let model_started_at = SystemClock::new().wall_ms();
    let (abort_signal, _timer) = abort_signal_or_timeout(options.abort_signal, |token| {
        token.with_deadline(
            &SystemClock::new(),
            Duration::from_millis(WORKSPACE_GENERATE_TEXT_TIMEOUT_MS),
        )
    });
    let request_max_output_tokens = if is_git_commit_message {
        None
    } else {
        input.max_output_tokens
    };
    let model_request = ModelRequest {
        tool_search_enabled: None,
        messages,
        tools: Some(tools),
        response_json_schema: None,
        options: request_max_output_tokens.map(|max_output_tokens| ModelOptions {
            max_output_tokens: Some(max_output_tokens),
            ..ModelOptions::default()
        }),
        cancel: Some(abort_signal.clone()),
    };
    let reasoning = match (&model.options().reasoning_level, is_git_commit_message) {
        (Some(level), true) if !level.is_empty() => Some(ModelReasoningCallHint {
            requested_level: Some(level.clone()),
            ..ModelReasoningCallHint::default()
        }),
        _ => None,
    };
    let invocation = ModelInvocationContext {
        metadata: log_metadata(&model_trace_context),
        model_call: Some(ModelApiCallObservation {
            operation: Some(if is_git_commit_message {
                ModelApiOperation::GitCommitMessage
            } else {
                ModelApiOperation::WorkspaceGenerateText
            }),
            reasoning,
            ..ModelApiCallObservation::default()
        }),
        status_sink: Some(create_model_status_sink(
            runtime,
            &model_trace_context,
            &events,
            None::<CreateModelStatusSinkOptions>,
        )),
        trace_context: Some(model_trace_context.clone()),
        refresh_runtime_headers_before_attempt: create_refresh_runtime_headers_before_model_attempt(
            runtime,
            CreateRefreshRuntimeHeadersInput {
                abort_signal: Some(abort_signal.clone()),
                model: model.as_ref(),
                trace_context: model_trace_context.clone(),
            },
        ),
        ..ModelInvocationContext::default()
    };

    let result = match model
        .generate_text(&model_request, &invocation)
        .map_err(RuntimeError::from)
    {
        Ok(result) => result,
        Err(error) => {
            let snapshot = events
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner())
                .clone();
            record_model_usage_fact(
                runtime,
                RecordModelUsageFactInput {
                    assistant_message_id: None,
                    attempt_index: None,
                    error: Some(error.clone()),
                    events: &snapshot,
                    model: Arc::clone(&model),
                    network_event_start_index,
                    parent_user_message_id: None,
                    query_source: query_source.clone(),
                    result: None,
                    started_at: model_started_at,
                    status: ModelUsageFactStatus::Error,
                    tool_call_count: None,
                    trace_context: model_trace_context.clone(),
                },
            )?;
            return Err(error);
        }
    };

    let tool_calls = extract_tool_calls_from_result(
        runtime,
        &serde_json::to_value(&result).unwrap_or(Value::Null),
    );
    let model_complete_event = create_event(
        runtime,
        SessionEventType::ModelComplete,
        json!({
            "content": result.text,
            "querySource": query_source,
            "stopReason": result.finish_reason,
            "toolCallCount": tool_calls.len(),
            "usage": result.usage,
        }),
        &model_trace_context,
    );
    append_event(runtime, model_complete_event.clone(), &model_trace_context)?;
    let snapshot = {
        let mut events = events
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        events.push(model_complete_event);
        events.clone()
    };
    record_model_usage_fact(
        runtime,
        RecordModelUsageFactInput {
            assistant_message_id: None,
            attempt_index: None,
            error: None,
            events: &snapshot,
            model: Arc::clone(&model),
            network_event_start_index,
            parent_user_message_id: None,
            query_source: query_source.clone(),
            result: Some(RuntimeModelTextResult {
                context_usage_breakdown: None,
                finish_reason: result.finish_reason.clone(),
                provider_metadata: result.provider_metadata.clone(),
                reasoning: result.reasoning.clone(),
                text: result.text.clone(),
                tool_calls: result.tool_calls.clone(),
                usage: result.usage,
            }),
            started_at: model_started_at,
            status: ModelUsageFactStatus::Completed,
            tool_call_count: Some(tool_calls.len() as i64),
            trace_context: model_trace_context.clone(),
        },
    )?;

    Ok(WorkspaceGenerateTextResult {
        text: result.text,
        selection: ModelSelection {
            provider_id: requested_selection.provider_id,
            model_id: requested_selection.model_id,
            options: requested_selection.options,
        },
        finish_reason: result.finish_reason,
        usage: Some(result.usage),
        tool_calls: if tool_calls.is_empty() {
            None
        } else {
            Some(tool_calls)
        },
    })
}

fn assert_workspace_model_input(input: &WorkspaceGenerateTextInput) -> Result<(), RuntimeError> {
    if input
        .messages
        .as_ref()
        .is_some_and(|messages| !messages.is_empty())
    {
        return Ok(());
    }
    if input
        .prompt
        .as_deref()
        .is_some_and(|prompt| !js_trim(prompt).is_empty())
    {
        return Ok(());
    }
    Err(RuntimeError::new(
        "\u{6a21}\u{578b}\u{6587}\u{672c}\u{751f}\u{6210} prompt \u{6216} messages \u{4e0d}\u{80fd}\u{4e3a}\u{7a7a}",
    ))
}

/// Values pinned by `lanes/t5/untested_files_probe.ts` (2026-12-21, rows
/// `workspace_generate_text.*`).
#[cfg(test)]
mod tests {
    use super::*;
    use crate::runtime::agent_runtime::test_support::test_runtime;
    use crate::runtime::types::AgentRuntimeConfig;

    const EMPTY_INPUT_ERROR: &str = "\u{6a21}\u{578b}\u{6587}\u{672c}\u{751f}\u{6210} prompt \u{6216} messages \u{4e0d}\u{80fd}\u{4e3a}\u{7a7a}";

    fn input(
        prompt: Option<&str>,
        messages: Option<Vec<ModelInputMessage>>,
    ) -> WorkspaceGenerateTextInput {
        WorkspaceGenerateTextInput {
            selection: ModelSelection {
                provider_id: "test".to_string(),
                model_id: "m".to_string(),
                options: None,
            },
            prompt: prompt.map(str::to_string),
            messages,
            tools: None,
            query_source: String::new(),
            max_output_tokens: None,
        }
    }

    #[test]
    fn a_blank_prompt_or_empty_messages_is_refused_before_any_model() {
        let runtime = test_runtime(AgentRuntimeConfig::default());
        for input in [input(Some("  \n"), None), input(None, Some(Vec::new()))] {
            let error = generate_workspace_text(&runtime, input, None).unwrap_err();
            assert_eq!(error.message(), EMPTY_INPUT_ERROR);
        }
    }
}
