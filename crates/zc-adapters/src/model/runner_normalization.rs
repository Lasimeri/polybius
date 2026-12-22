//! Port of `apps/zcode-cli/packages/adapters/src/model/runner-normalization.ts` (302 lines): the
//! AI SDK parts and results as contracts values.
//!
//! Differences from the TypeScript:
//! - The SDK values are the typed `zc_aisdk` structs: a tool call and a tool result always have
//!   an id and a name there, so the `crypto.randomUUID()` and `"unknown"` fallbacks, and the
//!   `id` / `name` / `args` / `result` aliases, have nothing to read.
//! - `toModelStreamEvent` returns a `Result`: the TypeScript throws the tool-name error of
//!   `normalizeModelToolName` out of it.
//! - The `error` event carries the JSON record of the thrown error
//!   (`model_execution::thrown_error_record`).
//! - `normalizeReasoning` takes the reasoning parts as JSON values (`{ type, text,
//!   providerMetadata }`).

use serde_json::{Map, Value, json};
use zc_aisdk::generate_text::GenerateTextResult;
use zc_aisdk::stream_text::TextStreamPart;
use zc_aisdk::types::Source;
use zc_aisdk::usage::LanguageModelUsage;
use zc_contracts::Logger;
use zc_contracts::model::index::{
    ModelServerToolUsage, ModelSource, ModelStreamEvent, ModelToolCall, ModelToolResult, ModelUsage,
};

use super::errors::AiSdkModelAdapterError;
use super::model_execution::thrown_error_record;
use super::runner_record::number_property;
use super::tool_call_validation::normalize_model_tool_name;
use super::tool_input_normalization::{
    ModelToolInput, NormalizeModelToolInputOptions, ToolInputSource, normalize_model_tool_input,
};

/// `normalizeUsage`.
pub fn normalize_usage(usage: Option<&LanguageModelUsage>) -> ModelUsage {
    let raw_usage = usage
        .and_then(|u| u.raw.as_ref())
        .and_then(Value::as_object);
    let raw_server_tool_use = raw_usage
        .and_then(|raw| raw.get("server_tool_use"))
        .and_then(Value::as_object);
    let web_search_requests = number_property(raw_server_tool_use, "web_search_requests");
    let web_fetch_requests = number_property(raw_server_tool_use, "web_fetch_requests");
    ModelUsage {
        input_tokens: usage.and_then(|u| u.input_tokens),
        output_tokens: usage.and_then(|u| u.output_tokens),
        total_tokens: usage.and_then(|u| u.total_tokens),
        cache_read_tokens: usage.and_then(|u| u.input_token_details.cache_read_tokens),
        cache_write_tokens: usage.and_then(|u| u.input_token_details.cache_write_tokens),
        reasoning_tokens: usage.and_then(|u| u.output_token_details.reasoning_tokens),
        server_tool_use: (web_search_requests.is_some() || web_fetch_requests.is_some()).then(
            || ModelServerToolUsage {
                web_fetch_requests: web_fetch_requests.map(|n| n as i64),
                web_search_requests: web_search_requests.map(|n| n as i64),
            },
        ),
    }
}

/// `normalizeReasoning`: the `reasoning` parts with a string text.
pub fn normalize_reasoning(reasoning: Option<&[Value]>) -> Option<Vec<Value>> {
    let reasoning = reasoning.filter(|parts| !parts.is_empty())?;
    Some(
        reasoning
            .iter()
            .filter(|part| part.get("type").and_then(Value::as_str) == Some("reasoning"))
            .filter_map(|part| {
                let text = part.get("text")?.as_str()?;
                let mut block = Map::new();
                block.insert("type".into(), json!("reasoning"));
                block.insert("text".into(), json!(text));
                if let Some(meta) = part.get("providerMetadata").filter(|m| m.is_object()) {
                    block.insert("providerOptions".into(), meta.clone());
                }
                Some(Value::Object(block))
            })
            .collect(),
    )
}

fn metadata(meta: &Option<zc_aisdk::types::ProviderMetadata>) -> Option<Map<String, Value>> {
    meta.clone()
}

/// `toModelStreamEvent`: `None` for the parts without a contracts event.
pub fn to_model_stream_event(
    chunk: &TextStreamPart,
) -> Result<Option<ModelStreamEvent>, Box<AiSdkModelAdapterError>> {
    Ok(Some(match chunk {
        TextStreamPart::Start => ModelStreamEvent::Start,
        TextStreamPart::TextStart { id, .. } => ModelStreamEvent::TextStart { id: id.clone() },
        TextStreamPart::TextDelta { id, text, .. } => ModelStreamEvent::TextDelta {
            id: Some(id.clone()),
            text: text.clone(),
        },
        TextStreamPart::TextEnd { id, .. } => ModelStreamEvent::TextEnd { id: id.clone() },
        TextStreamPart::ReasoningStart {
            id,
            provider_metadata,
        } => ModelStreamEvent::ReasoningStart {
            id: id.clone(),
            provider_metadata: metadata(provider_metadata),
        },
        TextStreamPart::ReasoningDelta {
            id,
            text,
            provider_metadata,
        } => ModelStreamEvent::ReasoningDelta {
            id: Some(id.clone()),
            // `delta ?? text ?? ""`: the SDK part carries the text (never an empty string,
            // which `stringProperty` would skip).
            text: text.clone(),
            provider_metadata: metadata(provider_metadata),
        },
        TextStreamPart::ReasoningEnd {
            id,
            provider_metadata,
        } => ModelStreamEvent::ReasoningEnd {
            id: id.clone(),
            provider_metadata: metadata(provider_metadata),
        },
        TextStreamPart::ToolInputStart {
            id,
            tool_name,
            provider_executed,
            ..
        } => {
            let mut context = Map::new();
            if let Some(executed) = provider_executed {
                context.insert("providerExecuted".into(), json!(executed));
            }
            context.insert("source".into(), json!("streamText"));
            context.insert("streamChunkType".into(), json!("tool-input-start"));
            context.insert("toolCallId".into(), json!(id));
            let input_start_tool_name = normalize_model_tool_name(&json!(tool_name), context)?;
            ModelStreamEvent::ToolInputStart {
                id: id.clone(),
                tool_name: input_start_tool_name,
                provider_executed: *provider_executed,
            }
        }
        TextStreamPart::ToolInputDelta { id, delta, .. } => ModelStreamEvent::ToolInputDelta {
            id: id.clone(),
            delta: delta.clone(),
        },
        TextStreamPart::ToolInputEnd { id, .. } => {
            ModelStreamEvent::ToolInputEnd { id: id.clone() }
        }
        TextStreamPart::ToolCall(call) => ModelStreamEvent::ToolCall {
            tool_call: ModelToolCall {
                id: call.tool_call_id.clone(),
                // The final tool call's name and input are validated and normalized by the
                // assembler.
                name: call.tool_name.clone(),
                // The execution input comes only from the AI SDK's final tool call, never
                // guessed from the display deltas.
                input: call.input.clone(),
                provider_executed: call.provider_executed,
            },
        },
        TextStreamPart::Finish {
            finish_reason,
            raw_finish_reason,
            total_usage,
        } => ModelStreamEvent::Finish {
            finish_reason: finish_reason.as_str().to_string(),
            provider_metadata: build_finish_provider_metadata(raw_finish_reason.as_deref()),
            usage: normalize_usage(Some(total_usage)),
        },
        TextStreamPart::Error { error } => ModelStreamEvent::Error {
            error: thrown_error_record(error),
        },
        _ => return Ok(None),
    }))
}

/// `normalizeToolCalls`.
pub fn normalize_tool_calls(
    result: &GenerateTextResult,
    logger: Option<std::sync::Arc<dyn Logger>>,
) -> Result<Vec<ModelToolCall>, Box<AiSdkModelAdapterError>> {
    let step = result.final_step();
    step.tool_calls()
        .iter()
        .enumerate()
        .map(|(index, call)| {
            let mut context = Map::new();
            if let Some(executed) = call.provider_executed {
                context.insert("providerExecuted".into(), json!(executed));
            }
            context.insert("source".into(), json!("generateText"));
            context.insert("toolCallId".into(), json!(call.tool_call_id));
            context.insert("toolCallIndex".into(), json!(index));
            let name = normalize_model_tool_name(&json!(call.tool_name), context)?;
            // Upstream turns the JSON text "null" into a native null; an explicit null is not
            // replaced by the legacy args.
            let input = normalize_model_tool_input(
                ModelToolInput::Value(call.input.clone()),
                &NormalizeModelToolInputOptions {
                    logger: logger.clone(),
                    source: ToolInputSource::GenerateText,
                    tool_name: Some(name.clone()),
                },
            );
            Ok(ModelToolCall {
                id: call.tool_call_id.clone(),
                name,
                input,
                provider_executed: call.provider_executed,
            })
        })
        .collect()
}

/// `normalizeToolResults`.
pub fn normalize_tool_results(
    result: &GenerateTextResult,
    normalized_tool_calls: Option<&[ModelToolCall]>,
) -> Option<Vec<ModelToolResult>> {
    let step = result.final_step();
    let normalized: Vec<ModelToolResult> = step
        .tool_results()
        .iter()
        .map(|tool_result| {
            // The AI SDK makes a tool-error carrying the raw input for an invalid tool call;
            // the normalized input of the final call with the same id is reused.
            let input = normalized_tool_calls
                .and_then(|calls| calls.iter().find(|c| c.id == tool_result.tool_call_id))
                .map(|call| call.input.clone())
                .unwrap_or_else(|| tool_result.input.clone());
            ModelToolResult {
                id: tool_result.tool_call_id.clone(),
                name: tool_result.tool_name.clone(),
                input,
                // A tool error has no output (`undefined`); the contracts field is a value.
                output: tool_result.output.clone().unwrap_or(Value::Null),
                provider_executed: tool_result.provider_executed,
                provider_metadata: tool_result.provider_metadata.clone(),
            }
        })
        .collect();
    (!normalized.is_empty()).then_some(normalized)
}

/// `normalizeSources`.
pub fn normalize_sources(result: &GenerateTextResult) -> Option<Vec<ModelSource>> {
    let normalized: Vec<ModelSource> = result
        .final_step()
        .sources()
        .iter()
        .filter_map(|source| {
            let value = serde_json::to_value(source).ok()?;
            let record = value.as_object()?;
            let text = |key: &str| {
                record
                    .get(key)
                    .and_then(Value::as_str)
                    .filter(|s| !s.is_empty())
                    .map(str::to_string)
            };
            let source_type = match source {
                Source::Url { .. } => "url",
                Source::Document { .. } => "document",
            };
            serde_json::from_value(json!({
                "type": "source",
                "sourceType": source_type,
                "id": text("id"),
                "url": text("url"),
                "title": text("title"),
                "mediaType": text("mediaType"),
                "filename": text("filename"),
                "providerMetadata": record.get("providerMetadata").filter(|m| m.is_object()),
            }))
            .ok()
        })
        .collect();
    (!normalized.is_empty()).then_some(normalized)
}

/// `buildFinishProviderMetadata`: a `finish` part carries no provider metadata and no response
/// (those are on `finish-step`), so only `rawFinishReason` can fill the record.
fn build_finish_provider_metadata(raw_finish_reason: Option<&str>) -> Option<Map<String, Value>> {
    let raw = raw_finish_reason?;
    let mut merged = Map::new();
    merged.insert("rawFinishReason".into(), json!(raw));
    Some(merged)
}
