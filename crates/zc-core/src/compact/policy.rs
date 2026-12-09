//! Port of `apps/zcode-cli/packages/core/src/compact/policy.ts`: when a conversation is compacted
//! automatically (the window, the output reserve, the threshold and the decision).
//!
//! Differences: token counts and window sizes are integers (`i64`); `positiveInt` keeps its
//! rule for them (a negative value is absent, a non-finite or fractional value cannot occur).
//! The `microcompact` key is the policy of `microcompact.rs`; nothing here reads it.

use zc_shared::zcode_protocol::{
    DEFAULT_ZCODE_MODEL_CONTEXT_BUDGET_STRATEGY, ZCodeModelContextBudgetStrategy,
};

use super::manual::{CompactModelMessage, estimate_message_tokens, has_enough_messages_to_compact};
use super::microcompact::LocalMicrocompactPolicyConfig;

/// The window assumed when the model does not report one.
pub const DEFAULT_COMPACT_CONTEXT_WINDOW: i64 = 200_000;
/// A normal request's default output target is 32K; automatic compaction reserves the same
/// target, otherwise the request budget and the compaction window would follow two constants.
pub const DEFAULT_AUTOCOMPACT_OUTPUT_RESERVE_TOKENS: i64 = 32_000;
/// The largest output reserve automatic compaction takes from the window.
pub const PREFLIGHT_AUTOCOMPACT_OUTPUT_RESERVE_TOKENS: i64 = 21_000;
/// The output limit of the summary request.
pub const MAX_OUTPUT_TOKENS_FOR_SUMMARY: i64 = 20_000;
/// The distance of the threshold below the effective window.
pub const AUTOCOMPACT_BUFFER_TOKENS: i64 = 13_000;
/// The threshold percent every decision reports (the old percent override has no effect).
pub const DEFAULT_AUTOCOMPACT_THRESHOLD_PERCENT: i64 = 100;
/// Automatic compaction stops after this many failures in a row (the circuit breaker).
pub const MAX_CONSECUTIVE_AUTOCOMPACT_FAILURES: i64 = 3;

/// `AutoCompactPolicyConfig`.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct AutoCompactPolicyConfig {
    /// `false` turns automatic compaction off.
    pub enabled: Option<bool>,
    /// The model's window.
    pub context_window: Option<i64>,
    /// The output limit of a normal request.
    pub max_output_tokens: Option<i64>,
    /// Accepted and ignored: every decision reports the shared default strategy.
    pub model_context_budget_strategy: Option<ZCodeModelContextBudgetStrategy>,
    /// Accepted and unused, as in the TypeScript.
    pub summary_reserve_tokens: Option<i64>,
    /// The distance of the threshold below the effective window.
    pub buffer_tokens: Option<i64>,
    /// Accepted and unused, as in the TypeScript.
    pub threshold_percent_override: Option<i64>,
    /// The circuit breaker's limit.
    pub max_consecutive_failures: Option<i64>,
    /// `microcompact`: the local microcompaction policy (`microcompact.rs`).
    pub microcompact: Option<LocalMicrocompactPolicyConfig>,
}

/// `AutoCompactTokenSource`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AutoCompactTokenSource {
    /// `"estimate"`: characters / 3 over the messages.
    Estimate,
    /// `"provider_usage"`: the latest answer's usage plus an estimate of what follows it.
    ProviderUsage,
}

impl AutoCompactTokenSource {
    /// The wire string.
    pub fn as_str(self) -> &'static str {
        match self {
            AutoCompactTokenSource::Estimate => "estimate",
            AutoCompactTokenSource::ProviderUsage => "provider_usage",
        }
    }
}

/// `AutoCompactTokenOverride` (its `source` is always `provider_usage`).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct AutoCompactTokenOverride {
    /// The usage the count starts from.
    pub base_token_count: Option<i64>,
    /// Cache reads of that usage.
    pub cache_read_tokens: Option<i64>,
    /// Cache writes of that usage.
    pub cache_write_tokens: Option<i64>,
    /// Input plus output of that usage, when known.
    pub context_usage_token_count: Option<i64>,
    /// The estimate of the messages after that answer.
    pub incremental_token_count: Option<i64>,
    /// The output of that usage.
    pub output_tokens: Option<i64>,
    /// The count the decision compares.
    pub token_count: i64,
}

/// `AutoCompactDecision["reason"]`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AutoCompactDecisionReason {
    /// `"disabled"`.
    Disabled,
    /// `"not_enough_messages"`.
    NotEnoughMessages,
    /// `"circuit_breaker"`.
    CircuitBreaker,
    /// `"below_threshold"`.
    BelowThreshold,
    /// `"above_threshold"`.
    AboveThreshold,
}

impl AutoCompactDecisionReason {
    /// The wire string.
    pub fn as_str(self) -> &'static str {
        match self {
            AutoCompactDecisionReason::Disabled => "disabled",
            AutoCompactDecisionReason::NotEnoughMessages => "not_enough_messages",
            AutoCompactDecisionReason::CircuitBreaker => "circuit_breaker",
            AutoCompactDecisionReason::BelowThreshold => "below_threshold",
            AutoCompactDecisionReason::AboveThreshold => "above_threshold",
        }
    }
}

/// `AutoCompactDecision`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AutoCompactDecision {
    /// Compact now.
    pub should_compact: bool,
    /// The count compared with the threshold.
    pub token_count: i64,
    /// Where `token_count` comes from.
    pub token_source: AutoCompactTokenSource,
    /// The estimate of all messages.
    pub estimated_token_count: i64,
    /// From the override.
    pub provider_cache_read_tokens: Option<i64>,
    /// From the override.
    pub provider_cache_write_tokens: Option<i64>,
    /// From the override.
    pub provider_base_token_count: Option<i64>,
    /// From the override.
    pub provider_context_usage_token_count: Option<i64>,
    /// From the override.
    pub provider_incremental_token_count: Option<i64>,
    /// From the override.
    pub provider_output_tokens: Option<i64>,
    /// The threshold.
    pub threshold: i64,
    /// The window.
    pub context_window: i64,
    /// The window minus the output reserve.
    pub effective_context_window: i64,
    /// The configured output limit.
    pub max_output_tokens: Option<i64>,
    /// Always the shared default strategy.
    pub model_context_budget_strategy: ZCodeModelContextBudgetStrategy,
    /// The output reserve taken from the window.
    pub output_reserve_tokens: i64,
    /// Always [`DEFAULT_AUTOCOMPACT_THRESHOLD_PERCENT`].
    pub threshold_percent: i64,
    /// Why.
    pub reason: AutoCompactDecisionReason,
}

/// `getEffectiveContextWindowSize`: the provider's window is shared by input and output;
/// automatic compaction can only free the input side, so the output the model may write is
/// taken off the window first.
pub fn get_effective_context_window_size(config: &AutoCompactPolicyConfig) -> i64 {
    let context_window =
        positive_int(config.context_window).unwrap_or(DEFAULT_COMPACT_CONTEXT_WINDOW);
    let reserve = get_auto_compact_output_reserve_tokens(config).min(context_window);
    (context_window - reserve).max(0)
}

/// `getAutoCompactOutputReserveTokens`: the output limit (32,000 when unknown), at most 21,000.
pub fn get_auto_compact_output_reserve_tokens(config: &AutoCompactPolicyConfig) -> i64 {
    positive_int(config.max_output_tokens)
        .unwrap_or(DEFAULT_AUTOCOMPACT_OUTPUT_RESERVE_TOKENS)
        .min(PREFLIGHT_AUTOCOMPACT_OUTPUT_RESERVE_TOKENS)
}

/// `getAutoCompactThreshold`: the effective window minus the buffer, at least 0.
pub fn get_auto_compact_threshold(config: &AutoCompactPolicyConfig) -> i64 {
    let effective_context_window = get_effective_context_window_size(config);
    let buffer = positive_int(config.buffer_tokens).unwrap_or(AUTOCOMPACT_BUFFER_TOKENS);
    (effective_context_window - buffer).max(0)
}

/// `shouldAutoCompact`: disabled, then enough messages, then the circuit breaker, then the
/// threshold (a count equal to it compacts).
pub fn should_auto_compact(
    messages: &[CompactModelMessage],
    config: Option<&AutoCompactPolicyConfig>,
    consecutive_failures: Option<i64>,
    token_override: Option<&AutoCompactTokenOverride>,
) -> AutoCompactDecision {
    let default_config = AutoCompactPolicyConfig::default();
    let config = config.unwrap_or(&default_config);
    let context_window =
        positive_int(config.context_window).unwrap_or(DEFAULT_COMPACT_CONTEXT_WINDOW);
    let effective_context_window = get_effective_context_window_size(config);
    let output_reserve_tokens = get_auto_compact_output_reserve_tokens(config).min(context_window);
    let threshold = get_auto_compact_threshold(config);
    let estimated_token_count = estimate_message_tokens(messages);
    let token_count = token_override.map_or(estimated_token_count, |o| o.token_count);
    let token_source = if token_override.is_some() {
        AutoCompactTokenSource::ProviderUsage
    } else {
        AutoCompactTokenSource::Estimate
    };
    let decision = |should_compact: bool, reason: AutoCompactDecisionReason| AutoCompactDecision {
        should_compact,
        token_count,
        token_source,
        estimated_token_count,
        provider_cache_read_tokens: token_override.and_then(|o| o.cache_read_tokens),
        provider_cache_write_tokens: token_override.and_then(|o| o.cache_write_tokens),
        provider_base_token_count: token_override.and_then(|o| o.base_token_count),
        provider_context_usage_token_count: token_override
            .and_then(|o| o.context_usage_token_count),
        provider_incremental_token_count: token_override.and_then(|o| o.incremental_token_count),
        provider_output_tokens: token_override.and_then(|o| o.output_tokens),
        threshold,
        context_window,
        effective_context_window,
        max_output_tokens: positive_int(config.max_output_tokens),
        model_context_budget_strategy: DEFAULT_ZCODE_MODEL_CONTEXT_BUDGET_STRATEGY,
        output_reserve_tokens,
        threshold_percent: DEFAULT_AUTOCOMPACT_THRESHOLD_PERCENT,
        reason,
    };

    if config.enabled == Some(false) {
        return decision(false, AutoCompactDecisionReason::Disabled);
    }
    if !has_enough_messages_to_compact(messages) {
        return decision(false, AutoCompactDecisionReason::NotEnoughMessages);
    }
    let max_failures = positive_int(config.max_consecutive_failures)
        .unwrap_or(MAX_CONSECUTIVE_AUTOCOMPACT_FAILURES);
    if consecutive_failures.unwrap_or(0) >= max_failures {
        return decision(false, AutoCompactDecisionReason::CircuitBreaker);
    }
    if token_count < threshold {
        return decision(false, AutoCompactDecisionReason::BelowThreshold);
    }
    decision(true, AutoCompactDecisionReason::AboveThreshold)
}

fn positive_int(value: Option<i64>) -> Option<i64> {
    value.filter(|value| *value >= 0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use zc_contracts::model::index::{
        ModelMessageContent, ModelMessageContentBlock, ModelReasoningContentBlock,
    };

    fn config(window: Option<i64>, output: Option<i64>) -> AutoCompactPolicyConfig {
        AutoCompactPolicyConfig {
            context_window: window,
            max_output_tokens: output,
            ..AutoCompactPolicyConfig::default()
        }
    }

    fn text(role: &str, text: &str) -> CompactModelMessage {
        CompactModelMessage {
            role: role.to_string(),
            content: ModelMessageContent::Text(text.to_string()),
            tool_calls: None,
        }
    }

    /// lanes/t2/compact_probe.ts `P.threshold.*` (effective, reserve, threshold) plus the
    /// original's compact-policy.test.ts cases.
    #[test]
    fn thresholds_equal_the_original() {
        let cases = [
            (
                "w204800",
                config(Some(204_800), None),
                183_800,
                21_000,
                170_800,
            ),
            (
                "w204800.out4096",
                config(Some(204_800), Some(4096)),
                200_704,
                4096,
                187_704,
            ),
            (
                "w204800.out32000",
                config(Some(204_800), Some(32_000)),
                183_800,
                21_000,
                170_800,
            ),
            ("unknown", config(None, None), 179_000, 21_000, 166_000),
            ("w8192", config(Some(8192), None), 0, 21_000, 0),
            (
                "w1e6.out1e6",
                config(Some(1_000_000), Some(1_000_000)),
                979_000,
                21_000,
                966_000,
            ),
            (
                "test.16000",
                config(Some(200_000), Some(16_000)),
                184_000,
                16_000,
                171_000,
            ),
            (
                "test.8000",
                config(Some(200_000), Some(8_000)),
                192_000,
                8_000,
                179_000,
            ),
            (
                "test.128k.64k",
                config(Some(128_000), Some(64_000)),
                107_000,
                21_000,
                94_000,
            ),
            (
                "test.128k.16k",
                config(Some(128_000), Some(16_000)),
                112_000,
                16_000,
                99_000,
            ),
        ];
        for (name, config, effective, reserve, threshold) in cases {
            assert_eq!(
                get_effective_context_window_size(&config),
                effective,
                "{name}"
            );
            assert_eq!(
                get_auto_compact_output_reserve_tokens(&config),
                reserve,
                "{name}"
            );
            assert_eq!(get_auto_compact_threshold(&config), threshold, "{name}");
        }
    }

    /// `P.decide.*` of the probe: below, at and the breaker with a 204,800 window.
    #[test]
    fn decisions_equal_the_probe() {
        let two = [
            text("user", &"x".repeat(30)),
            CompactModelMessage {
                tool_calls: Some(vec![super::super::manual::CompactToolCall {
                    name: "Read".to_string(),
                    input: serde_json::json!({ "file_path": "/a" }),
                }]),
                ..text("assistant", &"y".repeat(31))
            },
            text("tool", "zzz"),
        ];
        let config = config(Some(204_800), None);
        let cases = [
            (
                "below",
                170_799,
                0,
                false,
                AutoCompactDecisionReason::BelowThreshold,
            ),
            (
                "at",
                170_800,
                0,
                true,
                AutoCompactDecisionReason::AboveThreshold,
            ),
            (
                "breaker",
                999_999,
                3,
                false,
                AutoCompactDecisionReason::CircuitBreaker,
            ),
        ];
        for (name, tokens, failures, should, reason) in cases {
            let token_override = AutoCompactTokenOverride {
                token_count: tokens,
                ..AutoCompactTokenOverride::default()
            };
            let decision =
                should_auto_compact(&two, Some(&config), Some(failures), Some(&token_override));
            assert_eq!(decision.should_compact, should, "{name}");
            assert_eq!(decision.reason, reason, "{name}");
            assert_eq!(decision.threshold, 170_800, "{name}");
            assert_eq!(decision.token_source.as_str(), "provider_usage", "{name}");
        }
        let fresh = should_auto_compact(&two[..1], Some(&config), None, None);
        assert_eq!(fresh.reason.as_str(), "not_enough_messages");
        let off = AutoCompactPolicyConfig {
            enabled: Some(false),
            ..config.clone()
        };
        assert_eq!(
            should_auto_compact(&two, Some(&off), None, None)
                .reason
                .as_str(),
            "disabled"
        );
    }

    /// compact-policy.test.ts: "uses reasoning-inclusive fallback only when provider usage is
    /// unavailable".
    #[test]
    fn the_estimate_counts_reasoning_until_usage_exists() {
        let messages = [
            text("user", "u"),
            CompactModelMessage {
                role: "assistant".to_string(),
                content: ModelMessageContent::Blocks(vec![ModelMessageContentBlock::Reasoning(
                    ModelReasoningContentBlock {
                        text: "r".repeat(4_000),
                        provider_options: None,
                    },
                )]),
                tool_calls: None,
            },
        ];
        let config = AutoCompactPolicyConfig {
            buffer_tokens: Some(1_000),
            context_window: Some(3_000),
            max_output_tokens: Some(1_000),
            model_context_budget_strategy: Some(ZCodeModelContextBudgetStrategy::PreflightV1),
            ..AutoCompactPolicyConfig::default()
        };
        let estimated = should_auto_compact(&messages, Some(&config), None, None);
        assert_eq!(
            (
                estimated.estimated_token_count,
                estimated.token_count,
                estimated.should_compact
            ),
            (1_335, 1_335, true)
        );
        assert_eq!(estimated.reason.as_str(), "above_threshold");
        assert_eq!(estimated.token_source.as_str(), "estimate");
        let token_override = AutoCompactTokenOverride {
            token_count: 999,
            ..AutoCompactTokenOverride::default()
        };
        let measured = should_auto_compact(&messages, Some(&config), None, Some(&token_override));
        assert_eq!(
            (measured.token_count, measured.should_compact),
            (999, false)
        );
        assert_eq!(measured.reason.as_str(), "below_threshold");
        assert_eq!(measured.threshold_percent, 100);
    }
}
