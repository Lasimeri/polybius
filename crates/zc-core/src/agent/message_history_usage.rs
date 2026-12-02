//! Port of `apps/zcode-cli/packages/core/src/agent/message-history-usage.ts` (64 lines): the
//! token-usage baseline of a persisted assistant message.
//!
//! The contracts' `TokenUsageInfo` holds integers, so the original's `Number.isFinite` and
//! `Math.floor` steps are the identity here; the integer checks keep their order.

use serde::{Deserialize, Serialize};
use zc_contracts::interfaces::session_store_port::TokenUsageInfo;

/// `PersistedTokenUsageBaseline`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PersistedTokenUsageBaseline {
    /// Cache read tokens.
    pub cache_read_tokens: i64,
    /// Cache write tokens.
    pub cache_write_tokens: i64,
    /// The tokens the context window holds after the message, when the usage proves it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub context_usage_tokens: Option<i64>,
    /// Input tokens.
    pub input_tokens: i64,
    /// Output tokens.
    pub output_tokens: i64,
}

/// `persistedTokenUsageBaseline(tokens)`: `None` without tokens or without a positive input
/// window.
pub fn persisted_token_usage_baseline(
    tokens: Option<&TokenUsageInfo>,
) -> Option<PersistedTokenUsageBaseline> {
    let tokens = tokens?;
    let input_tokens = persisted_input_window_tokens(tokens)?;
    if input_tokens <= 0 {
        return None;
    }

    let output_tokens = positive_integer(Some(tokens.output)).unwrap_or(0);
    let cache_read_tokens = non_negative_integer(Some(tokens.cache.read)).unwrap_or(0);
    let cache_write_tokens = non_negative_integer(Some(tokens.cache.write)).unwrap_or(0);
    let total_tokens = positive_integer(tokens.total);
    // A historical TokenUsageInfo normalizes a missing provider outputTokens to 0. Without a
    // usable total, 0 cannot prove that the usage covers the assistant, so the assistant is
    // left to the local estimate.
    let context_usage_tokens = if output_tokens > 0 {
        Some(input_tokens + output_tokens)
    } else {
        total_tokens.filter(|total| *total >= input_tokens)
    };

    Some(PersistedTokenUsageBaseline {
        cache_read_tokens,
        cache_write_tokens,
        context_usage_tokens,
        input_tokens,
        output_tokens,
    })
}

fn persisted_input_window_tokens(tokens: &TokenUsageInfo) -> Option<i64> {
    if let Some(input_tokens) = positive_integer(Some(tokens.input)) {
        return Some(input_tokens);
    }

    if let Some(total_tokens) = positive_integer(tokens.total) {
        return Some(0.max(total_tokens - non_negative_integer(Some(tokens.output)).unwrap_or(0)));
    }

    let cache_tokens = non_negative_integer(Some(tokens.cache.read)).unwrap_or(0)
        + non_negative_integer(Some(tokens.cache.write)).unwrap_or(0);
    if cache_tokens > 0 {
        Some(cache_tokens)
    } else {
        None
    }
}

fn positive_integer(value: Option<i64>) -> Option<i64> {
    value.filter(|integer| *integer > 0)
}

fn non_negative_integer(value: Option<i64>) -> Option<i64> {
    value.filter(|integer| *integer >= 0)
}

#[cfg(test)]
mod tests {
    use super::*;

    // Pinned by lanes/t5/substrate_probe.ts ("usage").
    #[test]
    fn baselines_are_the_original() {
        let cases: [&str; 8] = [
            "null",
            r#"{"input":100,"output":20,"reasoning":0,"cache":{"read":5,"write":1}}"#,
            r#"{"input":0,"output":0,"reasoning":0,"cache":{"read":0,"write":0}}"#,
            r#"{"total":150,"input":0,"output":30,"reasoning":0,"cache":{"read":0,"write":0}}"#,
            r#"{"total":150,"input":100,"output":0,"reasoning":0,"cache":{"read":3,"write":4}}"#,
            r#"{"total":90,"input":100,"output":0,"reasoning":0,"cache":{"read":0,"write":0}}"#,
            r#"{"input":0,"output":0,"reasoning":0,"cache":{"read":7,"write":2}}"#,
            r#"{"total":10,"input":0,"output":40,"reasoning":0,"cache":{"read":0,"write":0}}"#,
        ];
        let baselines: Vec<Option<PersistedTokenUsageBaseline>> = cases
            .iter()
            .map(|case| {
                let tokens: Option<TokenUsageInfo> = serde_json::from_str(case).unwrap();
                persisted_token_usage_baseline(tokens.as_ref())
            })
            .collect();
        assert_eq!(
            serde_json::to_string(&baselines).unwrap(),
            r#"[null,{"cacheReadTokens":5,"cacheWriteTokens":1,"contextUsageTokens":120,"inputTokens":100,"outputTokens":20},null,{"cacheReadTokens":0,"cacheWriteTokens":0,"contextUsageTokens":150,"inputTokens":120,"outputTokens":30},{"cacheReadTokens":3,"cacheWriteTokens":4,"contextUsageTokens":150,"inputTokens":100,"outputTokens":0},{"cacheReadTokens":0,"cacheWriteTokens":0,"inputTokens":100,"outputTokens":0},{"cacheReadTokens":7,"cacheWriteTokens":2,"inputTokens":9,"outputTokens":0},null]"#
        );
    }
}
