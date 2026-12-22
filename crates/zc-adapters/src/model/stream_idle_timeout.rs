//! Port of `apps/zcode-cli/packages/adapters/src/model/stream-idle-timeout.ts` (167 lines): the
//! idle timeout between two events of a model stream.
//!
//! Differences from the TypeScript (docs/PORTING.md section 5):
//! - The `AbortController` is a `CancelToken`; `createLinkedAbortController` returns a child
//!   token of the parent (the listener cleanup is the token's own).
//! - `readNextWithStreamIdleTimeout` takes the read as a closure over a cancel token. The race
//!   of the TypeScript (`iterator.next()` against a timer and the abort signal) is a child token
//!   with a deadline on the given clock: the read returns promptly once either fires.

use std::fmt;
use std::time::Duration;

use zc_rt::{CancelReason, CancelToken, Clock};

pub use zc_contracts::config::index::DEFAULT_MODEL_STREAM_IDLE_TIMEOUT_MS;

/// Added to the idle timeout per retry (`MODEL_STREAM_IDLE_TIMEOUT_RETRY_INCREMENT_MS`).
pub const MODEL_STREAM_IDLE_TIMEOUT_RETRY_INCREMENT_MS: i64 = 30_000;

/// The options of [`resolve_model_stream_idle_timeout_ms`].
#[derive(Debug, Clone, Copy, Default)]
pub struct ResolveModelStreamIdleTimeoutOptions {
    /// `baseTimeoutMs`.
    pub base_timeout_ms: Option<f64>,
    /// `retryNumber`.
    pub retry_number: Option<f64>,
}

/// The idle timeout of an attempt (`resolveModelStreamIdleTimeoutMs`).
pub fn resolve_model_stream_idle_timeout_ms(options: ResolveModelStreamIdleTimeoutOptions) -> f64 {
    let base_timeout_ms = match options.base_timeout_ms {
        Some(v) if v.is_finite() => v,
        _ => DEFAULT_MODEL_STREAM_IDLE_TIMEOUT_MS as f64,
    };
    if base_timeout_ms <= 0.0 {
        return base_timeout_ms;
    }
    let retry_number = match options.retry_number {
        Some(v) if v.is_finite() => v.floor().max(0.0),
        _ => 0.0,
    };
    base_timeout_ms + retry_number * MODEL_STREAM_IDLE_TIMEOUT_RETRY_INCREMENT_MS as f64
}

/// The stream stalled (`ModelStreamIdleTimeoutError`).
#[derive(Debug, Clone, PartialEq)]
pub struct ModelStreamIdleTimeoutError {
    /// How long the read waited.
    pub idle_ms: u64,
    /// The timeout.
    pub timeout_ms: u64,
}

impl ModelStreamIdleTimeoutError {
    /// `code`.
    pub const CODE: &'static str = "MODEL_STREAM_IDLE_TIMEOUT";
    /// `name`.
    pub const NAME: &'static str = "ModelStreamIdleTimeoutError";
}

impl fmt::Display for ModelStreamIdleTimeoutError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "Model stream stalled: no event received for {}ms.",
            self.timeout_ms
        )
    }
}

impl std::error::Error for ModelStreamIdleTimeoutError {}

/// Whether a cancel reason carries an idle timeout (`isModelStreamIdleTimeoutError`; the
/// TypeScript checks the error's `code` or `name`, which travel here as the reason of the
/// aborted token).
pub fn is_model_stream_idle_timeout_error(reason: &CancelReason) -> bool {
    matches!(reason, CancelReason::Fault { code, .. } if code == ModelStreamIdleTimeoutError::CODE || code == ModelStreamIdleTimeoutError::NAME)
}

/// A controller linked to a parent signal (`LinkedAbortController`).
pub struct LinkedAbortController {
    /// The controller; cancelling it does not cancel the parent.
    pub controller: CancelToken,
}

impl LinkedAbortController {
    /// Detaches from the parent (`cleanup`): the child token holds no listener that outlives it.
    pub fn cleanup(&self) {}
}

/// A controller that is cancelled with its parent (`createLinkedAbortController`).
pub fn create_linked_abort_controller(
    parent_signal: Option<&CancelToken>,
) -> LinkedAbortController {
    LinkedAbortController {
        controller: parent_signal.map_or_else(CancelToken::new, CancelToken::child),
    }
}

/// Why a read with an idle timeout failed.
#[derive(Debug)]
pub enum StreamReadError<E> {
    /// The read itself failed.
    Read(E),
    /// No event arrived within the timeout.
    IdleTimeout(ModelStreamIdleTimeoutError),
    /// The controller was aborted while waiting.
    Aborted(CancelReason),
}

/// The options of [`read_next_with_stream_idle_timeout`].
pub struct ReadNextOptions<'a> {
    /// The controller of the request.
    pub abort_controller: &'a CancelToken,
    /// Called once with the timeout error before it is returned.
    pub on_timeout: Option<&'a mut dyn FnMut(&ModelStreamIdleTimeoutError)>,
    /// The timeout; zero, negative or non-finite disables it.
    pub timeout_ms: f64,
    /// The clock of the timer.
    pub clock: &'a dyn Clock,
}

/// Reads the next item, aborting the controller when nothing arrives within the timeout
/// (`readNextWithStreamIdleTimeout`).
pub fn read_next_with_stream_idle_timeout<T, E>(
    read: impl FnOnce(&CancelToken) -> Result<Option<T>, E>,
    options: ReadNextOptions<'_>,
) -> Result<Option<T>, StreamReadError<E>> {
    if !options.timeout_ms.is_finite() || options.timeout_ms <= 0.0 {
        return read(options.abort_controller).map_err(StreamReadError::Read);
    }
    let controller = options.abort_controller;
    if let Some(reason) = controller.reason() {
        return Err(StreamReadError::Aborted(reason));
    }
    let timeout_ms = options.timeout_ms as u64;
    let read_started_at = options.clock.now_ms();
    let (deadline, _timer) =
        controller.with_deadline(options.clock, Duration::from_millis(timeout_ms));
    let result = read(&deadline);
    // The Stop button aborts the current model request; if the provider does not return from
    // the read at once, the wait ends here instead of hanging until the idle timeout.
    if let Some(reason) = controller.reason() {
        return match result {
            Ok(item) => Ok(item),
            Err(_) => Err(StreamReadError::Aborted(reason)),
        };
    }
    let timed_out = deadline.reason() == Some(CancelReason::Timeout);
    match result {
        Err(error) if !timed_out => Err(StreamReadError::Read(error)),
        Ok(item) if !timed_out => Ok(item),
        _ => {
            let idle_error = ModelStreamIdleTimeoutError {
                idle_ms: options.clock.now_ms().saturating_sub(read_started_at),
                timeout_ms,
            };
            controller.cancel(CancelReason::Fault {
                code: ModelStreamIdleTimeoutError::CODE.to_string(),
                message: idle_error.to_string(),
            });
            if let Some(on_timeout) = options.on_timeout {
                on_timeout(&idle_error);
            }
            Err(StreamReadError::IdleTimeout(idle_error))
        }
    }
}

#[cfg(test)]
mod tests {
    use zc_rt::SystemClock;

    use super::*;

    #[test]
    fn resolves_the_timeout_per_retry() {
        let r = |base, retry| {
            resolve_model_stream_idle_timeout_ms(ResolveModelStreamIdleTimeoutOptions {
                base_timeout_ms: base,
                retry_number: retry,
            })
        };
        assert_eq!(r(None, None), 600_000.0);
        assert_eq!(r(Some(1000.0), Some(2.7)), 61_000.0);
        assert_eq!(r(Some(0.0), Some(3.0)), 0.0);
        assert_eq!(r(Some(f64::NAN), Some(-1.0)), 600_000.0);
    }

    #[test]
    fn a_stalled_read_times_out_and_aborts_the_controller() {
        let clock = SystemClock::new();
        let controller = CancelToken::new();
        let mut fired = 0;
        let mut on_timeout = |_: &ModelStreamIdleTimeoutError| fired += 1;
        let result = read_next_with_stream_idle_timeout(
            |cancel: &CancelToken| -> Result<Option<u8>, ()> {
                cancel.wait(Duration::from_secs(5));
                Err(())
            },
            ReadNextOptions {
                abort_controller: &controller,
                on_timeout: Some(&mut on_timeout),
                timeout_ms: 30.0,
                clock: &clock,
            },
        );
        match result {
            Err(StreamReadError::IdleTimeout(e)) => {
                assert_eq!(
                    e.to_string(),
                    "Model stream stalled: no event received for 30ms."
                );
            }
            other => panic!("expected an idle timeout, got {other:?}"),
        }
        assert_eq!(fired, 1);
        assert!(
            controller
                .reason()
                .as_ref()
                .is_some_and(is_model_stream_idle_timeout_error)
        );
    }
}
