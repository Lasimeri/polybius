//! Retries of `ai` 6.0.193: `prepareRetries` and `retryWithExponentialBackoffRespectingRetryHeaders`
//! (`src/util/retry-with-exponential-backoff.ts`, `src/util/prepare-retries.ts`).
//!
//! Behaviour, as in the SDK:
//! - an abort is returned at once; with `max_retries == 0` the first error is returned unchanged;
//! - only an `APICallError` with `isRetryable` is retried; the delay starts at 2000 ms and doubles;
//!   a `retry-after-ms` header (milliseconds, `parseFloat`) or else `retry-after` (seconds, or an
//!   HTTP date minus now) replaces the delay when it is in `[0, 60 s)` or below the backoff delay;
//! - after `max_retries + 1` failed attempts: `RetryError` with reason `maxRetriesExceeded`;
//!   a non-retryable error after the first attempt: `RetryError` with `errorNotRetryable`;
//!   a non-retryable first error is returned unchanged.
//!
//! The wait runs on the given [`Clock`] and returns `Cancelled` as soon as the token fires (the
//! `delay(ms, { abortSignal })` that rejects with `AbortError`). The `GatewayError` branch of the
//! SDK does not apply (no gateway provider is ported).

use std::time::Duration;

use zc_rt::{CancelToken, Clock};

use crate::error::{AiError, RetryError, RetryReason};

/// The initial delay of the SDK (`initialDelayInMs`).
pub const INITIAL_DELAY_MS: f64 = 2000.0;
/// The factor of the SDK (`backoffFactor`).
pub const BACKOFF_FACTOR: f64 = 2.0;
/// The default of `maxRetries`.
pub const DEFAULT_MAX_RETRIES: u32 = 2;

/// `prepareRetries`: validates `maxRetries` (`>= 0`, an integer) and applies the default of 2.
pub fn prepare_retries(max_retries: Option<f64>) -> Result<u32, AiError> {
    let Some(value) = max_retries else {
        return Ok(DEFAULT_MAX_RETRIES);
    };
    if !zc_json::number::is_integer(value) {
        return Err(AiError::InvalidArgument {
            argument: "maxRetries".into(),
            message: "maxRetries must be an integer".into(),
            value: zc_json::number::canonical(value)
                .map(|n| Box::new(serde_json::Value::Number(n))),
            cause: None,
        });
    }
    if value < 0.0 {
        return Err(AiError::InvalidArgument {
            argument: "maxRetries".into(),
            message: "maxRetries must be >= 0".into(),
            value: zc_json::number::canonical(value)
                .map(|n| Box::new(serde_json::Value::Number(n))),
            cause: None,
        });
    }
    Ok(value.min(f64::from(u32::MAX)) as u32)
}

/// `getRetryDelayInMs`: the delay before the next attempt.
pub fn retry_delay_ms(error: &AiError, exponential_backoff_delay: f64, now_wall_ms: i64) -> f64 {
    let api = match error {
        AiError::ApiCall(api) => Some(api),
        _ => None,
    };
    let Some(api) = api else {
        return exponential_backoff_delay;
    };
    if api.response_headers.is_none() {
        return exponential_backoff_delay;
    }
    let mut ms: Option<f64> = None;
    if let Some(value) = api
        .response_header("retry-after-ms")
        .filter(|v| !v.is_empty())
    {
        let parsed = zc_json::number::parse_float(value);
        if !parsed.is_nan() {
            ms = Some(parsed);
        }
    }
    if ms.is_none()
        && let Some(value) = api.response_header("retry-after").filter(|v| !v.is_empty())
    {
        let seconds = zc_json::number::parse_float(value);
        ms = Some(if !seconds.is_nan() {
            seconds * 1000.0
        } else {
            match zc_json::date::parse_date(value) {
                Some(at) => (at - now_wall_ms) as f64,
                None => f64::NAN,
            }
        });
    }
    match ms {
        Some(ms)
            if !ms.is_nan() && ms >= 0.0 && (ms < 60_000.0 || ms < exponential_backoff_delay) =>
        {
            ms
        }
        _ => exponential_backoff_delay,
    }
}

/// `retryWithExponentialBackoffRespectingRetryHeaders({ maxRetries, abortSignal })(f)`.
pub fn retry_with_exponential_backoff<T>(
    max_retries: u32,
    clock: &dyn Clock,
    cancel: &CancelToken,
    mut f: impl FnMut() -> Result<T, AiError>,
) -> Result<T, AiError> {
    let mut delay = INITIAL_DELAY_MS;
    let mut errors: Vec<AiError> = Vec::new();
    loop {
        let error = match f() {
            Ok(value) => return Ok(value),
            Err(error) => error,
        };
        if error.is_abort() || max_retries == 0 {
            return Err(error);
        }
        let message = error.message();
        errors.push(error);
        let try_number = errors.len();
        if try_number > max_retries as usize {
            return Err(AiError::Retry(RetryError {
                message: format!("Failed after {try_number} attempts. Last error: {message}"),
                reason: RetryReason::MaxRetriesExceeded,
                errors,
            }));
        }
        let last = errors.last().expect("an error was just pushed");
        if last.is_retryable_api_call() {
            let wait = retry_delay_ms(last, delay, clock.wall_ms());
            let wait = if wait.is_finite() && wait > 0.0 {
                wait
            } else {
                0.0
            };
            clock.sleep(Duration::from_secs_f64(wait / 1000.0), cancel)?;
            delay *= BACKOFF_FACTOR;
            continue;
        }
        if try_number == 1 {
            return Err(errors.pop().expect("one error"));
        }
        return Err(AiError::Retry(RetryError {
            message: format!(
                "Failed after {try_number} attempts with non-retryable error: '{message}'"
            ),
            reason: RetryReason::ErrorNotRetryable,
            errors,
        }));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::error::ApiCallError;
    use serde_json::Value;
    use std::sync::Arc;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use zc_rt::{CancelReason, FakeClock};

    fn api(status: u16, headers: &[(&str, &str)]) -> AiError {
        let mut error = ApiCallError::new("boom", "http://x", Value::Null);
        error.status_code = Some(status);
        error.is_retryable = ApiCallError::default_retryable(Some(status));
        error.response_headers = Some(
            headers
                .iter()
                .map(|(k, v)| (k.to_string(), v.to_string()))
                .collect(),
        );
        error.into_error()
    }

    #[test]
    fn retry_delay_respects_headers() {
        let now = 1_000_000_000_000;
        let cases = [
            (vec![], 2000.0),
            (vec![("retry-after-ms", "150")], 150.0),
            (
                vec![("retry-after-ms", "abc"), ("retry-after", "3")],
                3000.0,
            ),
            (vec![("retry-after", "1.5s")], 1500.0),
            (vec![("retry-after", "120")], 2000.0),
            (vec![("retry-after", "-1")], 2000.0),
            (
                vec![("retry-after", "Sun, 09 Sep 2001 01:46:50 GMT")],
                10_000.0,
            ),
            (vec![("retry-after", "nonsense")], 2000.0),
        ];
        for (headers, expected) in cases {
            assert_eq!(
                retry_delay_ms(&api(429, &headers), 2000.0, now),
                expected,
                "{headers:?}"
            );
        }
        assert_eq!(
            retry_delay_ms(&api(429, &[("retry-after", "70")]), 80_000.0, now),
            70_000.0
        );
    }

    #[test]
    fn prepare_retries_validates() {
        assert_eq!(prepare_retries(None).ok(), Some(2));
        assert_eq!(prepare_retries(Some(0.0)).ok(), Some(0));
        assert!(matches!(
            prepare_retries(Some(1.5)),
            Err(AiError::InvalidArgument { .. })
        ));
        assert_eq!(
            prepare_retries(Some(-1.0)).err().map(|e| e.message()),
            Some("maxRetries must be >= 0".to_string())
        );
    }

    fn run(max: u32, outcomes: Vec<AiError>) -> (Result<u32, AiError>, usize, u64) {
        let clock = Arc::new(FakeClock::new(0));
        let calls = Arc::new(AtomicUsize::new(0));
        let driver = {
            let clock = clock.clone();
            std::thread::spawn(move || {
                for _ in 0..200 {
                    std::thread::sleep(Duration::from_millis(1));
                    clock.advance(Duration::from_millis(1000));
                }
            })
        };
        let counter = calls.clone();
        let result =
            retry_with_exponential_backoff(max, clock.as_ref(), &CancelToken::new(), || {
                let n = counter.fetch_add(1, Ordering::SeqCst);
                match outcomes.get(n) {
                    Some(error) => Err(error.clone()),
                    None => Ok(n as u32),
                }
            });
        let elapsed = clock.now_ms();
        drop(driver);
        (result, calls.load(Ordering::SeqCst), elapsed)
    }

    #[test]
    fn retries_retryable_errors_and_gives_up() {
        let (result, calls, _) = run(2, vec![api(500, &[]), api(500, &[])]);
        assert_eq!(result.ok(), Some(2));
        assert_eq!(calls, 3);
        let (result, calls, _) = run(1, vec![api(500, &[]), api(503, &[])]);
        assert_eq!(calls, 2);
        match result {
            Err(AiError::Retry(error)) => {
                assert_eq!(error.reason, RetryReason::MaxRetriesExceeded);
                assert_eq!(error.message, "Failed after 2 attempts. Last error: boom");
                assert_eq!(error.errors.len(), 2);
            }
            other => panic!("expected a RetryError, got {other:?}"),
        }
    }

    #[test]
    fn non_retryable_errors() {
        let (result, calls, _) = run(2, vec![api(401, &[])]);
        assert_eq!(calls, 1);
        assert!(matches!(result, Err(AiError::ApiCall(_))));
        let (result, _, _) = run(2, vec![api(500, &[("retry-after-ms", "0")]), api(400, &[])]);
        match result {
            Err(AiError::Retry(error)) => {
                assert_eq!(error.reason, RetryReason::ErrorNotRetryable);
                assert_eq!(
                    error.message,
                    "Failed after 2 attempts with non-retryable error: 'boom'"
                );
            }
            other => panic!("expected a RetryError, got {other:?}"),
        }
        let (result, calls, _) = run(0, vec![api(500, &[])]);
        assert_eq!(calls, 1);
        assert!(matches!(result, Err(AiError::ApiCall(_))));
    }

    #[test]
    fn the_wait_stops_on_cancel() {
        let clock = FakeClock::new(0);
        let cancel = CancelToken::new();
        let token = cancel.clone();
        let canceller = std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(20));
            token.cancel(CancelReason::User);
        });
        let result: Result<(), AiError> =
            retry_with_exponential_backoff(2, &clock, &cancel, || Err(api(500, &[])));
        canceller.join().expect("canceller thread");
        assert!(matches!(
            result,
            Err(AiError::Cancelled(CancelReason::User))
        ));
    }
}
