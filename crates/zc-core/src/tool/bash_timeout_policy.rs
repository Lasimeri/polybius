//! Port of `apps/zcode-cli/packages/core/src/tool/bash-timeout-policy.ts`: how long a Bash
//! command may run by default and at most.

use zc_json::number::parse_int;

/// The time limits of the Bash tool, in milliseconds.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct BashTimeoutPolicy {
    /// The limit of a call that names none.
    pub default_timeout_ms: f64,
    /// The largest limit a call may name.
    pub max_timeout_ms: f64,
}

/// Two minutes.
pub const DEFAULT_BASH_TIMEOUT_MS: f64 = 120_000.0;
/// Ten minutes.
pub const DEFAULT_BASH_MAX_TIMEOUT_MS: f64 = 600_000.0;

/// The limits when the environment sets none.
pub const DEFAULT_BASH_TIMEOUT_POLICY: BashTimeoutPolicy = BashTimeoutPolicy {
    default_timeout_ms: DEFAULT_BASH_TIMEOUT_MS,
    max_timeout_ms: DEFAULT_BASH_MAX_TIMEOUT_MS,
};

/// The limits as the environment sets them: `BASH_DEFAULT_TIMEOUT_MS` and
/// `BASH_MAX_TIMEOUT_MS`. The maximum is never below the default. `env` looks a variable up.
pub fn resolve_bash_timeout_policy(env: impl Fn(&str) -> Option<String>) -> BashTimeoutPolicy {
    let default_timeout_ms = parse_positive_timeout(env("BASH_DEFAULT_TIMEOUT_MS").as_deref())
        .unwrap_or(DEFAULT_BASH_TIMEOUT_MS);
    let configured_max_timeout_ms = parse_positive_timeout(env("BASH_MAX_TIMEOUT_MS").as_deref());

    BashTimeoutPolicy {
        default_timeout_ms,
        max_timeout_ms: match configured_max_timeout_ms {
            Some(configured) => configured.max(default_timeout_ms),
            None => DEFAULT_BASH_MAX_TIMEOUT_MS.max(default_timeout_ms),
        },
    }
}

/// The limit of one call: what the call asked for (the default when it asked for nothing, zero
/// or not a number), capped at the maximum.
pub fn resolve_bash_timeout_ms(input_timeout_ms: Option<f64>, policy: &BashTimeoutPolicy) -> f64 {
    // `inputTimeoutMs || policy.defaultTimeoutMs`: zero and NaN are falsy.
    let wanted = input_timeout_ms
        .filter(|value| *value != 0.0 && !value.is_nan())
        .unwrap_or(policy.default_timeout_ms);
    wanted.min(policy.max_timeout_ms)
}

fn parse_positive_timeout(value: Option<&str>) -> Option<f64> {
    let value = value?;
    if value
        .trim_matches(zc_json::number::is_js_whitespace)
        .is_empty()
    {
        return None;
    }

    let parsed = parse_int(value, 10);
    (!parsed.is_nan() && parsed > 0.0).then_some(parsed)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn policy(default: Option<&str>, max: Option<&str>) -> BashTimeoutPolicy {
        resolve_bash_timeout_policy(|name| match name {
            "BASH_DEFAULT_TIMEOUT_MS" => default.map(str::to_string),
            "BASH_MAX_TIMEOUT_MS" => max.map(str::to_string),
            _ => None,
        })
    }

    fn pair(policy: BashTimeoutPolicy) -> (f64, f64) {
        (policy.default_timeout_ms, policy.max_timeout_ms)
    }

    #[test]
    fn the_environment_sets_the_limits_and_the_maximum_never_undercuts_the_default() {
        assert_eq!(policy(None, None), DEFAULT_BASH_TIMEOUT_POLICY);
        assert_eq!(pair(policy(Some("30000"), None)), (30_000.0, 600_000.0));
        assert_eq!(pair(policy(Some("900000"), None)), (900_000.0, 900_000.0));
        assert_eq!(pair(policy(Some("5000"), Some("1000"))), (5_000.0, 5_000.0));
        assert_eq!(pair(policy(None, Some("60000"))), (120_000.0, 120_000.0));
        assert_eq!(pair(policy(None, Some("700000"))), (120_000.0, 700_000.0));
    }

    #[test]
    fn values_are_read_as_parse_int_reads_them() {
        // Leading white space and a trailing unit are tolerated; zero, negatives and words are not.
        assert_eq!(pair(policy(Some(" 45000ms"), None)), (45_000.0, 600_000.0));
        assert_eq!(pair(policy(Some("1e3"), None)), (1.0, 600_000.0));
        assert_eq!(pair(policy(Some("0"), None)), (120_000.0, 600_000.0));
        assert_eq!(pair(policy(Some("-5"), None)), (120_000.0, 600_000.0));
        assert_eq!(pair(policy(Some("soon"), None)), (120_000.0, 600_000.0));
        assert_eq!(pair(policy(Some("   "), Some(""))), (120_000.0, 600_000.0));
    }

    #[test]
    fn a_call_gets_what_it_asks_for_up_to_the_maximum() {
        let policy = DEFAULT_BASH_TIMEOUT_POLICY;
        assert_eq!(resolve_bash_timeout_ms(None, &policy), 120_000.0);
        assert_eq!(resolve_bash_timeout_ms(Some(0.0), &policy), 120_000.0);
        assert_eq!(resolve_bash_timeout_ms(Some(f64::NAN), &policy), 120_000.0);
        assert_eq!(resolve_bash_timeout_ms(Some(5_000.0), &policy), 5_000.0);
        assert_eq!(resolve_bash_timeout_ms(Some(1_500.5), &policy), 1_500.5);
        assert_eq!(
            resolve_bash_timeout_ms(Some(9_999_999.0), &policy),
            600_000.0
        );
        // A negative number is truthy in JavaScript and passes through.
        assert_eq!(resolve_bash_timeout_ms(Some(-5.0), &policy), -5.0);
    }
}
