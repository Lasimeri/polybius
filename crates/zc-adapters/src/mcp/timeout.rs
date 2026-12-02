//! Port of `apps/zcode-cli/packages/adapters/src/mcp/timeout.ts`: deadlines of MCP waits.
//!
//! Differences (threads, not promises): a "promise" is a [`Mailbox`] its producer posts the
//! one answer into; [`with_timeout`] waits for it, for the time limit or for the cancel token,
//! whichever comes first, and never cancels the producer (the TypeScript only stops the
//! waiter too). A cancelled wait returns the token's reason (`signal.reason`); the producer
//! gone without an answer is [`McpWaitError::Closed`].
//!
//! The time limit is a timer on zc-rt's process-wide timer queue (`SystemClock::schedule`, the
//! port of `setTimeout`), never a timed wait of its own: that queue runs its tasks in the order
//! of their instant, then of their arming, as Node runs its timers. A timer armed earlier for
//! the same or an earlier instant (the executor's timeout of a tool call, which cancels the
//! call's token with `Error: Tool execution timed out after <ms>ms`) therefore always runs
//! before the wait's own, and the wait ends with that token's reason, as in the original. A
//! timed wait beside the queue raced it instead, and lost by up to the timer thread's wake-up
//! delay plus the millisecond the remaining time was rounded down by. [`wait_within_mcp_deadline`]
//! waits for the exact time left (no rounding), so its timer is never due before the deadline.

use std::fmt;
use std::sync::{Arc, OnceLock};
use std::time::{Duration, Instant};

use zc_rt::{CancelReason, CancelToken, Clock, Mailbox, RtError, SystemClock};

/// `McpTimeoutError`: a wait ran out of time.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct McpTimeoutError {
    /// The message given for the wait.
    pub message: String,
}

impl fmt::Display for McpTimeoutError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.message)
    }
}

impl std::error::Error for McpTimeoutError {}

/// How a wait ended without an answer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum McpWaitError {
    /// The time limit passed.
    Timeout(McpTimeoutError),
    /// The cancel token fired.
    Cancelled(CancelReason),
    /// The producer went away without answering.
    Closed,
}

/// `McpDeadline`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct McpDeadline {
    /// When the time is up.
    pub expires_at: Instant,
    /// The whole budget in milliseconds.
    pub timeout_ms: u64,
}

/// `createMcpDeadline`: `timeout_ms` (negative counts as 0) from now.
pub fn create_mcp_deadline(timeout_ms: i64) -> McpDeadline {
    let timeout_ms = u64::try_from(timeout_ms).unwrap_or(0);
    McpDeadline {
        expires_at: Instant::now() + Duration::from_millis(timeout_ms),
        timeout_ms,
    }
}

/// `remainingMcpDeadlineMs`: the milliseconds left, or the timeout error once none are.
pub fn remaining_mcp_deadline_ms(
    deadline: &McpDeadline,
    timeout_message: &str,
) -> Result<u64, McpTimeoutError> {
    let remaining = deadline
        .expires_at
        .saturating_duration_since(Instant::now());
    let remaining_ms = u64::try_from(remaining.as_millis()).unwrap_or(u64::MAX);
    if remaining_ms == 0 {
        return Err(McpTimeoutError {
            message: timeout_message.to_string(),
        });
    }
    Ok(remaining_ms)
}

/// The exact time left of `deadline` (`remainingMcpDeadlineMs` without the rounding down to
/// whole milliseconds), or the timeout error once none is.
pub fn remaining_mcp_deadline(
    deadline: &McpDeadline,
    timeout_message: &str,
) -> Result<Duration, McpTimeoutError> {
    let remaining = deadline
        .expires_at
        .saturating_duration_since(Instant::now());
    if remaining.is_zero() {
        return Err(McpTimeoutError {
            message: timeout_message.to_string(),
        });
    }
    Ok(remaining)
}

/// `waitWithinMcpDeadline`: [`with_time_limit`] for the exact time left of `deadline`.
pub fn wait_within_mcp_deadline<T: Send + 'static>(
    answer: &Mailbox<T>,
    deadline: &McpDeadline,
    timeout_message: &str,
    cancel: &CancelToken,
) -> Result<T, McpWaitError> {
    let remaining =
        remaining_mcp_deadline(deadline, timeout_message).map_err(McpWaitError::Timeout)?;
    with_time_limit(answer, remaining, timeout_message, cancel)
}

/// `withTimeout`: the answer, or the timeout error after `timeout_ms`, or the cancel reason.
pub fn with_timeout<T: Send + 'static>(
    answer: &Mailbox<T>,
    timeout_ms: u64,
    timeout_message: &str,
    cancel: &CancelToken,
) -> Result<T, McpWaitError> {
    with_time_limit(
        answer,
        Duration::from_millis(timeout_ms),
        timeout_message,
        cancel,
    )
}

/// What decided a wait first (the TypeScript's `settled` flag).
enum WaitEnd {
    /// The caller's token, with its reason.
    Cancelled(CancelReason),
    /// The wait's own timer.
    Timeout,
}

/// [`with_timeout`] for an exact time limit, armed on zc-rt's timer queue (module text). The
/// first of the caller's token and the timer decides; a queued answer is taken before either.
pub fn with_time_limit<T: Send + 'static>(
    answer: &Mailbox<T>,
    limit: Duration,
    timeout_message: &str,
    cancel: &CancelToken,
) -> Result<T, McpWaitError> {
    if let Some(reason) = cancel.reason() {
        return Err(McpWaitError::Cancelled(reason));
    }
    let ended = CancelToken::new();
    let first = Arc::new(OnceLock::new());
    let _link = {
        let (ended, first) = (ended.clone(), first.clone());
        cancel.on_cancel(move |reason: &CancelReason| {
            let _ = first.set(WaitEnd::Cancelled(reason.clone()));
            ended.cancel(reason.clone());
        })
    };
    let _timer = {
        let (ended, first) = (ended.clone(), first.clone());
        SystemClock::new().schedule(
            limit,
            Box::new(move || {
                let _ = first.set(WaitEnd::Timeout);
                ended.cancel(CancelReason::Timeout);
            }),
        )
    };
    match answer.recv(&ended) {
        Ok(value) => Ok(value),
        Err(RtError::Cancelled(_)) => match first.get() {
            Some(WaitEnd::Cancelled(reason)) => Err(McpWaitError::Cancelled(reason.clone())),
            _ => Err(McpWaitError::Timeout(McpTimeoutError {
                message: timeout_message.to_string(),
            })),
        },
        Err(_) => Err(McpWaitError::Closed),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use zc_rt::mailbox;

    #[test]
    fn waits_end_by_answer_time_cancel_or_close() {
        let (tx, rx) = mailbox::<u32>();
        tx.send(7).expect("open");
        assert_eq!(with_timeout(&rx, 10, "late", &CancelToken::new()), Ok(7));
        let started = Instant::now();
        assert_eq!(
            with_timeout(&rx, 30, "late", &CancelToken::new()),
            Err(McpWaitError::Timeout(McpTimeoutError {
                message: "late".to_string()
            }))
        );
        assert!(started.elapsed() >= Duration::from_millis(30));
        let cancel = CancelToken::new();
        cancel.cancel(CancelReason::Other("Error: stop".to_string()));
        assert_eq!(
            with_timeout(&rx, 1_000, "late", &cancel),
            Err(McpWaitError::Cancelled(CancelReason::Other(
                "Error: stop".to_string()
            )))
        );
        drop(tx);
        assert_eq!(
            with_timeout(&rx, 1_000, "late", &CancelToken::new()),
            Err(McpWaitError::Closed)
        );
        let spent = create_mcp_deadline(-5);
        assert_eq!(spent.timeout_ms, 0);
        assert_eq!(
            remaining_mcp_deadline_ms(&spent, "gone").map_err(|e| e.message),
            Err("gone".to_string())
        );
        let (_keep, waiting) = mailbox::<u32>();
        assert!(matches!(
            wait_within_mcp_deadline(&waiting, &create_mcp_deadline(20), "t", &CancelToken::new()),
            Err(McpWaitError::Timeout(_))
        ));
    }

    /// The race of R-MCP-1, 200 times in the order of a tool call: the executor arms its timer
    /// (same length) on the process-wide queue and the adapter then takes its deadline and waits
    /// for the exact time left. Every wait ends with the executor's reason. A timed wait beside
    /// the queue lost this race (lanes/t2/STATUS.md, the control run).
    #[test]
    fn the_executors_timer_of_the_same_length_always_ends_the_wait_first() {
        let reason = CancelReason::Other("Error: Tool execution timed out after 3ms".to_string());
        let (mut executor, mut own, mut other) = (0, 0, 0);
        for _ in 0..200 {
            let (_keep, answer) = mailbox::<u32>();
            let call = CancelToken::new();
            let _executor_timer = {
                let (call, reason) = (call.clone(), reason.clone());
                SystemClock::new().schedule(
                    Duration::from_millis(3),
                    Box::new(move || {
                        call.cancel(reason);
                    }),
                )
            };
            let deadline = create_mcp_deadline(3);
            match wait_within_mcp_deadline(&answer, &deadline, "Request timed out", &call) {
                Err(McpWaitError::Cancelled(got)) if got == reason => executor += 1,
                Err(McpWaitError::Timeout(_)) => own += 1,
                _ => other += 1,
            }
        }
        assert_eq!((executor, own, other), (200, 0, 0));
    }

    /// The timer path: the wait's own timer ends it when no token fires (not before the limit),
    /// a token cancelled before the wait ends it at once, an answer before the limit is taken
    /// (and the sender thread ends).
    #[test]
    fn a_timed_wait_ends_by_its_timer_an_earlier_cancel_or_the_answer() {
        let (_keep, answer) = mailbox::<u32>();
        let token = CancelToken::new();
        let started = Instant::now();
        assert_eq!(
            with_time_limit(&answer, Duration::from_millis(5), "late", &token),
            Err(McpWaitError::Timeout(McpTimeoutError {
                message: "late".to_string()
            }))
        );
        assert!(started.elapsed() >= Duration::from_millis(5));
        token.cancel(CancelReason::User);
        assert_eq!(
            with_time_limit(&answer, Duration::from_secs(5), "late", &token),
            Err(McpWaitError::Cancelled(CancelReason::User))
        );
        let (tx, answered) = mailbox::<u32>();
        let later = CancelToken::new();
        let sender = std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(5));
            tx.send(9).expect("open");
        });
        assert_eq!(
            with_time_limit(&answered, Duration::from_secs(5), "late", &later),
            Ok(9)
        );
        sender.join().expect("the sender ends");
    }
}
