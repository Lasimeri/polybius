//! Port of `packages/shared/src/web-remote-relay/adapters/heartbeat.ts`: the heartbeat and ACK
//! watchdog of a web remote control V2 transport.
//!
//! Differences from the TypeScript: `setTimeout` / `clearTimeout` are `Clock::schedule` and the
//! dropped [`zc_rt::clock::Scheduled`] handle, so the constructor takes the clock. The two
//! callbacks are `Arc<dyn Fn() + Send + Sync>`; they run on the timer thread and are never
//! called while the internal lock is held.

use std::sync::{Arc, Mutex, Weak};
use std::time::Duration;

use zc_rt::clock::{Clock, Scheduled};

use crate::web_remote_relay::domain::heartbeat_timing::{
    WEB_REMOTE_CONTROL_V2_HEARTBEAT_ACK_TIMEOUT_MS, WEB_REMOTE_CONTROL_V2_HEARTBEAT_INTERVAL_MS,
    WEB_REMOTE_CONTROL_V2_HEARTBEAT_JITTER_MS, get_web_remote_control_heartbeat_delay_ms,
};

/// The optional timing of a [`WebRemoteControlV2Heartbeat`].
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct WebRemoteControlV2HeartbeatTiming {
    /// The heartbeat interval.
    pub interval_ms: Option<f64>,
    /// The heartbeat jitter.
    pub jitter_ms: Option<f64>,
    /// The ACK deadline.
    pub ack_timeout_ms: Option<f64>,
}

type Callback = Arc<dyn Fn() + Send + Sync>;

#[derive(Default)]
struct Timers {
    heartbeat: Option<Scheduled>,
    watchdog: Option<Scheduled>,
}

struct Inner {
    clock: Arc<dyn Clock>,
    query: Callback,
    expired: Callback,
    timing: WebRemoteControlV2HeartbeatTiming,
    timers: Mutex<Timers>,
}

fn millis(value: f64) -> Duration {
    Duration::from_millis(if value.is_finite() && value > 0.0 {
        value as u64
    } else {
        0
    })
}

impl Inner {
    fn lock(&self) -> std::sync::MutexGuard<'_, Timers> {
        self.timers.lock().unwrap_or_else(|p| p.into_inner())
    }

    fn schedule(self: &Arc<Self>) {
        let interval_ms = self
            .timing
            .interval_ms
            .unwrap_or(WEB_REMOTE_CONTROL_V2_HEARTBEAT_INTERVAL_MS as f64);
        let jitter_ms = self
            .timing
            .jitter_ms
            .or(if self.timing.interval_ms.is_none() {
                Some(WEB_REMOTE_CONTROL_V2_HEARTBEAT_JITTER_MS as f64)
            } else {
                None
            });
        let delay = get_web_remote_control_heartbeat_delay_ms(Some(interval_ms), jitter_ms, None);
        let weak: Weak<Inner> = Arc::downgrade(self);
        // The lock is held while scheduling so a timer that fires at once cannot run before its
        // handle is stored (the task itself only runs on the timer thread, never inside
        // `schedule`).
        let mut timers = self.lock();
        let handle = self.clock.schedule(
            Duration::from_millis(delay.max(0) as u64),
            Box::new(move || {
                let Some(inner) = weak.upgrade() else {
                    return;
                };
                let fired = inner.lock().heartbeat.take();
                if let Some(fired) = fired {
                    fired.detach();
                }
                (inner.query)();
                inner.schedule();
            }),
        );
        let previous = timers.heartbeat.replace(handle);
        drop(timers);
        drop(previous);
    }
}

/// The ACK deadline is independent of the jittered heartbeat; both transports reuse it, and
/// heartbeats missed while the machine slept are not sent afterwards.
pub struct WebRemoteControlV2Heartbeat {
    inner: Arc<Inner>,
}

impl WebRemoteControlV2Heartbeat {
    /// A heartbeat that calls `query` on every beat and `expired` when no ACK arrives in time.
    pub fn new(
        clock: Arc<dyn Clock>,
        query: Callback,
        expired: Callback,
        timing: Option<WebRemoteControlV2HeartbeatTiming>,
    ) -> Self {
        WebRemoteControlV2Heartbeat {
            inner: Arc::new(Inner {
                clock,
                query,
                expired,
                timing: timing.unwrap_or_default(),
                timers: Mutex::new(Timers::default()),
            }),
        }
    }

    /// An ACK arrived: the watchdog restarts, and the heartbeat starts if it is not running.
    pub fn acknowledged(&self) {
        let ack_timeout_ms = self
            .inner
            .timing
            .ack_timeout_ms
            .unwrap_or(WEB_REMOTE_CONTROL_V2_HEARTBEAT_ACK_TIMEOUT_MS as f64);
        let expired = self.inner.expired.clone();
        let watchdog = self
            .inner
            .clock
            .schedule(millis(ack_timeout_ms), Box::new(move || expired()));
        let (previous, running) = {
            let mut timers = self.inner.lock();
            (
                timers.watchdog.replace(watchdog),
                timers.heartbeat.is_some(),
            )
        };
        drop(previous);
        if !running {
            self.inner.schedule();
        }
    }

    /// Cancels the heartbeat and the watchdog.
    pub fn stop(&self) {
        let timers = std::mem::take(&mut *self.inner.lock());
        drop(timers);
    }
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicUsize, Ordering};

    use zc_rt::clock::FakeClock;

    use super::*;

    // From src/web-remote-relay/contract.test.ts: "cancels heartbeat and deadline when its
    // transport is disposed".
    #[test]
    fn stop_cancels_heartbeat_and_deadline() {
        let clock = FakeClock::new(0);
        let queries = Arc::new(AtomicUsize::new(0));
        let expirations = Arc::new(AtomicUsize::new(0));
        let query = {
            let queries = queries.clone();
            Arc::new(move || {
                queries.fetch_add(1, Ordering::SeqCst);
            })
        };
        let expired = {
            let expirations = expirations.clone();
            Arc::new(move || {
                expirations.fetch_add(1, Ordering::SeqCst);
            })
        };
        let heartbeat = WebRemoteControlV2Heartbeat::new(
            Arc::new(clock.clone()),
            query,
            expired,
            Some(WebRemoteControlV2HeartbeatTiming {
                interval_ms: Some(10.0),
                jitter_ms: Some(0.0),
                ack_timeout_ms: Some(30.0),
            }),
        );
        heartbeat.acknowledged();
        clock.advance(Duration::from_millis(10));
        assert_eq!(queries.load(Ordering::SeqCst), 1);
        heartbeat.stop();
        clock.advance(Duration::from_millis(100));
        assert_eq!(queries.load(Ordering::SeqCst), 1);
        assert_eq!(expirations.load(Ordering::SeqCst), 0);
    }

    #[test]
    fn missing_ack_expires() {
        let clock = FakeClock::new(0);
        let expirations = Arc::new(AtomicUsize::new(0));
        let expired = {
            let expirations = expirations.clone();
            Arc::new(move || {
                expirations.fetch_add(1, Ordering::SeqCst);
            })
        };
        let heartbeat = WebRemoteControlV2Heartbeat::new(
            Arc::new(clock.clone()),
            Arc::new(|| {}),
            expired,
            Some(WebRemoteControlV2HeartbeatTiming {
                interval_ms: Some(10.0),
                jitter_ms: Some(0.0),
                ack_timeout_ms: Some(30.0),
            }),
        );
        heartbeat.acknowledged();
        clock.advance(Duration::from_millis(30));
        assert_eq!(expirations.load(Ordering::SeqCst), 1);
        heartbeat.stop();
    }
}
