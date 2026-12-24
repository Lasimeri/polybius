//! Port of `apps/zcode-cli/packages/adapters/src/model/runner-debug.ts` (905 lines): the model IO
//! debug record of each attempt, one JSONL file per session, with rotation, size limits and
//! message-history compaction.
//!
//! Differences from the TypeScript:
//! - The record is written only under the directory the caller passes (`debugDir`). The
//!   original falls back to `~/.zcodium/cli/debug` or `~/.zcodium/cli/rollout` when none is
//!   given; that fallback is not ported (no file under the home directory is written by the
//!   adapter): without a directory nothing is written.
//! - `serializeError` keeps the record's `name` and `message`; a JavaScript `stack` has no
//!   Rust form and is left out.
//! - `buildFallbackRequestBodyFromOptions` leaves `tools` out: the AI SDK tool objects are
//!   JavaScript objects with schema getters whose JSON form has no Rust counterpart.
//! - The stream aggregates are read from the SDK stream's settled outcome; a pending or
//!   rejected value is `undefined` at once (the original waits up to 1 s on the failure path
//!   for promises that may never settle; the Rust outcome is known when the stream ended).
//! - `Date.now()` is the caller's clock.

use std::collections::{BTreeSet, HashMap};
use std::fs::OpenOptions;
use std::io::Write as _;
use std::path::Path;
use std::sync::{Mutex, OnceLock};

use serde_json::{Map, Value, json};
use zc_aisdk::generate_text::{GenerateTextResult, Include};
use zc_aisdk::prompt::{CallSettings, ModelMessage};
use zc_aisdk::stream_text::Settled;
use zc_aisdk::types::{HeaderList, ToolChoice};
use zc_contracts::model::index::ModelToolCall;
use zc_rt::{CancelToken, Clock};
use zc_shared::runtime_env::{ZCODE_RUNTIME_ENV_KEY, ZCodeRuntimeEnv, normalize_zcode_runtime_env};

use super::anthropic_request_metadata::redact_anthropic_request_metadata;
use super::model_execution::EnvRecord;
use super::runner_debug_redaction::sanitize_model_io_debug_record;
use super::runner_normalization::{
    normalize_reasoning, normalize_sources, normalize_tool_results, normalize_usage,
};
use super::runner_record::string_metadata;
use super::runner_runtime::{
    AiSdkGenerateTextOptions, AiSdkGenerateTextResult, AiSdkModelTextRequest,
    AiSdkStreamTextOptions, AiSdkStreamTextResult, ResolvedAiSdkModel,
};

/// The most model IO session files kept in the production rollout directory; the oldest go.
const MAX_ROLLOUT_FILES: usize = 3;
/// The hard size limit of one production session file: diagnostics must not grow without
/// bound and disturb the agent.
const MAX_ROLLOUT_SESSION_BYTES: u64 = 64 * 1024 * 1024;
/// Development keeps more context but still bounds one debug file.
const MAX_DEBUG_SESSION_BYTES: u64 = 256 * 1024 * 1024;
/// A baseline written after a cache miss or a size reset keeps only the recent context.
const MAX_ROLLOUT_BASELINE_MESSAGES: usize = 64;
const MAX_DEBUG_BASELINE_MESSAGES: usize = 256;
const FINGERPRINT_STRING_LIMIT: i64 = 512;

#[derive(Debug, Clone)]
struct ModelIOCollectionState {
    count: usize,
    first_fingerprint: String,
    last_fingerprint: String,
    sample_fingerprints: Vec<String>,
}

#[derive(Debug, Clone, Default)]
struct ModelIORequestCompactionState {
    body_messages: Option<ModelIOCollectionState>,
    messages: Option<ModelIOCollectionState>,
    sdk_messages: Option<ModelIOCollectionState>,
}

#[derive(Debug, Clone, Default)]
struct ModelIOCompactionState {
    request: Option<ModelIORequestCompactionState>,
}

fn model_io_compaction_states() -> &'static Mutex<HashMap<String, ModelIOCompactionState>> {
    static STATES: OnceLock<Mutex<HashMap<String, ModelIOCompactionState>>> = OnceLock::new();
    STATES.get_or_init(|| Mutex::new(HashMap::new()))
}

fn compaction_state_get(file_path: &str) -> Option<ModelIOCompactionState> {
    model_io_compaction_states()
        .lock()
        .unwrap_or_else(|p| p.into_inner())
        .get(file_path)
        .cloned()
}

fn compaction_state_set(file_path: &str, state: ModelIOCompactionState) {
    model_io_compaction_states()
        .lock()
        .unwrap_or_else(|p| p.into_inner())
        .insert(file_path.to_string(), state);
}

fn compaction_state_delete(file_path: &str) {
    model_io_compaction_states()
        .lock()
        .unwrap_or_else(|p| p.into_inner())
        .remove(file_path);
}

/// `shouldRecordModelIO`: development and production both record (debug and rollout
/// directories); only the test environment (`ZCODE_RUNTIME_ENV=test`) writes nothing, so unit
/// tests have no disk side effects. Unset counts as production.
pub fn should_record_model_io(env: &EnvRecord) -> bool {
    normalize_runtime_env(env) != Some(ZCodeRuntimeEnv::Test)
}

/// `isDevelopmentModelIOEnv`: whether the environment is development (it chooses the debug
/// rather than the rollout directory).
pub fn is_development_model_io_env(env: &EnvRecord) -> bool {
    normalize_runtime_env(env) == Some(ZCodeRuntimeEnv::Development)
}

/// The input of [`record_generate_text_debug`].
pub struct RecordGenerateTextDebugInput<'a> {
    /// `attempt`.
    pub attempt: i64,
    /// `debugDir`.
    pub debug_dir: Option<&'a str>,
    /// `error` (the thrown record).
    pub error: Option<&'a Value>,
    /// `isDev`.
    pub is_dev: bool,
    /// `modelIoFullRetentionEnabled`.
    pub model_io_full_retention_enabled: bool,
    /// `normalizedToolCalls`.
    pub normalized_tool_calls: Option<&'a [ModelToolCall]>,
    /// `options`.
    pub options: &'a AiSdkGenerateTextOptions,
    /// `recordModelIO`.
    pub record_model_io: bool,
    /// `request`.
    pub request: &'a AiSdkModelTextRequest,
    /// `requestId`.
    pub request_id: &'a str,
    /// `resolved`.
    pub resolved: &'a ResolvedAiSdkModel,
    /// `result`.
    pub result: Option<&'a AiSdkGenerateTextResult>,
    /// `startedAt` (wall milliseconds).
    pub started_at: i64,
    /// The clock (`Date.now()`).
    pub clock: &'a dyn Clock,
}

/// `recordGenerateTextDebug`.
pub fn record_generate_text_debug(input: RecordGenerateTextDebugInput<'_>) {
    if !input.record_model_io {
        return;
    }
    let completed_at = input.clock.wall_ms();
    let step = input.result.map(GenerateTextResult::final_step);
    let request_body = raw_request_body(input.resolved)
        .or_else(|| step.and_then(|s| s.request.body.clone()))
        .or_else(|| {
            input.error.map(|_| {
                build_fallback_request_body_from_options(FallbackOptions {
                    include: &input.options.include,
                    messages: input.options.messages.as_deref(),
                    provider_options: input.options.provider_options.as_ref(),
                    settings: &input.options.settings,
                    tool_choice: input.options.tool_choice.as_ref(),
                    model_id: &input.resolved.model_id.to_string(),
                    stream: false,
                })
            })
        });
    let response = match (input.result, step) {
        (Some(result), Some(step)) => {
            let reasoning: Vec<Value> = step.reasoning().iter().map(|p| p.to_json()).collect();
            let mut response = Map::new();
            put(&mut response, "body", step.response.body.clone());
            response.insert(
                "finishReason".into(),
                json!(result.finish_reason().as_str()),
            );
            put(
                &mut response,
                "headers",
                step.response
                    .headers
                    .as_ref()
                    .map(|h| header_pairs_value(h)),
            );
            response.insert("modelId".into(), json!(step.response.model_id));
            put(
                &mut response,
                "providerMetadata",
                step.provider_metadata.clone().map(Value::Object),
            );
            // The result already had reasoning, but model IO used to record only the text, so
            // call traces never got response.reasoningText and never showed the thinking.
            put(
                &mut response,
                "reasoningText",
                model_io_reasoning_text(Some(&reasoning)).map(Value::String),
            );
            response.insert("responseId".into(), json!(step.response.id));
            response.insert("text".into(), json!(result.text()));
            put(
                &mut response,
                "toolCalls",
                input.normalized_tool_calls.map(to_value),
            );
            put(
                &mut response,
                "toolResults",
                normalize_tool_results(result, input.normalized_tool_calls).map(|r| to_value(&r)),
            );
            put(
                &mut response,
                "sources",
                normalize_sources(result).map(|s| to_value(&s)),
            );
            response.insert(
                "usage".into(),
                to_value(&normalize_usage(Some(&result.total_usage))),
            );
            Some(response)
        }
        _ => None,
    };
    let record = build_record(RecordParts {
        completed_at,
        error: input.error,
        request_id: input.request_id,
        attempt: input.attempt,
        resolved: input.resolved,
        request_body,
        headers: input.options.headers.as_ref(),
        settings: &input.options.settings,
        request: input.request,
        sdk_messages: input.options.messages.as_deref(),
        response,
        started_at: input.started_at,
    });
    write_model_io_debug_record(
        record,
        input.debug_dir,
        input.is_dev,
        input.model_io_full_retention_enabled,
    );
}

/// The input of [`record_stream_text_debug`].
pub struct RecordStreamTextDebugInput<'a> {
    /// `attempt`.
    pub attempt: i64,
    /// `debugDir`.
    pub debug_dir: Option<&'a str>,
    /// `error` (the thrown record).
    pub error: Option<&'a Value>,
    /// `isDev`.
    pub is_dev: bool,
    /// `modelIoFullRetentionEnabled`.
    pub model_io_full_retention_enabled: bool,
    /// `normalizedToolCalls`.
    pub normalized_tool_calls: Option<&'a [ModelToolCall]>,
    /// `options`.
    pub options: &'a AiSdkStreamTextOptions,
    /// `recordModelIO`.
    pub record_model_io: bool,
    /// `request`.
    pub request: &'a AiSdkModelTextRequest,
    /// `requestId`.
    pub request_id: &'a str,
    /// `resolved`.
    pub resolved: &'a ResolvedAiSdkModel,
    /// `result`.
    pub result: Option<&'a AiSdkStreamTextResult>,
    /// `startedAt` (wall milliseconds).
    pub started_at: i64,
    /// The clock (`Date.now()`).
    pub clock: &'a dyn Clock,
}

/// `recordStreamTextDebug`: the model IO record of a streaming request.
///
/// Background (bug: the development desktop agent always streams, so model IO stayed empty):
/// writing model IO only in the non-streaming `runGenerateText` meant no `streamText` turn was
/// ever recorded. The stream's aggregates are read after the full stream; the tool calls reuse
/// the assembler's normalized snapshot. No failure may affect the model request path.
pub fn record_stream_text_debug(input: RecordStreamTextDebugInput<'_>) {
    if !input.record_model_io {
        return;
    }
    // On success the full aggregate is read; on failure only the request and response
    // metadata (a stream aborted midway never settles its aggregates).
    let aggregate = input.result.map(|result| {
        if input.error.is_some() {
            resolve_failed_stream_model_io_aggregate(result, input.request.cancel.as_ref())
        } else {
            resolve_stream_model_io_aggregate(result)
        }
    });
    let completed_at = input.clock.wall_ms();
    let request_body = raw_request_body(input.resolved)
        .or_else(|| aggregate.as_ref().and_then(|a| a.request_body.clone()))
        .or_else(|| {
            input.error.map(|_| {
                build_fallback_request_body_from_options(FallbackOptions {
                    include: &input.options.include,
                    messages: input.options.messages.as_deref(),
                    provider_options: input.options.provider_options.as_ref(),
                    settings: &input.options.settings,
                    tool_choice: input.options.tool_choice.as_ref(),
                    model_id: &input.resolved.model_id.to_string(),
                    stream: true,
                })
            })
        });
    let response = aggregate.map(|aggregate| {
        let mut response = Map::new();
        put(&mut response, "body", aggregate.response_body);
        put(&mut response, "finishReason", aggregate.finish_reason);
        put(&mut response, "headers", aggregate.response_headers);
        put(&mut response, "modelId", aggregate.response_model_id);
        put(
            &mut response,
            "providerMetadata",
            aggregate.provider_metadata,
        );
        put(
            &mut response,
            "reasoningText",
            model_io_reasoning_text(aggregate.reasoning.as_deref()).map(Value::String),
        );
        put(&mut response, "responseId", aggregate.response_id);
        put(&mut response, "text", aggregate.text);
        // The assembler is the only owner of the stream's argument normalization; model IO
        // reuses its snapshot, avoiding a second parse, duplicate warnings and drift.
        put(
            &mut response,
            "toolCalls",
            input.normalized_tool_calls.map(to_value),
        );
        put(
            &mut response,
            "toolResults",
            aggregate
                .synthetic_result
                .as_ref()
                .and_then(|result| normalize_tool_results(result, input.normalized_tool_calls))
                .map(|r| to_value(&r)),
        );
        put(
            &mut response,
            "sources",
            aggregate
                .synthetic_result
                .as_ref()
                .and_then(normalize_sources)
                .map(|s| to_value(&s)),
        );
        response.insert(
            "usage".into(),
            to_value(&normalize_usage(aggregate.usage.as_ref())),
        );
        response
    });
    let record = build_record(RecordParts {
        completed_at,
        error: input.error,
        request_id: input.request_id,
        attempt: input.attempt,
        resolved: input.resolved,
        request_body,
        headers: input.options.headers.as_ref(),
        settings: &input.options.settings,
        request: input.request,
        sdk_messages: input.options.messages.as_deref(),
        response,
        started_at: input.started_at,
    });
    write_model_io_debug_record(
        record,
        input.debug_dir,
        input.is_dev,
        input.model_io_full_retention_enabled,
    );
}

struct RecordParts<'a> {
    completed_at: i64,
    error: Option<&'a Value>,
    request_id: &'a str,
    attempt: i64,
    resolved: &'a ResolvedAiSdkModel,
    request_body: Option<Value>,
    headers: Option<&'a HeaderList>,
    settings: &'a CallSettings,
    request: &'a AiSdkModelTextRequest,
    sdk_messages: Option<&'a [ModelMessage]>,
    response: Option<Map<String, Value>>,
    started_at: i64,
}

/// The record literal shared by both paths (keys in the original's order; `undefined` values
/// left out, as `JSON.stringify` drops them).
fn build_record(parts: RecordParts<'_>) -> Map<String, Value> {
    let metadata = parts.request.metadata.clone().unwrap_or_default();
    let meta = |key: &str| {
        metadata
            .get(key)
            .and_then(string_metadata)
            .map(Value::String)
    };
    let mut record = Map::new();
    record.insert(
        "completedAt".into(),
        json!(zc_json::date::to_iso(parts.completed_at)),
    );
    record.insert(
        "durationMs".into(),
        json!(parts.completed_at - parts.started_at),
    );
    put(
        &mut record,
        "error",
        parts.error.map(|e| Value::Object(serialize_error(e))),
    );
    record.insert("requestId".into(), json!(parts.request_id));
    record.insert("attempt".into(), json!(parts.attempt));
    record.insert(
        "model".into(),
        json!({
            "modelId": parts.resolved.model_id.to_string(),
            "providerId": parts.resolved.provider_id.to_string(),
        }),
    );
    let mut request = Map::new();
    put(
        &mut request,
        "body",
        parts
            .request_body
            .as_ref()
            .map(redact_anthropic_request_metadata),
    );
    put(
        &mut request,
        "headers",
        parts.headers.map(header_list_object),
    );
    put(
        &mut request,
        "maxOutputTokens",
        parts.settings.max_output_tokens.and_then(number),
    );
    request.insert("messages".into(), to_value(&parts.request.messages));
    put(
        &mut request,
        "providerOptions",
        parts.request.provider_options.clone().map(Value::Object),
    );
    put(
        &mut request,
        "sdkMessages",
        parts.sdk_messages.map(to_value),
    );
    put(
        &mut request,
        "temperature",
        parts.request.settings.temperature.and_then(number),
    );
    put(
        &mut request,
        "toolChoice",
        parts.request.tool_choice.as_ref().map(to_value),
    );
    let tool_names: Vec<String> = parts
        .request
        .tools
        .as_ref()
        .map(|tools| tools.iter().map(|tool| tool.name.clone()).collect())
        .unwrap_or_default();
    request.insert("toolNames".into(), json!(tool_names));
    record.insert("request".into(), Value::Object(request));
    put(&mut record, "response", parts.response.map(Value::Object));
    put(&mut record, "sessionId", meta("sessionId"));
    put(&mut record, "querySource", meta("querySource"));
    record.insert(
        "startedAt".into(),
        json!(zc_json::date::to_iso(parts.started_at)),
    );
    put(&mut record, "traceId", meta("traceId"));
    put(&mut record, "turnId", meta("turnId"));
    record.insert("type".into(), json!("model_io"));
    record
}

fn raw_request_body(resolved: &ResolvedAiSdkModel) -> Option<Value> {
    resolved
        .raw_request_body_capture
        .as_ref()
        .and_then(|capture| capture.body())
        .map(Value::Object)
}

struct FallbackOptions<'a> {
    include: &'a Include,
    messages: Option<&'a [ModelMessage]>,
    provider_options: Option<&'a Map<String, Value>>,
    settings: &'a CallSettings,
    tool_choice: Option<&'a ToolChoice>,
    model_id: &'a str,
    stream: bool,
}

/// `buildFallbackRequestBodyFromOptions`: the failure path often has no raw request body from
/// the AI SDK, so the full payload handed to the SDK is recorded to diagnose provider 400s on
/// the messages and tools structure.
fn build_fallback_request_body_from_options(options: FallbackOptions<'_>) -> Value {
    let settings = options.settings;
    let mut body = Map::new();
    body.insert("bodySource".into(), json!("ai_sdk_options"));
    let mut include = Map::new();
    put(
        &mut include,
        "requestBody",
        options.include.request_body.map(Value::Bool),
    );
    put(
        &mut include,
        "responseBody",
        options.include.response_body.map(Value::Bool),
    );
    body.insert("experimental_include".into(), Value::Object(include));
    put(
        &mut body,
        "frequencyPenalty",
        settings.frequency_penalty.and_then(number),
    );
    put(
        &mut body,
        "maxOutputTokens",
        settings.max_output_tokens.and_then(number),
    );
    put(&mut body, "messages", options.messages.map(to_value));
    body.insert("model".into(), json!(options.model_id));
    put(
        &mut body,
        "presencePenalty",
        settings.presence_penalty.and_then(number),
    );
    put(
        &mut body,
        "providerOptions",
        options.provider_options.cloned().map(Value::Object),
    );
    put(&mut body, "seed", settings.seed.and_then(number));
    put(
        &mut body,
        "stopSequences",
        settings.stop_sequences.as_ref().map(|s| json!(s)),
    );
    body.insert("stream".into(), json!(options.stream));
    put(
        &mut body,
        "temperature",
        settings.temperature.and_then(number),
    );
    put(
        &mut body,
        "toolChoice",
        options.tool_choice.map(tool_choice_value),
    );
    put(&mut body, "topK", settings.top_k.and_then(number));
    put(&mut body, "topP", settings.top_p.and_then(number));
    Value::Object(body)
}

/// The SDK `toolChoice` option as ZCodium passes it (`"auto"`, `"none"`, `"required"` or
/// `{type: "tool", toolName}`).
fn tool_choice_value(choice: &ToolChoice) -> Value {
    match choice {
        ToolChoice::Auto => json!("auto"),
        ToolChoice::None => json!("none"),
        ToolChoice::Required => json!("required"),
        ToolChoice::Tool { tool_name } => json!({ "type": "tool", "toolName": tool_name }),
    }
}

/// `StreamModelIOAggregate`.
#[derive(Default)]
struct StreamModelIOAggregate {
    finish_reason: Option<Value>,
    provider_metadata: Option<Value>,
    reasoning: Option<Vec<Value>>,
    request_body: Option<Value>,
    response_body: Option<Value>,
    response_headers: Option<Value>,
    response_id: Option<Value>,
    response_model_id: Option<Value>,
    text: Option<Value>,
    usage: Option<zc_aisdk::usage::LanguageModelUsage>,
    /// The final step as a result (`{ toolResults, sources }` of the original).
    synthetic_result: Option<GenerateTextResult>,
}

fn settled<T: Clone>(value: Settled<T>) -> Option<T> {
    match value {
        Settled::Resolved(value) => Some(value),
        Settled::Rejected(_) | Settled::Pending => None,
    }
}

/// `resolveStreamModelIOAggregate`: each aggregate best effort (a failure is `undefined`).
fn resolve_stream_model_io_aggregate(result: &AiSdkStreamTextResult) -> StreamModelIOAggregate {
    let Some(outcome) = result.outcome() else {
        return StreamModelIOAggregate::default();
    };
    let step = settled(outcome.final_step());
    let total_usage = settled(outcome.total_usage.clone());
    let usage = total_usage.or_else(|| settled(outcome.usage()));
    let mut aggregate = StreamModelIOAggregate {
        finish_reason: settled(outcome.finish_reason.clone()).map(|r| json!(r.as_str())),
        text: settled(outcome.text()).map(Value::String),
        usage: usage.clone(),
        ..StreamModelIOAggregate::default()
    };
    if let Some(step) = step {
        aggregate.reasoning = Some(step.reasoning().iter().map(|p| p.to_json()).collect());
        aggregate.provider_metadata = step.provider_metadata.clone().map(Value::Object);
        aggregate.request_body = step.request.body.clone();
        aggregate.response_body = step.response.body.clone();
        aggregate.response_headers = step
            .response
            .headers
            .as_ref()
            .map(|h| header_pairs_value(h));
        aggregate.response_id = Some(json!(step.response.id));
        aggregate.response_model_id = Some(json!(step.response.model_id));
        aggregate.synthetic_result = Some(GenerateTextResult {
            total_usage: usage.unwrap_or_default(),
            steps: vec![step],
            output: None,
        });
    }
    aggregate
}

/// `resolveFailedStreamModelIOAggregate`: after a caller's stop the aggregate is skipped (the
/// fallback snapshot supplies the request body); otherwise only request and response.
fn resolve_failed_stream_model_io_aggregate(
    result: &AiSdkStreamTextResult,
    cancel: Option<&CancelToken>,
) -> StreamModelIOAggregate {
    if cancel.is_some_and(CancelToken::is_cancelled) {
        return StreamModelIOAggregate::default();
    }
    let Some(outcome) = result.outcome() else {
        return StreamModelIOAggregate::default();
    };
    let request = settled(outcome.request());
    let response = settled(outcome.response());
    StreamModelIOAggregate {
        request_body: request.and_then(|r| r.body),
        response_body: response.as_ref().and_then(|r| r.body.clone()),
        response_headers: response
            .as_ref()
            .and_then(|r| r.headers.as_ref().map(|h| header_pairs_value(h))),
        response_id: response.as_ref().map(|r| json!(r.id)),
        response_model_id: response.as_ref().map(|r| json!(r.model_id)),
        ..StreamModelIOAggregate::default()
    }
}

/// `modelIOReasoningText`.
fn model_io_reasoning_text(reasoning: Option<&[Value]>) -> Option<String> {
    let reasoning = reasoning?;
    let text = normalize_reasoning(Some(reasoning)).map(|blocks| {
        blocks
            .iter()
            .filter_map(|block| block.get("text").and_then(Value::as_str))
            .filter(|text| !text.trim().is_empty())
            .collect::<Vec<_>>()
            .join("\n\n")
    })?;
    (!text.is_empty()).then_some(text)
}

/// `normalizeRuntimeEnv`: `ZCODE_RUNTIME_ENV` normalized; unset is `None` (production).
fn normalize_runtime_env(env: &EnvRecord) -> Option<ZCodeRuntimeEnv> {
    normalize_zcode_runtime_env(env.get(ZCODE_RUNTIME_ENV_KEY).map(String::as_str))
}

/// `writeModelIODebugRecord`. Model IO diagnostics persist the AI SDK request and response
/// headers; the network telemetry redaction is applied at this one write boundary so neither
/// path nor later callers leak them. A failure never affects the model request path.
fn write_model_io_debug_record(
    record: Map<String, Value>,
    debug_dir: Option<&str>,
    is_dev: bool,
    model_io_full_retention_enabled: bool,
) {
    // Without a caller's directory nothing is written (see the header).
    let Some(dir) = debug_dir else {
        return;
    };
    let _ = write_model_io_debug_record_in(record, dir, is_dev, model_io_full_retention_enabled);
}

fn write_model_io_debug_record_in(
    record: Map<String, Value>,
    dir: &str,
    development: bool,
    model_io_full_retention_enabled: bool,
) -> std::io::Result<()> {
    let sanitized_record = sanitize_model_io_debug_record(&record);
    std::fs::create_dir_all(dir)?;
    let session_segment = sanitized_record
        .get("sessionId")
        .and_then(string_metadata)
        .map(|s| sanitize_file_segment(&s))
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "no-session".to_string());
    let file_name = format!("model-io-{session_segment}.jsonl");
    let file_path = Path::new(dir).join(file_name);
    let file_key = file_path.to_string_lossy().into_owned();
    let file_exists = file_path.exists();
    if model_io_full_retention_enabled {
        // Full retention still passes the redaction boundary but skips rotation, the size
        // reset, the production trimming and the compaction; the compaction state is updated so
        // the next bounded write after turning it off continues smoothly.
        append_line(&file_path, &stringify_debug_record(&sanitized_record))?;
        compaction_state_set(
            &file_key,
            build_model_io_compaction_state(&sanitized_record),
        );
        return Ok(());
    }
    // Production (rollout) bounds the capacity; development (debug) keeps a higher per-file
    // limit. One session is one JSONL file and new requests append to it; only a new session
    // takes part in the rotation.
    if !development && !file_exists {
        rotate_model_io_files(dir, MAX_ROLLOUT_FILES - 1);
    }
    let existing_bytes = if file_exists {
        read_file_size(&file_path)
    } else {
        0
    };
    let max_session_bytes = if development {
        MAX_DEBUG_SESSION_BYTES
    } else {
        MAX_ROLLOUT_SESSION_BYTES
    };
    let reset_for_size_limit = existing_bytes >= max_session_bytes;
    let prepared_record = prepare_model_io_record_for_write(sanitized_record, development);
    let previous_state = if file_exists && !reset_for_size_limit {
        compaction_state_get(&file_key)
    } else {
        None
    };
    let preserve_full_body_messages = prepared_record.get("error").is_some_and(js_truthy);
    let mut record_to_write = compact_model_io_record(
        &prepared_record,
        previous_state.as_ref(),
        CompactOptions {
            max_baseline_messages: if development {
                MAX_DEBUG_BASELINE_MESSAGES
            } else {
                MAX_ROLLOUT_BASELINE_MESSAGES
            },
            preserve_full_body_messages,
        },
    );
    if reset_for_size_limit {
        record_to_write.insert(
            "modelIOReset".into(),
            json!({
                "maxFileBytes": max_session_bytes,
                "previousFileBytes": existing_bytes,
                "reason": "session_file_size_limit",
            }),
        );
    }
    let line = stringify_debug_record(&record_to_write);
    if reset_for_size_limit {
        // Reading and expanding the whole JSONL history before each append crashed natively
        // once a long session's rollout file reached gigabytes; over the limit the file is
        // reset to the current bounded baseline.
        std::fs::write(&file_path, format!("{line}\n"))?;
    } else {
        append_line(&file_path, &line)?;
    }
    compaction_state_set(&file_key, build_model_io_compaction_state(&prepared_record));
    Ok(())
}

fn append_line(file_path: &Path, line: &str) -> std::io::Result<()> {
    let mut file = OpenOptions::new()
        .create(true)
        .append(true)
        .open(file_path)?;
    file.write_all(format!("{line}\n").as_bytes())
}

/// `rotateModelIOFiles`: keeps at most `max_files` `model-io-*.jsonl` files in the directory
/// (`maxFiles - 1` makes room for a new session file).
fn rotate_model_io_files(dir: &str, max_files: usize) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        // A directory just created or unreadable needs no rotation.
        return;
    };
    let mut files: Vec<String> = entries
        .filter_map(Result::ok)
        .filter_map(|entry| entry.file_name().into_string().ok())
        .filter(|name| name.starts_with("model-io-") && name.ends_with(".jsonl"))
        .collect();
    // node's readdir gives the names sorted by their bytes; files with one time of change stay so.
    files.sort();
    let mut remove_count = files.len() as i64 - max_files as i64;
    if remove_count <= 0 {
        return;
    }
    let mut oldest_first: Vec<(String, f64)> = files
        .into_iter()
        .map(|name| {
            let mtime_ms = std::fs::metadata(Path::new(dir).join(&name))
                .and_then(|m| m.modified())
                .ok()
                .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
                .map_or(0.0, |d| d.as_secs_f64() * 1000.0);
            (name, mtime_ms)
        })
        .collect();
    oldest_first.sort_by(|left, right| left.1.total_cmp(&right.1));
    for (name, _) in oldest_first {
        if remove_count <= 0 {
            break;
        }
        let file_path = Path::new(dir).join(&name);
        // One failed removal does not block the write.
        if std::fs::remove_file(&file_path).is_ok() || !file_path.exists() {
            compaction_state_delete(&file_path.to_string_lossy());
            remove_count -= 1;
        }
    }
}

/// `sanitizeFileSegment`: only file-name-safe characters, other runs folded to `-`, at most 80
/// characters (Windows path length).
fn sanitize_file_segment(value: &str) -> String {
    let mut out = String::new();
    let mut in_run = false;
    for c in value.chars() {
        if c.is_ascii_alphanumeric() || c == '_' || c == '-' {
            out.push(c);
            in_run = false;
        } else if !in_run {
            out.push('-');
            in_run = true;
        }
    }
    let trimmed = out.trim_matches('-');
    trimmed.chars().take(80).collect()
}

fn stringify_debug_record(record: &Map<String, Value>) -> String {
    zc_json::stringify::to_string(&Value::Object(record.clone()))
}

fn read_file_size(file_path: &Path) -> u64 {
    std::fs::metadata(file_path).map_or(0, |m| m.len())
}

/// `prepareModelIORecordForWrite`.
fn prepare_model_io_record_for_write(
    record: Map<String, Value>,
    is_dev: bool,
) -> Map<String, Value> {
    if is_dev {
        return record;
    }
    let has_error = record.get("error").is_some_and(js_truthy);
    let mut next = record;
    if let Some(Value::Object(request)) = next.get("request").cloned() {
        next.insert(
            "request".into(),
            Value::Object(prepare_production_request_record(request, has_error)),
        );
    }
    if let Some(Value::Object(response)) = next.get("response").cloned() {
        next.insert(
            "response".into(),
            Value::Object(prepare_production_response_record(response)),
        );
    }
    next
}

/// `prepareProductionRequestRecord`: the production rollout keeps only the canonical
/// `request.messages`; `sdkMessages` and the provider body's messages are usually copies of the
/// same context and multiply the file in long sessions.
fn prepare_production_request_record(
    request: Map<String, Value>,
    has_error: bool,
) -> Map<String, Value> {
    let mut next = request;
    next.shift_remove("sdkMessages");
    if let Some(Value::Object(body)) = next.get("body").cloned()
        && !has_error
    {
        let mut next_body = body;
        next_body.shift_remove("messages");
        next.insert("body".into(), Value::Object(next_body));
    }
    next
}

/// `prepareProductionResponseRecord`: the response body is worth less in production than the
/// text, tool calls, usage and finish reason, and may hold a large raw provider payload.
fn prepare_production_response_record(response: Map<String, Value>) -> Map<String, Value> {
    let mut next = response;
    next.shift_remove("body");
    next
}

#[derive(Clone, Copy)]
struct CompactOptions {
    max_baseline_messages: usize,
    preserve_full_body_messages: bool,
}

/// `compactModelIORecord`.
fn compact_model_io_record(
    record: &Map<String, Value>,
    previous_state: Option<&ModelIOCompactionState>,
    options: CompactOptions,
) -> Map<String, Value> {
    let Some(Value::Object(request)) = record.get("request") else {
        return record.clone();
    };
    let mut next = record.clone();
    next.insert(
        "request".into(),
        Value::Object(compact_model_io_request(
            request,
            previous_state.and_then(|s| s.request.as_ref()),
            options,
        )),
    );
    next
}

struct CollectionKeys {
    collection_key: &'static str,
    count_key: &'static str,
    kind_key: &'static str,
    offset_key: &'static str,
}

/// `compactModelIORequest`.
fn compact_model_io_request(
    request: &Map<String, Value>,
    previous_state: Option<&ModelIORequestCompactionState>,
    options: CompactOptions,
) -> Map<String, Value> {
    let mut next = request.clone();
    compact_message_collection(
        &mut next,
        previous_state.and_then(|s| s.messages.as_ref()),
        &CollectionKeys {
            collection_key: "messages",
            count_key: "messageCount",
            kind_key: "messagesKind",
            offset_key: "messageOffset",
        },
        options,
        None,
    );
    compact_message_collection(
        &mut next,
        previous_state.and_then(|s| s.sdk_messages.as_ref()),
        &CollectionKeys {
            collection_key: "sdkMessages",
            count_key: "sdkMessageCount",
            kind_key: "sdkMessagesKind",
            offset_key: "sdkMessageOffset",
        },
        options,
        None,
    );

    if let Some(Value::Object(body)) = next.get("body").cloned() {
        let mut next_body = body;
        let body_message_keys = CollectionKeys {
            collection_key: "messages",
            count_key: "bodyMessageCount",
            kind_key: "bodyMessagesKind",
            offset_key: "bodyMessageOffset",
        };
        match next_body.get("messages") {
            Some(Value::Array(messages)) if options.preserve_full_body_messages => {
                // A provider 400 and other failures need the exact request payload; a failure
                // record compacted as a delta against the previous record would drop the most
                // important full messages from the export.
                let count = messages.len();
                next.insert(body_message_keys.count_key.into(), json!(count));
                next.insert(body_message_keys.kind_key.into(), json!("full"));
                next.insert(body_message_keys.offset_key.into(), json!(0));
            }
            _ => compact_message_collection(
                &mut next_body,
                previous_state.and_then(|s| s.body_messages.as_ref()),
                &body_message_keys,
                options,
                Some(&mut next),
            ),
        }
        next.insert("body".into(), Value::Object(next_body));
    }
    next
}

/// `compactMessageCollection`; `metadata_target` `None` is the target itself.
fn compact_message_collection(
    target: &mut Map<String, Value>,
    previous_state: Option<&ModelIOCollectionState>,
    keys: &CollectionKeys,
    options: CompactOptions,
    metadata_target: Option<&mut Map<String, Value>>,
) {
    let Some(Value::Array(current_messages)) = target.get(keys.collection_key).cloned() else {
        return;
    };
    let mut metadata = Map::new();
    metadata.insert(keys.count_key.into(), json!(current_messages.len()));
    let collection: Value;
    if let Some(previous) =
        previous_state.filter(|state| can_store_delta_from_state(&current_messages, state))
    {
        // Later model IO records only the messages added since the previous request; the
        // previous state comes from the in-process cache, the JSONL history is never re-read.
        collection = Value::Array(current_messages[previous.count..].to_vec());
        metadata.insert(keys.kind_key.into(), json!("delta"));
        metadata.insert(keys.offset_key.into(), json!(previous.count));
    } else {
        let max_baseline_messages = options.max_baseline_messages.max(1);
        if current_messages.len() > max_baseline_messages {
            let offset = current_messages.len() - max_baseline_messages;
            collection = Value::Array(current_messages[offset..].to_vec());
            metadata.insert(keys.kind_key.into(), json!("tail"));
            metadata.insert(keys.offset_key.into(), json!(offset));
        } else {
            collection = Value::Array(current_messages);
            metadata.insert(keys.kind_key.into(), json!("full"));
            metadata.insert(keys.offset_key.into(), json!(0));
        }
    }
    target.insert(keys.collection_key.into(), collection);
    let metadata_target = match metadata_target {
        Some(other) => other,
        None => target,
    };
    for (key, value) in metadata {
        metadata_target.insert(key, value);
    }
}

/// `canStoreDeltaFromState`.
fn can_store_delta_from_state(
    current_messages: &[Value],
    previous_state: &ModelIOCollectionState,
) -> bool {
    if previous_state.count == 0 || current_messages.len() < previous_state.count {
        return false;
    }
    let first_fingerprint = fingerprint_value(current_messages.first(), 0);
    let last_fingerprint = fingerprint_value(current_messages.get(previous_state.count - 1), 0);
    first_fingerprint == previous_state.first_fingerprint
        && last_fingerprint == previous_state.last_fingerprint
        && has_same_sample_fingerprints(current_messages, previous_state)
}

/// `buildModelIOCompactionState`.
fn build_model_io_compaction_state(record: &Map<String, Value>) -> ModelIOCompactionState {
    let Some(Value::Object(request)) = record.get("request") else {
        return ModelIOCompactionState::default();
    };
    ModelIOCompactionState {
        request: Some(build_request_compaction_state(request)),
    }
}

/// `buildRequestCompactionState`.
fn build_request_compaction_state(request: &Map<String, Value>) -> ModelIORequestCompactionState {
    let body = request.get("body").and_then(Value::as_object);
    ModelIORequestCompactionState {
        body_messages: build_collection_state(body.and_then(|b| b.get("messages"))),
        messages: build_collection_state(request.get("messages")),
        sdk_messages: build_collection_state(request.get("sdkMessages")),
    }
}

/// `buildCollectionState`.
fn build_collection_state(value: Option<&Value>) -> Option<ModelIOCollectionState> {
    let Some(Value::Array(items)) = value else {
        return None;
    };
    Some(ModelIOCollectionState {
        count: items.len(),
        first_fingerprint: fingerprint_value(items.first(), 0),
        last_fingerprint: fingerprint_value(items.last(), 0),
        sample_fingerprints: fingerprint_collection_samples(items, items.len()),
    })
}

/// `hasSameSampleFingerprints`.
fn has_same_sample_fingerprints(
    current_messages: &[Value],
    previous_state: &ModelIOCollectionState,
) -> bool {
    let current_samples = fingerprint_collection_samples(current_messages, previous_state.count);
    current_samples == previous_state.sample_fingerprints
}

/// `fingerprintCollectionSamples`: a constant number of samples (first, quarter, middle, three
/// quarters, last), so the whole history is never stringified.
fn fingerprint_collection_samples(value: &[Value], count: usize) -> Vec<String> {
    if count == 0 {
        return Vec::new();
    }
    let last_index = count - 1;
    let mut seen = BTreeSet::new();
    let mut indexes = Vec::new();
    for index in [
        0,
        last_index / 4,
        last_index / 2,
        (last_index as f64 * 0.75).floor() as usize,
        last_index,
    ] {
        if seen.insert(index) {
            indexes.push(index);
        }
    }
    indexes
        .into_iter()
        .map(|index| fingerprint_value(value.get(index), 0))
        .collect()
}

/// `fingerprintValue` (`None` is `undefined`).
fn fingerprint_value(value: Option<&Value>, depth: u32) -> String {
    let Some(value) = value else {
        return "undefined".into();
    };
    match value {
        Value::Null => "null".into(),
        Value::String(text) => [
            "string".to_string(),
            zc_json::utf16::len(text).to_string(),
            zc_json::utf16::slice(text, 0, FINGERPRINT_STRING_LIMIT),
            zc_json::utf16::slice_from(text, -FINGERPRINT_STRING_LIMIT),
        ]
        .join(":"),
        Value::Bool(flag) => format!("boolean:{flag}"),
        Value::Number(n) => format!(
            "number:{}",
            zc_json::number::to_js_string(n.as_f64().unwrap_or(0.0))
        ),
        Value::Array(items) if depth >= 3 => format!("array:{}", items.len()),
        Value::Object(_) if depth >= 3 => "object".into(),
        Value::Array(items) => [
            "array".to_string(),
            items.len().to_string(),
            fingerprint_value(items.first(), depth + 1),
            fingerprint_value(items.last(), depth + 1),
        ]
        .join(":"),
        Value::Object(record) => {
            let mut keys: Vec<&String> = record.keys().collect();
            keys.sort_by(|a, b| zc_json::utf16::code_units(a).cmp(zc_json::utf16::code_units(b)));
            let mut parts = vec!["object".to_string(), keys.len().to_string()];
            for key in keys.iter().take(12) {
                parts.push(format!(
                    "{key}={}",
                    fingerprint_value(record.get(key.as_str()), depth + 1)
                ));
            }
            parts.join(":")
        }
    }
}

/// `serializeError`: an `Error` gives its name and message (see the header for `stack`).
fn serialize_error(error: &Value) -> Map<String, Value> {
    let mut out = Map::new();
    match error {
        Value::Object(record) if record.get("message").is_some_and(Value::is_string) => {
            out.insert(
                "name".into(),
                record
                    .get("name")
                    .cloned()
                    .unwrap_or_else(|| json!("Error")),
            );
            out.insert("message".into(), record["message"].clone());
        }
        other => {
            out.insert("name".into(), json!("UnknownError"));
            let text = match other {
                Value::String(text) => text.clone(),
                Value::Object(_) => "[object Object]".into(),
                value => zc_json::stringify::to_string(value),
            };
            out.insert("message".into(), json!(text));
        }
    }
    out
}

fn js_truthy(value: &Value) -> bool {
    match value {
        Value::Null => false,
        Value::Bool(flag) => *flag,
        Value::Number(n) => n.as_f64().is_some_and(|f| f != 0.0 && !f.is_nan()),
        Value::String(text) => !text.is_empty(),
        Value::Array(_) | Value::Object(_) => true,
    }
}

fn put(map: &mut Map<String, Value>, key: &str, value: Option<Value>) {
    if let Some(value) = value {
        map.insert(key.into(), value);
    }
}

fn number(value: f64) -> Option<Value> {
    zc_json::number::canonical(value).map(Value::Number)
}

fn to_value<T: serde::Serialize + ?Sized>(value: &T) -> Value {
    serde_json::to_value(value).unwrap_or(Value::Null)
}

/// A header list as the JavaScript record (absent values are `undefined` and left out).
fn header_list_object(headers: &HeaderList) -> Value {
    let mut record = Map::new();
    for (name, value) in headers {
        if let Some(value) = value {
            record.insert(name.clone(), json!(value));
        }
    }
    Value::Object(record)
}

fn header_pairs_value(headers: &[(String, String)]) -> Value {
    Value::Object(
        headers
            .iter()
            .map(|(name, value)| (name.clone(), json!(value)))
            .collect(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The row of site `rotation` of lanes/t23/listing_order_probe.out: of files with one time of
    /// change, the first of node's sorted listing go first.
    #[test]
    fn the_order_of_a_listing_equals_the_original() {
        let row = include_str!("../../../../lanes/t23/listing_order_probe.out")
            .lines()
            .map(|line| serde_json::from_str::<Value>(line).expect("a row"))
            .find(|row| row["site"] == "rotation")
            .expect("the row");
        let root = std::env::current_exe()
            .expect("the test executable has a path")
            .with_file_name(format!("rotation-order-{}", std::process::id()));
        let time = std::time::UNIX_EPOCH + std::time::Duration::from_secs(1_767_225_600);
        for file in row["files"].as_array().expect("files") {
            let path = root.join(file[0].as_str().expect("a path"));
            std::fs::create_dir_all(path.parent().expect("a parent")).expect("mkdir");
            std::fs::write(&path, file[1].as_str().expect("a text")).expect("write");
            let file = std::fs::File::options().write(true).open(&path);
            file.expect("open").set_modified(time).expect("the time");
        }
        let directory = root.join("io");
        rotate_model_io_files(&directory.display().to_string(), MAX_ROLLOUT_FILES - 1);
        let mut left: Vec<String> = std::fs::read_dir(&directory)
            .expect("the directory")
            .map(|entry| entry.expect("an entry").file_name().display().to_string())
            .collect();
        left.sort();
        assert_eq!(json!({ "left": left }), row["out"]);
        std::fs::remove_dir_all(&root).expect("the scratch directory is removed");
    }

    #[test]
    fn compacts_a_growing_history_as_deltas() {
        let state = build_collection_state(Some(&json!([{ "a": 1 }, { "b": "x" }])))
            .expect("an array has a state");
        let mut request = Map::new();
        request.insert(
            "messages".into(),
            json!([{ "a": 1 }, { "b": "x" }, { "c": true }]),
        );
        let previous = ModelIORequestCompactionState {
            messages: Some(state),
            ..ModelIORequestCompactionState::default()
        };
        let out = compact_model_io_request(
            &request,
            Some(&previous),
            CompactOptions {
                max_baseline_messages: 64,
                preserve_full_body_messages: false,
            },
        );
        assert_eq!(
            zc_json::stringify::to_string(&Value::Object(out)),
            r#"{"messages":[{"c":true}],"messageCount":3,"messagesKind":"delta","messageOffset":2}"#
        );
        assert_eq!(sanitize_file_segment("--a b/c__d--"), "a-b-c__d");
        assert_eq!(
            fingerprint_value(Some(&json!({ "b": [1, "x"], "a": null })), 0),
            "object:2:a=null:b=array:2:number:1:string:1:x:x"
        );
    }
}
