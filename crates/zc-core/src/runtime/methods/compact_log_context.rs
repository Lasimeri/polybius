//! Port of `apps/zcode-cli/packages/core/src/runtime/methods/compact-log-context.ts` (23 lines).
//!
//! Rust shape: the original returns an object spread into a log context; here a JSON object
//! map, merged into the log fields by the caller. An `undefined` field of the original is
//! left out of the map (a log record drops it the same way).

use serde_json::{Map, Value, json};

use crate::compact::policy::AutoCompactDecision;

fn insert_optional(map: &mut Map<String, Value>, key: &str, value: Option<i64>) {
    if let Some(value) = value {
        map.insert(key.to_string(), json!(value));
    }
}

/// `autoCompactDecisionLogContext(decision)`.
pub fn auto_compact_decision_log_context(decision: &AutoCompactDecision) -> Map<String, Value> {
    let mut map = Map::new();
    map.insert("contextWindow".into(), json!(decision.context_window));
    map.insert(
        "effectiveContextWindow".into(),
        json!(decision.effective_context_window),
    );
    map.insert(
        "estimatedTokenCount".into(),
        json!(decision.estimated_token_count),
    );
    map.insert(
        "inputBudgetTokens".into(),
        json!(decision.effective_context_window),
    );
    insert_optional(&mut map, "maxOutputTokens", decision.max_output_tokens);
    map.insert(
        "modelContextBudgetStrategy".into(),
        serde_json::to_value(decision.model_context_budget_strategy).unwrap_or(Value::Null),
    );
    map.insert(
        "outputReserveTokens".into(),
        json!(decision.output_reserve_tokens),
    );
    insert_optional(
        &mut map,
        "providerBaseTokenCount",
        decision.provider_base_token_count,
    );
    insert_optional(
        &mut map,
        "providerCacheReadTokens",
        decision.provider_cache_read_tokens,
    );
    insert_optional(
        &mut map,
        "providerCacheWriteTokens",
        decision.provider_cache_write_tokens,
    );
    insert_optional(
        &mut map,
        "providerContextUsageTokenCount",
        decision.provider_context_usage_token_count,
    );
    insert_optional(
        &mut map,
        "providerIncrementalTokenCount",
        decision.provider_incremental_token_count,
    );
    insert_optional(
        &mut map,
        "providerOutputTokens",
        decision.provider_output_tokens,
    );
    map.insert("threshold".into(), json!(decision.threshold));
    map.insert("thresholdPercent".into(), json!(decision.threshold_percent));
    map.insert("tokenCount".into(), json!(decision.token_count));
    map.insert("tokenSource".into(), json!(decision.token_source.as_str()));
    map
}
