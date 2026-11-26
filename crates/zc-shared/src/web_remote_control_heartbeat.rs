//! Port of `packages/shared/src/web-remote-control-heartbeat.ts`: heartbeat and reconnect
//! timing with jitter of the first web remote control transport.
//!
//! The results are whole milliseconds (`i64`); the configured inputs stay `f64` because the
//! TypeScript accepts any number and falls back on non-finite or non-positive ones. The
//! optional `random` parameter (default `Math.random`) is `Option<&dyn Fn() -> f64>`; `None`
//! draws from the operating system random source.

/// The base heartbeat interval.
pub const WEB_REMOTE_CONTROL_HEARTBEAT_INTERVAL_MS: i64 = 10_000;
/// The default heartbeat jitter.
pub const WEB_REMOTE_CONTROL_HEARTBEAT_JITTER_MS: i64 = 2_000;
/// How long a heartbeat waits for its acknowledgement.
pub const WEB_REMOTE_CONTROL_HEARTBEAT_ACK_TIMEOUT_MS: i64 = 30_000;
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
    value.clamp(0.0, 0.999_999_999)
}

fn normalize_base(base_interval_ms: Option<f64>) -> f64 {
    match base_interval_ms {
        Some(base) if base.is_finite() && base > 0.0 => base.floor(),
        _ => WEB_REMOTE_CONTROL_HEARTBEAT_INTERVAL_MS as f64,
    }
}

fn heartbeat_jitter(base_interval_ms: Option<f64>, configured_jitter_ms: Option<f64>) -> f64 {
    let normalized_base = normalize_base(base_interval_ms);
    let default_jitter_ms =
        (WEB_REMOTE_CONTROL_HEARTBEAT_JITTER_MS as f64).min((normalized_base * 0.2).floor());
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
/// [`WEB_REMOTE_CONTROL_HEARTBEAT_INTERVAL_MS`]) and an optional configured jitter.
pub fn get_web_remote_control_heartbeat_jitter_ms(
    base_interval_ms: Option<f64>,
    configured_jitter_ms: Option<f64>,
) -> i64 {
    heartbeat_jitter(base_interval_ms, configured_jitter_ms) as i64
}

/// The delay before the next heartbeat: the base interval plus or minus the jitter, at least
/// 1 ms.
pub fn get_web_remote_control_heartbeat_delay_ms(
    base_interval_ms: Option<f64>,
    configured_jitter_ms: Option<f64>,
    random: Option<&dyn Fn() -> f64>,
) -> i64 {
    let normalized_base = normalize_base(base_interval_ms);
    let jitter_ms = heartbeat_jitter(Some(normalized_base), configured_jitter_ms);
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

    // The vectors of test/webRemoteControlHeartbeat.test.ts, which pins the same arithmetic.
    #[test]
    fn heartbeat_delay_stays_in_the_symmetric_window() {
        let zero = || 0.0;
        let half = || 0.5;
        let top = || 0.999_999;
        type Case<'a> = (f64, Option<f64>, &'a dyn Fn() -> f64, i64);
        let cases: [Case<'_>; 5] = [
            (10_000.0, Some(2_000.0), &zero, 8_000),
            (10_000.0, Some(2_000.0), &half, 10_000),
            (10_000.0, Some(2_000.0), &top, 12_000),
            (20.0, None, &zero, 16),
            (20.0, None, &top, 24),
        ];
        for (base, jitter, random, expected) in cases {
            assert_eq!(
                get_web_remote_control_heartbeat_delay_ms(Some(base), jitter, Some(random)),
                expected
            );
        }
    }

    #[test]
    fn reconnect_jitter_is_bounded() {
        let zero = || 0.0;
        let half = || 0.5;
        let top = || 0.999_999;
        assert_eq!(
            get_web_remote_control_reconnect_jitter_ms(Some(2_000.0), Some(&zero)),
            0
        );
        assert_eq!(
            get_web_remote_control_reconnect_jitter_ms(Some(2_000.0), Some(&half)),
            1_000
        );
        assert_eq!(
            get_web_remote_control_reconnect_jitter_ms(Some(2_000.0), Some(&top)),
            2_000
        );
        assert_eq!(
            get_web_remote_control_heartbeat_jitter_ms(None, None),
            2_000
        );
        assert_eq!(
            get_web_remote_control_heartbeat_jitter_ms(Some(f64::NAN), None),
            2_000
        );
    }
}
