//! Port of `packages/shared/src/web-remote-relay/domain/heartbeatTiming.ts`: heartbeat and
//! reconnect timing with jitter for web remote control.
//!
//! The constants and results are whole milliseconds (`i64`). The configured inputs stay `f64`,
//! because the TypeScript accepts any number and falls back on non-finite or non-positive ones.
//! The optional `random` parameter (default `Math.random`) is `Option<&dyn Fn() -> f64>`; `None`
//! draws from the operating system random source.

/// The base heartbeat interval.
pub const WEB_REMOTE_CONTROL_V2_HEARTBEAT_INTERVAL_MS: i64 = 5_000;
/// The default heartbeat jitter.
pub const WEB_REMOTE_CONTROL_V2_HEARTBEAT_JITTER_MS: i64 = 1_000;
/// How long a heartbeat waits for its acknowledgement.
pub const WEB_REMOTE_CONTROL_V2_HEARTBEAT_ACK_TIMEOUT_MS: i64 = 15_000;

/// The default reconnect jitter.
pub const WEB_REMOTE_CONTROL_RECONNECT_JITTER_MS: i64 = 2_000;

/// `Math.random()`: a uniform value in `[0, 1)` from 53 random bits.
fn math_random() -> f64 {
    (zc_libs::ids::random_u64() >> 11) as f64 / (1u64 << 53) as f64
}

fn safe_random(random: Option<&dyn Fn() -> f64>) -> f64 {
    let value = match random {
        Some(random) => random(),
        None => math_random(),
    };
    if !value.is_finite() {
        return 0.0;
    }
    value.max(0.0).min(0.999_999_999)
}

fn normalize_base(base_interval_ms: Option<f64>) -> f64 {
    match base_interval_ms {
        Some(base) if base.is_finite() && base > 0.0 => base.floor(),
        _ => WEB_REMOTE_CONTROL_V2_HEARTBEAT_INTERVAL_MS as f64,
    }
}

fn heartbeat_jitter(normalized_base: f64, configured_jitter_ms: Option<f64>) -> f64 {
    let default_jitter_ms =
        (WEB_REMOTE_CONTROL_V2_HEARTBEAT_JITTER_MS as f64).min((normalized_base * 0.2).floor());
    let requested_jitter_ms = configured_jitter_ms.unwrap_or(default_jitter_ms);
    if !requested_jitter_ms.is_finite() || requested_jitter_ms <= 0.0 {
        return 0.0;
    }
    // The heartbeat jitter must stay below the base interval, or a valid transport heartbeat
    // turns into a 0 ms storm.
    requested_jitter_ms
        .floor()
        .min((normalized_base - 1.0).max(0.0))
}

/// The heartbeat jitter for a base interval (default
/// [`WEB_REMOTE_CONTROL_V2_HEARTBEAT_INTERVAL_MS`]) and an optional configured jitter.
pub fn get_web_remote_control_heartbeat_jitter_ms(
    base_interval_ms: Option<f64>,
    configured_jitter_ms: Option<f64>,
) -> i64 {
    heartbeat_jitter(normalize_base(base_interval_ms), configured_jitter_ms) as i64
}

/// The delay before the next heartbeat: the base interval plus or minus the jitter, at least
/// 1 ms.
pub fn get_web_remote_control_heartbeat_delay_ms(
    base_interval_ms: Option<f64>,
    configured_jitter_ms: Option<f64>,
    random: Option<&dyn Fn() -> f64>,
) -> i64 {
    let normalized_base = normalize_base(base_interval_ms);
    let jitter_ms = heartbeat_jitter(normalized_base, configured_jitter_ms);
    let min_delay_ms = (normalized_base - jitter_ms).max(1.0);
    let max_delay_ms = normalized_base + jitter_ms;
    (min_delay_ms + (safe_random(random) * (max_delay_ms - min_delay_ms + 1.0)).floor()) as i64
}

/// The reconnect jitter: a whole number of milliseconds in `[0, configured]` (default
/// [`WEB_REMOTE_CONTROL_RECONNECT_JITTER_MS`]).
pub fn get_web_remote_control_reconnect_jitter_ms(
    configured_jitter_ms: Option<f64>,
    random: Option<&dyn Fn() -> f64>,
) -> i64 {
    let configured_jitter_ms =
        configured_jitter_ms.unwrap_or(WEB_REMOTE_CONTROL_RECONNECT_JITTER_MS as f64);
    if !configured_jitter_ms.is_finite() || configured_jitter_ms <= 0.0 {
        return 0;
    }
    let max_jitter_ms = configured_jitter_ms.floor();
    (safe_random(random) * (max_jitter_ms + 1.0)).floor() as i64
}

#[cfg(test)]
mod tests {
    use super::*;

    // Values printed by the original under `./x js lanes/o1/pin1.ts`.
    #[test]
    fn jitter_defaults_and_bounds() {
        let cases = [
            (None, None, 1_000),
            (Some(3_000.0), None, 600),
            (Some(10.0), Some(50.0), 9),
            (Some(1.0), Some(5.0), 0),
            (Some(f64::NAN), None, 1_000),
            (Some(-5.0), Some(250.7), 250),
            (None, Some(0.0), 0),
            (None, Some(f64::INFINITY), 0),
        ];
        for (base, configured, expected) in cases {
            assert_eq!(
                get_web_remote_control_heartbeat_jitter_ms(base, configured),
                expected,
                "{base:?} {configured:?}"
            );
        }
    }

    #[test]
    fn delay_spans_the_jitter_window() {
        let low = || 0.0;
        let high = || 1.0;
        let bad = || f64::NAN;
        assert_eq!(
            get_web_remote_control_heartbeat_delay_ms(None, None, Some(&low)),
            4_000
        );
        assert_eq!(
            get_web_remote_control_heartbeat_delay_ms(None, None, Some(&high)),
            6_000
        );
        assert_eq!(
            get_web_remote_control_heartbeat_delay_ms(None, None, Some(&bad)),
            4_000
        );
        let delay = get_web_remote_control_heartbeat_delay_ms(None, None, None);
        assert!((4_000..=6_000).contains(&delay));
    }

    #[test]
    fn reconnect_jitter_is_bounded() {
        let high = || 1.0;
        assert_eq!(
            get_web_remote_control_reconnect_jitter_ms(None, Some(&high)),
            2_000
        );
        assert_eq!(
            get_web_remote_control_reconnect_jitter_ms(Some(-1.0), Some(&high)),
            0
        );
        assert_eq!(
            get_web_remote_control_reconnect_jitter_ms(Some(10.9), Some(&high)),
            10
        );
        let jitter = get_web_remote_control_reconnect_jitter_ms(None, None);
        assert!((0..=2_000).contains(&jitter));
    }
}
