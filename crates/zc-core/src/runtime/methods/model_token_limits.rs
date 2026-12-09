//! Port of `apps/zcode-cli/packages/core/src/runtime/methods/model-token-limits.ts` (81 lines):
//! the output token budget of a model request and the log context of the token limits.
//!
//! Mapping: `number | undefined` token counts are `Option<f64>` (the original tests them with
//! `Number.isFinite`); a floored budget is an `i64`. The returned log context omits a key whose
//! value is `undefined`, as the logger's JSON does.

use serde_json::{Value, json};
use zc_contracts::logging::logger::LogContext;
use zc_contracts::tracing::tracer::TraceContext;
use zc_shared::zcode_protocol::index::{
    DEFAULT_ZCODE_MODEL_CONTEXT_BUDGET_STRATEGY as DEFAULT_BUDGET_STRATEGY,
    ZCodeModelContextBudgetStrategy,
};

use crate::runtime::deps::trace_log_context;

/// `DEFAULT_NORMAL_REQUEST_MAX_OUTPUT_TOKENS`.
const DEFAULT_NORMAL_REQUEST_MAX_OUTPUT_TOKENS: i64 = 32_000;

/// The input of [`resolve_normal_request_max_output_tokens`].
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct ResolveNormalRequestMaxOutputTokensInput {
    /// `modelMaxOutputTokens`.
    pub model_max_output_tokens: Option<f64>,
}

/// `resolveNormalRequestMaxOutputTokens(input)`.
pub fn resolve_normal_request_max_output_tokens(
    input: ResolveNormalRequestMaxOutputTokensInput,
) -> i64 {
    // 32K is the default when the model declares no output budget, not a global cap on the
    // model-level configuration. A resolved model value is used as it is, otherwise the
    // request budget of a 64K model would be cut to 32K.
    positive_floored_tokens(input.model_max_output_tokens)
        .unwrap_or(DEFAULT_NORMAL_REQUEST_MAX_OUTPUT_TOKENS)
}

/// The input of [`resolve_model_step_max_output_tokens`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ResolveModelStepMaxOutputTokensInput {
    /// `baselineMaxOutputTokens`.
    pub baseline_max_output_tokens: i64,
    /// `contextWindow`.
    pub context_window: Option<f64>,
    /// `estimatedCurrentUsage`.
    pub estimated_current_usage: f64,
    /// `modelContextBudgetStrategy`.
    pub model_context_budget_strategy: Option<ZCodeModelContextBudgetStrategy>,
}

/// `resolveModelStepMaxOutputTokens(input)`.
pub fn resolve_model_step_max_output_tokens(input: ResolveModelStepMaxOutputTokensInput) -> i64 {
    // `legacy` is accepted for input compatibility only; every request (tool continuations
    // included) computes the preflight cap from the remaining window.
    let Some(context_window) = input.context_window.filter(|window| window.is_finite()) else {
        return input.baseline_max_output_tokens;
    };
    if context_window <= 0.0
        || !input.estimated_current_usage.is_finite()
        || input.estimated_current_usage < 0.0
    {
        return input.baseline_max_output_tokens;
    }
    let estimated_available = (context_window - input.estimated_current_usage - 1_000.0).floor();
    if estimated_available <= 0.0 {
        // A local estimate is not the provider's authoritative refusal; with no positive
        // number to send, the baseline is kept and the existing error recovery runs.
        return input.baseline_max_output_tokens;
    }
    (input.baseline_max_output_tokens as f64).min(estimated_available) as i64
}

/// The input of [`model_request_token_limit_log_context`].
#[derive(Debug, Clone, PartialEq)]
pub struct ModelRequestTokenLimitLogContextInput {
    /// `contextWindow`.
    pub context_window: Option<f64>,
    /// `maxOutputTokens`.
    pub max_output_tokens: Option<f64>,
    /// `modelContextBudgetStrategy`.
    pub model_context_budget_strategy: Option<ZCodeModelContextBudgetStrategy>,
    /// `traceContext`.
    pub trace_context: TraceContext,
}

/// `modelRequestTokenLimitLogContext(input)`.
pub fn model_request_token_limit_log_context(
    input: &ModelRequestTokenLimitLogContextInput,
) -> LogContext {
    let mut fields = serde_json::Map::new();
    if let Some(window) = input.context_window {
        fields.insert("contextWindow".to_string(), number(window));
    }
    fields.insert("event".to_string(), json!("model.request.token_limits"));
    if let Some(budget) = input_budget_tokens(input.context_window, input.max_output_tokens) {
        fields.insert("inputBudgetTokens".to_string(), json!(budget));
    }
    if let Some(max) = input.max_output_tokens {
        fields.insert("maxOutputTokens".to_string(), number(max));
    }
    fields.insert(
        "modelContextBudgetStrategy".to_string(),
        json!(DEFAULT_BUDGET_STRATEGY.as_str()),
    );
    fields.insert("module".to_string(), json!("core.runtime"));
    trace_log_context(&input.trace_context, Value::Object(fields))
}

/// A JavaScript number in JSON (integer-valued numbers in their integer form).
fn number(value: f64) -> Value {
    zc_json::number::canonical(value).map_or(Value::Null, Value::Number)
}

/// `inputBudgetTokens(contextWindow, maxOutputTokens)`.
fn input_budget_tokens(context_window: Option<f64>, max_output_tokens: Option<f64>) -> Option<i64> {
    let (Some(context_window), Some(max_output_tokens)) = (context_window, max_output_tokens)
    else {
        return None;
    };
    if !context_window.is_finite() || !max_output_tokens.is_finite() {
        return None;
    }
    Some((context_window.floor() - max_output_tokens.floor()).max(0.0) as i64)
}

/// `positiveFlooredTokens(value)`.
fn positive_floored_tokens(value: Option<f64>) -> Option<i64> {
    let value = value?;
    if !value.is_finite() || value <= 0.0 {
        return None;
    }
    Some(value.floor() as i64)
}

#[cfg(test)]
mod tests {
    use super::*;

    // Values pinned by lanes/t10/model_token_limits_probe.ts.
    #[test]
    fn normal_request_max_output_tokens() {
        let cases = [
            (None, 32_000),
            (Some(64_000.7), 64_000),
            (Some(0.0), 32_000),
            (Some(-5.0), 32_000),
            (Some(f64::NAN), 32_000),
            (Some(f64::INFINITY), 32_000),
        ];
        for (model_max_output_tokens, expected) in cases {
            assert_eq!(
                resolve_normal_request_max_output_tokens(
                    ResolveNormalRequestMaxOutputTokensInput {
                        model_max_output_tokens,
                    }
                ),
                expected
            );
        }
    }

    #[test]
    fn model_step_max_output_tokens() {
        let cases = [
            (32_000, None, 10.0, 32_000),
            (32_000, Some(200_000.0), 10_000.0, 32_000),
            (32_000, Some(40_000.0), 10_000.5, 28_999),
            (32_000, Some(10_000.0), 9_500.0, 32_000),
            (32_000, Some(0.0), 0.0, 32_000),
            (32_000, Some(40_000.0), -1.0, 32_000),
            (32_000, Some(40_000.0), f64::NAN, 32_000),
            (32_000, Some(f64::INFINITY), 0.0, 32_000),
        ];
        for (baseline_max_output_tokens, context_window, estimated_current_usage, expected) in cases
        {
            assert_eq!(
                resolve_model_step_max_output_tokens(ResolveModelStepMaxOutputTokensInput {
                    baseline_max_output_tokens,
                    context_window,
                    estimated_current_usage,
                    model_context_budget_strategy: None,
                }),
                expected
            );
        }
    }

    #[test]
    fn input_budget_of_the_log_context() {
        let cases = [
            (Some(200_000.9), Some(32_000.5), Some(168_000)),
            (Some(1_000.0), Some(32_000.0), Some(0)),
            (None, Some(1.0), None),
            (Some(1.0), None, None),
            (Some(f64::NAN), Some(1.0), None),
        ];
        for (context_window, max_output_tokens, expected) in cases {
            assert_eq!(
                input_budget_tokens(context_window, max_output_tokens),
                expected
            );
        }
    }
}
