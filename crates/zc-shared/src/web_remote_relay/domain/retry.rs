//! Port of `packages/shared/src/web-remote-relay/domain/retry.ts`: the pairing state and the
//! reconnect retry policy of web remote control V2.
//!
//! Differences from the TypeScript: the random source is a boxed closure (default
//! `Math.random`), and `kickedDelay(now = Date.now())` takes `now` as an `Option<i64>` where
//! `None` reads the wall clock.

/// The pairing status a relay reports.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum WebRemoteControlV2RelayStatus {
    /// `"waiting"`
    Waiting,
    /// `"matched"`
    Matched,
}

/// The pairing state shown for a relay status.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum WebRemoteControlV2PairState {
    /// `"paired"`
    Paired,
    /// `"waiting_terminal"`
    WaitingTerminal,
}

impl WebRemoteControlV2PairState {
    /// The string value of the TypeScript.
    pub const fn as_str(self) -> &'static str {
        match self {
            WebRemoteControlV2PairState::Paired => "paired",
            WebRemoteControlV2PairState::WaitingTerminal => "waiting_terminal",
        }
    }
}

/// `webRemoteControlV2PairState`.
pub fn web_remote_control_v2_pair_state(
    status: WebRemoteControlV2RelayStatus,
) -> WebRemoteControlV2PairState {
    if status == WebRemoteControlV2RelayStatus::Matched {
        WebRemoteControlV2PairState::Paired
    } else {
        WebRemoteControlV2PairState::WaitingTerminal
    }
}

/// The exponential backoff of [`WebRemoteControlV2RetryPolicy`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct WebRemoteControlV2Backoff {
    /// The first delay.
    pub initial_ms: f64,
    /// The largest delay.
    pub max_ms: f64,
    /// The relative jitter (0.2 = plus or minus 20 %).
    pub jitter: f64,
}

impl Default for WebRemoteControlV2Backoff {
    fn default() -> Self {
        WebRemoteControlV2Backoff {
            initial_ms: 1000.0,
            max_ms: 30_000.0,
            jitter: 0.2,
        }
    }
}

/// `Math.random()`: a uniform value in `[0, 1)` from 53 random bits.
fn math_random() -> f64 {
    (zc_libs::ids::random_u64() >> 11) as f64 / (1u64 << 53) as f64
}

/// `Date.now()`: wall-clock milliseconds since the epoch.
fn date_now() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |elapsed| elapsed.as_millis() as i64)
}

/// `Math.round`: halves round toward positive infinity.
fn js_round(value: f64) -> f64 {
    (value + 0.5).floor()
}

/// Owned by one transport instance each; `auth_ack` only clears the backoff, never the KICKED
/// window.
pub struct WebRemoteControlV2RetryPolicy {
    failures: u32,
    last_kick_at: Option<i64>,
    random: Box<dyn Fn() -> f64 + Send + Sync>,
    backoff: WebRemoteControlV2Backoff,
}

impl std::fmt::Debug for WebRemoteControlV2RetryPolicy {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("WebRemoteControlV2RetryPolicy")
            .field("failures", &self.failures)
            .field("last_kick_at", &self.last_kick_at)
            .field("backoff", &self.backoff)
            .finish_non_exhaustive()
    }
}

impl Default for WebRemoteControlV2RetryPolicy {
    fn default() -> Self {
        WebRemoteControlV2RetryPolicy::new(None, None)
    }
}

impl WebRemoteControlV2RetryPolicy {
    /// A policy with an optional random source (default `Math.random`) and backoff (default
    /// 1000 ms doubling up to 30,000 ms with 20 % jitter).
    pub fn new(
        random: Option<Box<dyn Fn() -> f64 + Send + Sync>>,
        backoff: Option<WebRemoteControlV2Backoff>,
    ) -> Self {
        WebRemoteControlV2RetryPolicy {
            failures: 0,
            last_kick_at: None,
            random: random.unwrap_or_else(|| Box::new(math_random)),
            backoff: backoff.unwrap_or_default(),
        }
    }

    /// The handshake was acknowledged: the backoff starts over.
    pub fn acknowledged(&mut self) {
        self.failures = 0;
    }

    /// The next reconnect delay in milliseconds; every call counts one more failure.
    pub fn next_delay(&mut self) -> f64 {
        let exponent = self.failures.min(16);
        self.failures += 1;
        let base = self
            .backoff
            .max_ms
            .min(self.backoff.initial_ms * 2f64.powi(exponent as i32));
        let factor = 1.0 - self.backoff.jitter + (self.random)() * self.backoff.jitter * 2.0;
        self.backoff.max_ms.min(js_round(base * factor))
    }

    /// The delay after a KICKED close, or `None` when another kick arrived less than 60 s ago.
    pub fn kicked_delay(&mut self, now: Option<i64>) -> Option<i64> {
        let now = now.unwrap_or_else(date_now);
        if let Some(last) = self.last_kick_at
            && now - last < 60_000
        {
            return None;
        }
        self.last_kick_at = Some(now);
        Some(2000 + ((self.random)() * 3001.0).floor() as i64)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fixed(value: f64) -> Option<Box<dyn Fn() -> f64 + Send + Sync>> {
        Some(Box::new(move || value))
    }

    #[test]
    fn pair_state_follows_the_status() {
        assert_eq!(
            web_remote_control_v2_pair_state(WebRemoteControlV2RelayStatus::Matched).as_str(),
            "paired"
        );
        assert_eq!(
            web_remote_control_v2_pair_state(WebRemoteControlV2RelayStatus::Waiting).as_str(),
            "waiting_terminal"
        );
    }

    #[test]
    fn backoff_doubles_up_to_the_cap_and_resets_on_ack() {
        let mut policy = WebRemoteControlV2RetryPolicy::new(fixed(0.5), None);
        let delays: Vec<f64> = (0..7).map(|_| policy.next_delay()).collect();
        assert_eq!(
            delays,
            [1000.0, 2000.0, 4000.0, 8000.0, 16000.0, 30000.0, 30000.0]
        );
        policy.acknowledged();
        assert_eq!(policy.next_delay(), 1000.0);
        let mut low = WebRemoteControlV2RetryPolicy::new(fixed(0.0), None);
        assert_eq!(low.next_delay(), 800.0);
        let mut high = WebRemoteControlV2RetryPolicy::new(fixed(0.999), None);
        assert_eq!(high.next_delay(), 1200.0);
    }

    #[test]
    fn kicked_window_is_sixty_seconds() {
        let mut policy = WebRemoteControlV2RetryPolicy::new(fixed(0.0), None);
        assert_eq!(policy.kicked_delay(Some(1_000)), Some(2000));
        assert_eq!(policy.kicked_delay(Some(60_999)), None);
        let mut top = WebRemoteControlV2RetryPolicy::new(fixed(0.9999), None);
        assert_eq!(top.kicked_delay(Some(0)), Some(5000));
        assert_eq!(top.kicked_delay(Some(60_000)), Some(5000));
    }
}
