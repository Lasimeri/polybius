//! Port of `apps/zcode-cli/packages/core/src/runtime/methods/turn-nested-model-usage.ts` (60
//! lines): the `ModelComplete` events of model calls made inside tools.
//!
//! The usage is kept as the JSON record the original builds (`ModelUsage`'s keys, each number
//! as the tool reported it): the contracts' `ModelUsage` holds integers, and the original
//! copies any finite number (a fractional one included) into the event payload.

use serde_json::{Map, Value, json};
use zc_contracts::events::session_events::{SessionEvent, SessionEventType};
use zc_contracts::tracing::tracer::TraceContext;

use crate::runtime::agent_runtime::AgentRuntime;
use crate::runtime::methods::events::{append_event, create_event};
use crate::runtime::types::RuntimeError;
use crate::tool::types::ToolExecutionResult;

/// The input of [`emit_nested_model_usage_events`].
pub struct EmitNestedModelUsageEventsInput<'a> {
    /// `events` (the loop state's event list).
    pub events: &'a mut Vec<SessionEvent>,
    /// `results`.
    pub results: &'a [ToolExecutionResult],
    /// `traceContext`.
    pub trace_context: &'a TraceContext,
}

/// `emitNestedModelUsageEvents(runtime, input)`.
pub fn emit_nested_model_usage_events(
    runtime: &AgentRuntime,
    input: EmitNestedModelUsageEventsInput<'_>,
) -> Result<(), RuntimeError> {
    for result in input.results {
        let Some(usage) = extract_nested_model_usage(&result.output) else {
            continue;
        };
        let event = create_event(
            runtime,
            SessionEventType::ModelComplete,
            json!({
                "content": "",
                "stopReason": "tool_internal",
                "usage": usage,
                "toolCallCount": 0,
            }),
            input.trace_context,
        );
        append_event(runtime, event.clone(), input.trace_context)?;
        input.events.push(event);
    }
    Ok(())
}

/// `extractNestedModelUsage(output)`: the `ModelUsage` record, keys with no finite number left
/// out (as `JSON.stringify` drops `undefined`).
pub fn extract_nested_model_usage(output: &Value) -> Option<Map<String, Value>> {
    let model_usage = output.as_object()?.get("modelUsage")?.as_object()?;
    let mut usage = Map::new();
    for key in [
        "inputTokens",
        "outputTokens",
        "totalTokens",
        "cacheReadTokens",
        "cacheWriteTokens",
        "reasoningTokens",
    ] {
        if let Some(value) = number_property(model_usage, key) {
            usage.insert(key.to_string(), value);
        }
    }
    if let Some(server_tool_use) = model_usage.get("serverToolUse").and_then(Value::as_object) {
        let mut projected = Map::new();
        for key in ["webFetchRequests", "webSearchRequests"] {
            if let Some(value) = number_property(server_tool_use, key) {
                projected.insert(key.to_string(), value);
            }
        }
        usage.insert("serverToolUse".to_string(), Value::Object(projected));
    }
    Some(usage)
}

/// `numberProperty(record, key)`: a JSON number is always finite.
fn number_property(record: &Map<String, Value>, key: &str) -> Option<Value> {
    record.get(key).filter(|value| value.is_number()).cloned()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Values pinned by `lanes/t10/nested_usage_probe.ts`.
    #[test]
    fn extract_nested_model_usage_matches_the_original() {
        let cases = [
            (json!(null), None),
            (json!([1]), None),
            (json!({"modelUsage": 3}), None),
            (json!({"modelUsage": []}), None),
            (json!({"modelUsage": {}}), Some(json!({}))),
            (
                json!({"modelUsage": {"inputTokens": 5, "outputTokens": "7", "totalTokens": 1.5,
                    "cacheReadTokens": null, "reasoningTokens": 0,
                    "serverToolUse": {"webFetchRequests": 2, "webSearchRequests": "x"}}}),
                Some(
                    json!({"inputTokens": 5, "totalTokens": 1.5, "reasoningTokens": 0,
                    "serverToolUse": {"webFetchRequests": 2}}),
                ),
            ),
            (
                json!({"modelUsage": {"serverToolUse": [1]}}),
                Some(json!({})),
            ),
        ];
        for (output, expected) in cases {
            assert_eq!(
                extract_nested_model_usage(&output).map(Value::Object),
                expected,
                "{output}"
            );
        }
    }
}
