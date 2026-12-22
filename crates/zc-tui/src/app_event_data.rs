//! Port of `apps/zcode-cli/packages/tui/src/app-event-data.ts`: the values the session event
//! handling reads out of event payloads (context window, usage, cache figures, error text, the
//! target of a model request).
//!
//! Deviation (type): usage counts are `i64` in [`ModelUsageSummary`]; a payload number is read
//! with its fraction cut (`as i64`), where the original keeps any finite number. The runtime
//! sends whole token counts.

use serde_json::{Map, Value};
use zc_contracts::model::index::{
    ModelServerToolUsage, ModelUsage, ModelUsageSummary, ModelUsageSummarySource,
    create_model_usage_summary,
};

use crate::app_model::{CacheStats, ContextUsage};
use crate::state::{boolean_field, number_field, record_field, string_field};

/// Where a model request went (`ModelNetworkRequestTarget`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ModelNetworkRequestTarget {
    /// The model.
    pub model: Option<String>,
    /// The provider.
    pub provider: Option<String>,
    /// The URL, or `provider/model` when there is none.
    pub url: String,
}

/// The projection's counts that are valid token counts.
pub fn valid_context_usage(projection: ContextUsage) -> ContextUsage {
    let valid = |value: Option<u64>| valid_token_count(value.map(|value| value as f64));
    ContextUsage {
        context_used: valid(projection.context_used).and(projection.context_used),
        context_window: valid(projection.context_window).and(projection.context_window),
    }
}

/// The payload's `contextWindow` when it is a valid token count.
pub fn context_window_from_payload(payload: &Map<String, Value>) -> Option<f64> {
    valid_token_count(number_field(payload, "contextWindow"))
}

fn count(record: &Map<String, Value>, key: &str) -> Option<i64> {
    number_field(record, key).map(|value| value as i64)
}

/// The payload's `usage`: a summary as it is when it carries `modelRequestCount`, else one
/// usage summed by `createModelUsageSummary`.
pub fn usage_from_payload(payload: &Map<String, Value>) -> Option<ModelUsageSummary> {
    let usage = record_field(payload, "usage");
    if usage.is_empty() {
        return None;
    }
    if let Some(model_request_count) = count(usage, "modelRequestCount") {
        return Some(ModelUsageSummary {
            source: ModelUsageSummarySource::Provider,
            model_request_count,
            input_tokens: count(usage, "inputTokens").unwrap_or(0),
            output_tokens: count(usage, "outputTokens").unwrap_or(0),
            total_tokens: count(usage, "totalTokens").unwrap_or(0),
            cache_read_tokens: count(usage, "cacheReadTokens").unwrap_or(0),
            cache_write_tokens: count(usage, "cacheWriteTokens").unwrap_or(0),
            reasoning_tokens: count(usage, "reasoningTokens").unwrap_or(0),
            web_fetch_requests: count(usage, "webFetchRequests").unwrap_or(0),
            web_search_requests: count(usage, "webSearchRequests").unwrap_or(0),
        });
    }

    let server_tool_use = record_field(usage, "serverToolUse");
    create_model_usage_summary(&[ModelUsage {
        cache_read_tokens: count(usage, "cacheReadTokens"),
        cache_write_tokens: count(usage, "cacheWriteTokens"),
        input_tokens: count(usage, "inputTokens"),
        output_tokens: count(usage, "outputTokens"),
        reasoning_tokens: count(usage, "reasoningTokens"),
        server_tool_use: Some(ModelServerToolUsage {
            web_fetch_requests: count(server_tool_use, "webFetchRequests"),
            web_search_requests: count(server_tool_use, "webSearchRequests"),
        }),
        total_tokens: count(usage, "totalTokens"),
    }])
}

/// The payload's `cacheStats` when it carries any figure.
pub fn cache_stats_from_payload(payload: &Map<String, Value>) -> Option<CacheStats> {
    let stats = record_field(payload, "cacheStats");
    if stats.is_empty() {
        return None;
    }
    let next = CacheStats {
        cached_messages: number_field(stats, "cachedMessages"),
        cache_read_tokens: number_field(stats, "cacheReadTokens"),
        last_cache_hit: boolean_field(stats, "lastCacheHit"),
        total_messages: number_field(stats, "totalMessages"),
    };
    let any = next.cached_messages.is_some()
        || next.cache_read_tokens.is_some()
        || next.last_cache_hit.is_some()
        || next.total_messages.is_some();
    any.then_some(next)
}

/// The error text of an error payload.
pub fn format_event_error(payload: &Map<String, Value>) -> String {
    let error = record_field(payload, "error");
    string_field(error, "message")
        .or_else(|| string_field(payload, "message"))
        .or_else(|| string_field(payload, "reason"))
        .unwrap_or("Unknown error")
        .to_string()
}

/// The provider, model and URL a model network event names.
pub fn model_network_request_target_from_payload(
    payload: &Map<String, Value>,
) -> ModelNetworkRequestTarget {
    let model = record_field(payload, "model");
    let provider_record = record_field(payload, "provider");
    let connection = record_field(payload, "connection");
    let provider = string_field(model, "providerId")
        .or_else(|| string_field(payload, "providerId"))
        .or_else(|| string_field(provider_record, "providerId"))
        .or_else(|| string_field(provider_record, "id"))
        .or_else(|| string_field(connection, "providerId"));
    let model_id = string_field(model, "modelId")
        .or_else(|| string_field(model, "model"))
        .or_else(|| string_field(model, "id"))
        .or_else(|| string_field(payload, "modelId"));
    let url = [payload, provider_record, connection]
        .into_iter()
        .flat_map(|record| {
            ["baseURL", "baseUrl", "url"]
                .into_iter()
                .map(move |key| (record, key))
        })
        .find_map(|(record, key)| string_url_field(record, key))
        .map(str::to_string)
        .unwrap_or_else(|| model_network_target_fallback(provider, model_id));

    ModelNetworkRequestTarget {
        model: model_id.map(str::to_string),
        provider: provider.map(str::to_string),
        url,
    }
}

fn valid_token_count(value: Option<f64>) -> Option<f64> {
    value.filter(|value| value.is_finite() && *value >= 0.0)
}

fn string_url_field<'a>(record: &'a Map<String, Value>, key: &str) -> Option<&'a str> {
    string_field(record, key).filter(|value| *value != "model")
}

fn model_network_target_fallback(provider: Option<&str>, model: Option<&str>) -> String {
    match (provider, model) {
        (Some(provider), Some(model)) => format!("{provider}/{model}"),
        _ => provider.or(model).unwrap_or("model").to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::state::as_record;
    use serde_json::json;

    #[test]
    fn payload_values_are_read_as_the_original() {
        let payload = json!({"usage": {"inputTokens": 10, "outputTokens": 5}});
        let usage = usage_from_payload(as_record(&payload)).expect("a usage");
        assert_eq!((usage.model_request_count, usage.total_tokens), (1, 15));
        assert_eq!(usage_from_payload(as_record(&json!({"usage": {}}))), None);
        assert_eq!(
            format_event_error(as_record(&json!({"error": {"message": ""}, "reason": "r"}))),
            "r"
        );
        assert_eq!(
            cache_stats_from_payload(as_record(&json!({"cacheStats": {"x": 1}}))),
            None
        );
        let target = model_network_request_target_from_payload(as_record(&json!({
            "providerId": "p", "modelId": "m", "url": "model"
        })));
        assert_eq!(target.url, "p/m");
    }
}
