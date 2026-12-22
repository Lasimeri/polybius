//! Port of `apps/zcode-cli/packages/adapters/src/model/retry-policy.ts` (101 lines): the retry
//! options of the model runner, from explicit options, the environment and defaults.
//!
//! The environment is a parameter (`EnvRecord`, docs/PORTING.md section 8: only a thin outer
//! function reads the process environment).

use std::collections::HashMap;

use zc_json::number::parse_js_number;

/// Retry options (`AiSdkModelRetryOptions`).
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct AiSdkModelRetryOptions {
    /// Total attempts including the first.
    pub max_attempts: Option<f64>,
    /// The first backoff delay.
    pub base_delay_ms: Option<f64>,
    /// The backoff factor.
    pub backoff_factor: Option<f64>,
    /// The longest delay.
    pub max_delay_ms: Option<f64>,
    /// Whether delays are jittered.
    pub jitter: Option<bool>,
}

/// Resolved retry options (`ResolvedAiSdkModelRetryOptions`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ResolvedAiSdkModelRetryOptions {
    /// `maxAttempts`.
    pub max_attempts: f64,
    /// `baseDelayMs`.
    pub base_delay_ms: f64,
    /// `backoffFactor`.
    pub backoff_factor: f64,
    /// `maxDelayMs`.
    pub max_delay_ms: f64,
    /// `jitter`.
    pub jitter: bool,
}

/// The environment (`EnvRecord`).
pub type EnvRecord = HashMap<String, String>;

const DEFAULT_MAX_RETRIES: f64 = 10.0;
const DEFAULT_RETRY_BASE_DELAY_MS: f64 = 2_000.0;
const DEFAULT_RETRY_BACKOFF_FACTOR: f64 = 2.0;
const DEFAULT_RETRY_MAX_DELAY_MS: f64 = 60_000.0;

const ENV_MODEL_RETRY_MAX_RETRIES: &str = "ZCODE_MODEL_RETRY_MAX_RETRIES";
const ENV_MODEL_RETRY_BASE_DELAY_MS: &str = "ZCODE_MODEL_RETRY_BASE_DELAY_MS";
const ENV_MODEL_RETRY_BACKOFF_FACTOR: &str = "ZCODE_MODEL_RETRY_BACKOFF_FACTOR";
const ENV_MODEL_RETRY_MAX_DELAY_MS: &str = "ZCODE_MODEL_RETRY_MAX_DELAY_MS";

const DEFAULT_RETRY_OPTIONS: ResolvedAiSdkModelRetryOptions = ResolvedAiSdkModelRetryOptions {
    backoff_factor: DEFAULT_RETRY_BACKOFF_FACTOR,
    base_delay_ms: DEFAULT_RETRY_BASE_DELAY_MS,
    jitter: true,
    // maxAttempts includes the first request; env/config names expose the retry count.
    max_attempts: DEFAULT_MAX_RETRIES + 1.0,
    max_delay_ms: DEFAULT_RETRY_MAX_DELAY_MS,
};

/// Resolves the retry options (`resolveAiSdkModelRetryOptions`).
pub fn resolve_ai_sdk_model_retry_options(
    options: Option<&AiSdkModelRetryOptions>,
    env: &EnvRecord,
) -> ResolvedAiSdkModelRetryOptions {
    let env_options = read_retry_options_from_env(env);
    let options = options.copied().unwrap_or_default();
    ResolvedAiSdkModelRetryOptions {
        backoff_factor: normalize_positive_number(
            options.backoff_factor,
            normalize_positive_number(
                env_options.backoff_factor,
                DEFAULT_RETRY_OPTIONS.backoff_factor,
            ),
        ),
        base_delay_ms: normalize_non_negative_integer(
            options.base_delay_ms,
            normalize_non_negative_integer(
                env_options.base_delay_ms,
                DEFAULT_RETRY_OPTIONS.base_delay_ms,
            ),
        ),
        jitter: options.jitter.unwrap_or(DEFAULT_RETRY_OPTIONS.jitter),
        max_attempts: normalize_positive_integer(
            options.max_attempts,
            normalize_positive_integer(
                env_options.max_attempts,
                DEFAULT_RETRY_OPTIONS.max_attempts,
            ),
        ),
        max_delay_ms: normalize_non_negative_integer(
            options.max_delay_ms,
            normalize_non_negative_integer(
                env_options.max_delay_ms,
                DEFAULT_RETRY_OPTIONS.max_delay_ms,
            ),
        ),
    }
}

fn read_retry_options_from_env(env: &EnvRecord) -> AiSdkModelRetryOptions {
    let get = |key: &str| env.get(key).map(String::as_str);
    let max_retries = parse_non_negative_integer(get(ENV_MODEL_RETRY_MAX_RETRIES));
    AiSdkModelRetryOptions {
        backoff_factor: parse_positive_number(get(ENV_MODEL_RETRY_BACKOFF_FACTOR)),
        base_delay_ms: parse_non_negative_integer(get(ENV_MODEL_RETRY_BASE_DELAY_MS)),
        max_attempts: max_retries.map(|r| r + 1.0),
        max_delay_ms: parse_non_negative_integer(get(ENV_MODEL_RETRY_MAX_DELAY_MS)),
        jitter: None,
    }
}

fn parse_non_negative_integer(value: Option<&str>) -> Option<f64> {
    let value = value.filter(|v| !v.trim().is_empty())?;
    let parsed = parse_js_number(value);
    (parsed.is_finite() && parsed >= 0.0).then(|| parsed.floor())
}

fn parse_positive_number(value: Option<&str>) -> Option<f64> {
    let value = value.filter(|v| !v.trim().is_empty())?;
    let parsed = parse_js_number(value);
    (parsed.is_finite() && parsed > 0.0).then_some(parsed)
}

fn normalize_positive_integer(value: Option<f64>, fallback: f64) -> f64 {
    match value {
        Some(v) if v.is_finite() => v.floor().max(1.0),
        _ => fallback,
    }
}

fn normalize_positive_number(value: Option<f64>, fallback: f64) -> f64 {
    match value {
        Some(v) if v.is_finite() && v > 0.0 => v,
        _ => fallback,
    }
}

fn normalize_non_negative_integer(value: Option<f64>, fallback: f64) -> f64 {
    match value {
        Some(v) if v.is_finite() => v.floor().max(0.0),
        _ => fallback,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn options_override_env_which_overrides_defaults() {
        let defaults = resolve_ai_sdk_model_retry_options(None, &EnvRecord::new());
        assert_eq!(defaults, DEFAULT_RETRY_OPTIONS);
        let env: EnvRecord = [
            (ENV_MODEL_RETRY_MAX_RETRIES.to_string(), "3".to_string()),
            (ENV_MODEL_RETRY_BACKOFF_FACTOR.to_string(), "-1".to_string()),
            (ENV_MODEL_RETRY_MAX_DELAY_MS.to_string(), " ".to_string()),
        ]
        .into_iter()
        .collect();
        let resolved = resolve_ai_sdk_model_retry_options(
            Some(&AiSdkModelRetryOptions {
                base_delay_ms: Some(7.9),
                ..Default::default()
            }),
            &env,
        );
        assert_eq!(resolved.max_attempts, 4.0);
        assert_eq!(resolved.backoff_factor, 2.0);
        assert_eq!(resolved.base_delay_ms, 7.0);
        assert_eq!(resolved.max_delay_ms, 60_000.0);
    }
}
