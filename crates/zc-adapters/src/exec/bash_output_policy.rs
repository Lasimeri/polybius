//! Port of `apps/zcode-cli/packages/adapters/src/exec/bash-output-policy.ts`: how many
//! characters of a Bash command's output are kept.

use zc_json::number::{is_js_whitespace, parse_int};

const DEFAULT_BASH_MAX_OUTPUT_LENGTH: f64 = 30_000.0;
const MAX_BASH_MAX_OUTPUT_LENGTH: f64 = 150_000.0;

/// The output limit: the environment's `BASH_MAX_OUTPUT_LENGTH` (`configured`) when it is a
/// positive number, the default when it is set to anything else, and the request's own
/// fallback when it is not set at all. Never above 150,000.
pub fn resolve_bash_max_output_length(
    configured: Option<&str>,
    request_fallback: Option<f64>,
) -> f64 {
    let Some(configured) = configured else {
        return normalize_request_fallback(
            request_fallback.unwrap_or(DEFAULT_BASH_MAX_OUTPUT_LENGTH),
        );
    };
    if configured.trim_matches(is_js_whitespace).is_empty() {
        return DEFAULT_BASH_MAX_OUTPUT_LENGTH;
    }

    let parsed = parse_int(configured, 10);
    if !parsed.is_finite() || parsed <= 0.0 {
        return DEFAULT_BASH_MAX_OUTPUT_LENGTH;
    }
    parsed.min(MAX_BASH_MAX_OUTPUT_LENGTH)
}

fn normalize_request_fallback(value: f64) -> f64 {
    if !value.is_finite() || value < 0.0 {
        return DEFAULT_BASH_MAX_OUTPUT_LENGTH;
    }
    value.min(MAX_BASH_MAX_OUTPUT_LENGTH)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every row is the original's answer (lanes/coord/background_output_probe.ts).
    #[test]
    fn the_limit_follows_the_environment_then_the_request() {
        let rows: [(Option<&str>, Option<f64>, f64); 15] = [
            (None, None, 30_000.0),
            (None, Some(5_000.0), 5_000.0),
            (None, Some(999_999.0), 150_000.0),
            (None, Some(-1.0), 30_000.0),
            (None, Some(f64::NAN), 30_000.0),
            (None, Some(0.0), 0.0),
            (Some(""), Some(5_000.0), 30_000.0),
            (Some("  "), None, 30_000.0),
            (Some("20000"), Some(5.0), 20_000.0),
            (Some("200000"), None, 150_000.0),
            (Some("0"), None, 30_000.0),
            (Some("-3"), None, 30_000.0),
            (Some("abc"), None, 30_000.0),
            (Some(" 12x"), None, 12.0),
            (Some("1e3"), None, 1.0),
        ];
        for (configured, fallback, expected) in rows {
            assert_eq!(
                resolve_bash_max_output_length(configured, fallback),
                expected,
                "{configured:?} {fallback:?}"
            );
        }
    }
}
