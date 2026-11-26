//! `LanguageModelUsage` of `ai` 6.0.193 (`src/types/usage.ts`): the flat usage shape callers read
//! (`inputTokens`, `inputTokenDetails.cacheReadTokens`, `outputTokenDetails.reasoningTokens`,
//! `totalTokens`, `raw`, ...), `asLanguageModelUsage` from the provider's nested [`Usage`],
//! `addLanguageModelUsage` for step totals and `createNullLanguageModelUsage`.
//!
//! An absent count is `None` (`undefined`); `addTokenCounts` keeps `undefined + undefined` as
//! `undefined` and treats one missing side as 0, exactly like the SDK.

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::types::Usage;

/// `inputTokenDetails`.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct InputTokenDetails {
    /// Input tokens not read from a cache.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub no_cache_tokens: Option<i64>,
    /// Input tokens read from a cache.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cache_read_tokens: Option<i64>,
    /// Input tokens written to a cache.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cache_write_tokens: Option<i64>,
}

/// `outputTokenDetails`.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OutputTokenDetails {
    /// Text tokens.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub text_tokens: Option<i64>,
    /// Reasoning tokens.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reasoning_tokens: Option<i64>,
}

/// `LanguageModelUsage`.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LanguageModelUsage {
    /// All input tokens.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub input_tokens: Option<i64>,
    /// Details of the input tokens.
    #[serde(default)]
    pub input_token_details: InputTokenDetails,
    /// All output tokens.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub output_tokens: Option<i64>,
    /// Details of the output tokens.
    #[serde(default)]
    pub output_token_details: OutputTokenDetails,
    /// Input plus output tokens.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub total_tokens: Option<i64>,
    /// The provider's raw usage (only on a single step's usage).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub raw: Option<Value>,
    /// Deprecated alias of `outputTokenDetails.reasoningTokens`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reasoning_tokens: Option<i64>,
    /// Deprecated alias of `inputTokenDetails.cacheReadTokens`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cached_input_tokens: Option<i64>,
}

/// `addTokenCounts`.
pub fn add_token_counts(a: Option<i64>, b: Option<i64>) -> Option<i64> {
    match (a, b) {
        (None, None) => None,
        (a, b) => Some(a.unwrap_or(0) + b.unwrap_or(0)),
    }
}

/// `asLanguageModelUsage`.
pub fn as_language_model_usage(usage: &Usage) -> LanguageModelUsage {
    LanguageModelUsage {
        input_tokens: usage.input_tokens.total,
        input_token_details: InputTokenDetails {
            no_cache_tokens: usage.input_tokens.no_cache,
            cache_read_tokens: usage.input_tokens.cache_read,
            cache_write_tokens: usage.input_tokens.cache_write,
        },
        output_tokens: usage.output_tokens.total,
        output_token_details: OutputTokenDetails {
            text_tokens: usage.output_tokens.text,
            reasoning_tokens: usage.output_tokens.reasoning,
        },
        total_tokens: add_token_counts(usage.input_tokens.total, usage.output_tokens.total),
        raw: usage.raw.clone(),
        reasoning_tokens: usage.output_tokens.reasoning,
        cached_input_tokens: usage.input_tokens.cache_read,
    }
}

/// `createNullLanguageModelUsage`.
pub fn create_null_language_model_usage() -> LanguageModelUsage {
    LanguageModelUsage::default()
}

/// `addLanguageModelUsage` (the sum has no `raw`).
pub fn add_language_model_usage(
    a: &LanguageModelUsage,
    b: &LanguageModelUsage,
) -> LanguageModelUsage {
    LanguageModelUsage {
        input_tokens: add_token_counts(a.input_tokens, b.input_tokens),
        input_token_details: InputTokenDetails {
            no_cache_tokens: add_token_counts(
                a.input_token_details.no_cache_tokens,
                b.input_token_details.no_cache_tokens,
            ),
            cache_read_tokens: add_token_counts(
                a.input_token_details.cache_read_tokens,
                b.input_token_details.cache_read_tokens,
            ),
            cache_write_tokens: add_token_counts(
                a.input_token_details.cache_write_tokens,
                b.input_token_details.cache_write_tokens,
            ),
        },
        output_tokens: add_token_counts(a.output_tokens, b.output_tokens),
        output_token_details: OutputTokenDetails {
            text_tokens: add_token_counts(
                a.output_token_details.text_tokens,
                b.output_token_details.text_tokens,
            ),
            reasoning_tokens: add_token_counts(
                a.output_token_details.reasoning_tokens,
                b.output_token_details.reasoning_tokens,
            ),
        },
        total_tokens: add_token_counts(a.total_tokens, b.total_tokens),
        raw: None,
        reasoning_tokens: add_token_counts(a.reasoning_tokens, b.reasoning_tokens),
        cached_input_tokens: add_token_counts(a.cached_input_tokens, b.cached_input_tokens),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::types::{InputTokens, OutputTokens};
    use serde_json::json;

    fn usage(input: Option<i64>, output: Option<i64>) -> Usage {
        Usage {
            input_tokens: InputTokens {
                total: input,
                no_cache: input,
                cache_read: Some(0),
                cache_write: None,
            },
            output_tokens: OutputTokens {
                total: output,
                text: output,
                reasoning: Some(0),
            },
            raw: Some(json!({"prompt_tokens": input})),
        }
    }

    #[test]
    fn as_usage_flattens_and_totals() {
        let flat = as_language_model_usage(&usage(Some(10), Some(3)));
        assert_eq!(
            zc_json::stringify::to_string(&serde_json::to_value(&flat).expect("serializes")),
            r#"{"inputTokens":10,"inputTokenDetails":{"noCacheTokens":10,"cacheReadTokens":0},"outputTokens":3,"outputTokenDetails":{"textTokens":3,"reasoningTokens":0},"totalTokens":13,"raw":{"prompt_tokens":10},"reasoningTokens":0,"cachedInputTokens":0}"#
        );
    }

    #[test]
    fn adding_keeps_undefined_and_drops_raw() {
        let total = add_language_model_usage(
            &create_null_language_model_usage(),
            &as_language_model_usage(&usage(Some(10), None)),
        );
        assert_eq!(total.input_tokens, Some(10));
        assert_eq!(total.output_tokens, None);
        assert_eq!(total.total_tokens, Some(10));
        assert_eq!(total.raw, None);
        assert_eq!(add_token_counts(None, None), None);
        assert_eq!(add_token_counts(Some(2), None), Some(2));
    }
}
