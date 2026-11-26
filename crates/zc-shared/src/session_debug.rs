//! Port of `packages/shared/src/session-debug.ts`: the per-session debug snapshot (model rounds,
//! network entries, cache statistics).
//!
//! Counts are finite non-negative JavaScript numbers (`f64`, written the JavaScript way);
//! `count.nullable().optional()` is a `zc_json::Maybe<serde_json::Number>`. Header records are
//! key-order-preserving maps.

use serde::{Deserialize, Serialize};
use serde_json::{Map, Number, Value};
use zc_json::Maybe;
use zc_schema::Schema;
use zc_schema::schema::{array, boolean, enum_, number, object, record, string};

use crate::zcode_task_types_core::{js_number, js_number_opt};

/// The bounds of a debug snapshot (`SESSION_DEBUG_LIMITS`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SessionDebugLimits {
    /// The most rounds kept.
    pub rounds: usize,
    /// The most network entries kept.
    pub network: usize,
    /// The size of the deduplication window.
    pub dedupe: usize,
}

/// `{ rounds: 200, network: 100, dedupe: 2000 }`.
pub const SESSION_DEBUG_LIMITS: SessionDebugLimits = SessionDebugLimits {
    rounds: 200,
    network: 100,
    dedupe: 2000,
};

/// The parameters of the debug snapshot request.
pub fn session_debug_params_schema() -> Schema {
    object([("sessionId", string().min(1))]).strict()
}

fn count() -> Schema {
    number().finite().nonnegative()
}

fn debug_usage_schema() -> Schema {
    object([
        ("inputTokens", count().optional()),
        ("outputTokens", count().optional()),
        ("totalTokens", count().optional()),
        ("reasoningTokens", count().optional()),
        ("cachedInputTokens", count().optional()),
        ("cachedWriteInputTokens", count().optional()),
    ])
    .strict()
}

/// One model round.
pub fn session_debug_round_schema() -> Schema {
    object([
        ("eventKey", string()),
        ("requestId", string()),
        ("requestIndex", count()),
        ("recordedAt", count()),
        ("usage", debug_usage_schema()),
        ("hitRate", count().nullable()),
        ("generationDurationMs", count().nullable()),
        ("tokensPerSecond", count().nullable()),
        // Duration and throughput of prefill (TTFT: the prompt processing before the first
        // token): inputTokens / prefill seconds. inputTokens includes cache reads, so with cache
        // hits it is the "effective prefill throughput". Optional: snapshots of older servers
        // lack both fields and strict validation must let them through (the whole round then
        // shows no speed), or every round fails validation in mixed deployments.
        ("prefillDurationMs", count().nullable().optional()),
        ("prefillTokensPerSecond", count().nullable().optional()),
    ])
    .strict()
}

/// One network entry.
pub fn session_debug_network_entry_schema() -> Schema {
    object([
        ("eventKey", string()),
        ("traceId", string()),
        ("recordedAt", count()),
        (
            "statusType",
            enum_(&[
                "model_request_started",
                "model_request_completed",
                "model_request_failed",
                "model_retry_scheduled",
                "model_stream_stalled",
            ]),
        ),
        ("requestId", string().optional()),
        ("providerId", string().optional()),
        ("modelId", string().optional()),
        ("providerKind", string().optional()),
        ("transport", string().optional()),
        ("baseURL", string().optional()),
        ("querySource", string().optional()),
        ("queryId", string().optional()),
        ("timestamp", string().optional()),
        ("attempt", count().optional()),
        ("maxAttempts", count().optional()),
        ("nextAttempt", count().optional()),
        ("retryable", boolean().optional()),
        ("statusCode", count().optional()),
        ("durationMs", count().optional()),
        ("delayMs", count().optional()),
        ("idleMs", count().optional()),
        ("timeoutMs", count().optional()),
        ("reason", string().optional()),
        ("message", string().optional()),
        ("requestHeaders", record(string(), string())),
        ("responseHeaders", record(string(), string())),
        ("requestHeaderCount", count()),
        ("responseHeaderCount", count()),
    ])
    .strict()
}

/// The whole snapshot.
pub fn session_debug_snapshot_schema() -> Schema {
    object([
        ("sessionId", string()),
        (
            "rounds",
            array(session_debug_round_schema()).max(SESSION_DEBUG_LIMITS.rounds),
        ),
        (
            "networkEntries",
            array(session_debug_network_entry_schema()).max(SESSION_DEBUG_LIMITS.network),
        ),
        (
            "cache",
            object([
                ("hitRateRequestCount", count()),
                ("totalInputTokens", count()),
                ("totalCacheReadTokens", count()),
                ("hitRate", count().nullable()),
            ])
            .strict()
            .nullable(),
        ),
    ])
    .strict()
}

/// Token usage of a round.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct SessionDebugUsage {
    /// Input tokens.
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        with = "js_number_opt"
    )]
    pub input_tokens: Option<f64>,
    /// Output tokens.
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        with = "js_number_opt"
    )]
    pub output_tokens: Option<f64>,
    /// Total tokens.
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        with = "js_number_opt"
    )]
    pub total_tokens: Option<f64>,
    /// Reasoning tokens.
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        with = "js_number_opt"
    )]
    pub reasoning_tokens: Option<f64>,
    /// Cached input tokens.
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        with = "js_number_opt"
    )]
    pub cached_input_tokens: Option<f64>,
    /// Cache-write input tokens.
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        with = "js_number_opt"
    )]
    pub cached_write_input_tokens: Option<f64>,
}

/// The type of [`session_debug_round_schema`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct SessionDebugRound {
    /// The event key.
    pub event_key: String,
    /// The request id.
    pub request_id: String,
    /// The request index.
    #[serde(with = "js_number")]
    pub request_index: f64,
    /// When it was recorded.
    #[serde(with = "js_number")]
    pub recorded_at: f64,
    /// The token usage.
    pub usage: SessionDebugUsage,
    /// The cache hit rate.
    #[serde(with = "js_number_opt")]
    pub hit_rate: Option<f64>,
    /// The generation duration.
    #[serde(with = "js_number_opt")]
    pub generation_duration_ms: Option<f64>,
    /// The output throughput.
    #[serde(with = "js_number_opt")]
    pub tokens_per_second: Option<f64>,
    /// The prefill duration.
    #[serde(default, skip_serializing_if = "Maybe::is_absent")]
    pub prefill_duration_ms: Maybe<Number>,
    /// The prefill throughput.
    #[serde(default, skip_serializing_if = "Maybe::is_absent")]
    pub prefill_tokens_per_second: Maybe<Number>,
}

/// The status of a network entry.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SessionDebugNetworkStatusType {
    /// `"model_request_started"`
    ModelRequestStarted,
    /// `"model_request_completed"`
    ModelRequestCompleted,
    /// `"model_request_failed"`
    ModelRequestFailed,
    /// `"model_retry_scheduled"`
    ModelRetryScheduled,
    /// `"model_stream_stalled"`
    ModelStreamStalled,
}

/// The type of [`session_debug_network_entry_schema`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct SessionDebugNetworkEntry {
    /// The event key.
    pub event_key: String,
    /// The trace id.
    pub trace_id: String,
    /// When it was recorded.
    #[serde(with = "js_number")]
    pub recorded_at: f64,
    /// The status.
    pub status_type: SessionDebugNetworkStatusType,
    /// The request id.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub request_id: Option<String>,
    /// The provider.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub provider_id: Option<String>,
    /// The model.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model_id: Option<String>,
    /// The provider kind.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub provider_kind: Option<String>,
    /// The transport.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub transport: Option<String>,
    /// The base URL.
    #[serde(rename = "baseURL", default, skip_serializing_if = "Option::is_none")]
    pub base_url: Option<String>,
    /// The query source.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub query_source: Option<String>,
    /// The query id.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub query_id: Option<String>,
    /// The timestamp text.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub timestamp: Option<String>,
    /// The attempt.
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        with = "js_number_opt"
    )]
    pub attempt: Option<f64>,
    /// The most attempts.
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        with = "js_number_opt"
    )]
    pub max_attempts: Option<f64>,
    /// The next attempt.
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        with = "js_number_opt"
    )]
    pub next_attempt: Option<f64>,
    /// Whether the failure is retryable.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub retryable: Option<bool>,
    /// The HTTP status.
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        with = "js_number_opt"
    )]
    pub status_code: Option<f64>,
    /// The duration.
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        with = "js_number_opt"
    )]
    pub duration_ms: Option<f64>,
    /// The retry delay.
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        with = "js_number_opt"
    )]
    pub delay_ms: Option<f64>,
    /// The idle time of a stalled stream.
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        with = "js_number_opt"
    )]
    pub idle_ms: Option<f64>,
    /// The timeout.
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        with = "js_number_opt"
    )]
    pub timeout_ms: Option<f64>,
    /// The reason.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
    /// The message.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub message: Option<String>,
    /// The request headers.
    pub request_headers: Map<String, Value>,
    /// The response headers.
    pub response_headers: Map<String, Value>,
    /// The number of request headers.
    #[serde(with = "js_number")]
    pub request_header_count: f64,
    /// The number of response headers.
    #[serde(with = "js_number")]
    pub response_header_count: f64,
}

/// The cache statistics of a snapshot.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct SessionDebugCache {
    /// The requests counted for the hit rate.
    #[serde(with = "js_number")]
    pub hit_rate_request_count: f64,
    /// The total input tokens.
    #[serde(with = "js_number")]
    pub total_input_tokens: f64,
    /// The total cache-read tokens.
    #[serde(with = "js_number")]
    pub total_cache_read_tokens: f64,
    /// The hit rate.
    #[serde(with = "js_number_opt")]
    pub hit_rate: Option<f64>,
}

/// The type of [`session_debug_snapshot_schema`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct SessionDebugSnapshot {
    /// The session.
    pub session_id: String,
    /// The rounds.
    pub rounds: Vec<SessionDebugRound>,
    /// The network entries.
    pub network_entries: Vec<SessionDebugNetworkEntry>,
    /// The cache statistics.
    pub cache: Option<SessionDebugCache>,
}

/// Output tokens over the time from the first output to the end of the request (one source);
/// an unknown value must not be replaced by the total request time.
pub fn calculate_output_tps(
    output_tokens: Option<f64>,
    generation_duration_ms: Option<f64>,
) -> Option<f64> {
    let output_tokens = output_tokens.filter(|tokens| tokens.is_finite() && *tokens >= 0.0)?;
    let duration = generation_duration_ms.filter(|ms| ms.is_finite() && *ms > 0.0)?;
    let tps = output_tokens * 1000.0 / duration;
    tps.is_finite().then_some(tps)
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn output_tps_needs_known_values() {
        assert_eq!(calculate_output_tps(Some(500.0), Some(2000.0)), Some(250.0));
        assert_eq!(calculate_output_tps(None, Some(2000.0)), None);
        assert_eq!(calculate_output_tps(Some(-1.0), Some(2000.0)), None);
        assert_eq!(calculate_output_tps(Some(5.0), Some(0.0)), None);
        assert_eq!(calculate_output_tps(Some(5.0), None), None);
        assert_eq!(calculate_output_tps(Some(f64::MAX), Some(1e-300)), None);
    }

    #[test]
    fn snapshot_round_trips_old_and_new_rounds() {
        let value = json!({
            "sessionId": "s",
            "rounds": [
                {"eventKey": "e1", "requestId": "r1", "requestIndex": 0, "recordedAt": 10,
                 "usage": {"inputTokens": 100, "outputTokens": 20}, "hitRate": 0.5,
                 "generationDurationMs": null, "tokensPerSecond": 12.5},
                {"eventKey": "e2", "requestId": "r2", "requestIndex": 1, "recordedAt": 11,
                 "usage": {}, "hitRate": null, "generationDurationMs": 100,
                 "tokensPerSecond": null, "prefillDurationMs": null,
                 "prefillTokensPerSecond": 900.25}
            ],
            "networkEntries": [
                {"eventKey": "n", "traceId": "t", "recordedAt": 3,
                 "statusType": "model_retry_scheduled", "baseURL": "https://api",
                 "attempt": 1, "requestHeaders": {"b": "1", "a": "2"}, "responseHeaders": {},
                 "requestHeaderCount": 2, "responseHeaderCount": 0}
            ],
            "cache": {"hitRateRequestCount": 1, "totalInputTokens": 100,
                      "totalCacheReadTokens": 50, "hitRate": 0.5}
        });
        let parsed = session_debug_snapshot_schema()
            .parse(&value)
            .expect("accepted");
        let typed: SessionDebugSnapshot = zc_schema::typed::from_value(parsed).expect("typed");
        assert_eq!(typed.rounds[1].prefill_duration_ms, Maybe::Null);
        assert_eq!(typed.rounds[0].prefill_duration_ms, Maybe::Absent);
        assert_eq!(
            zc_json::stringify::to_string(&serde_json::to_value(&typed).expect("serializes")),
            zc_json::stringify::to_string(&value)
        );
        assert!(
            !session_debug_params_schema()
                .safe_parse(&json!({"sessionId": "s", "x": 1}))
                .success
        );
    }
}
