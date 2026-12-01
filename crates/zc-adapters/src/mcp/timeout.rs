//! Port of `apps/zcode-cli/packages/adapters/src/mcp/timeout.ts`: deadlines of MCP waits.
//!
//! Differences (threads, not promises): a "promise" is a [`Mailbox`] its producer posts the
//! one answer into; [`with_timeout`] waits for it, for the time limit or for the cancel token,
//! whichever comes first, and never cancels the producer (the TypeScript only stops the
//! waiter too). A cancelled wait returns the token's reason (`signal.reason`); the producer
//! gone without an answer is [`McpWaitError::Closed`].

use std::fmt;
use std::time::{Duration, Instant};

use zc_rt::{CancelReason, CancelToken, Mailbox, RtError};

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

/// `waitWithinMcpDeadline`: [`with_timeout`] for the time left of `deadline`.
pub fn wait_within_mcp_deadline<T: Send + 'static>(
    answer: &Mailbox<T>,
    deadline: &McpDeadline,
    timeout_message: &str,
    cancel: &CancelToken,
) -> Result<T, McpWaitError> {
    let remaining =
        remaining_mcp_deadline_ms(deadline, timeout_message).map_err(McpWaitError::Timeout)?;
    with_timeout(answer, remaining, timeout_message, cancel)
}

/// `withTimeout`: the answer, or the timeout error after `timeout_ms`, or the cancel reason.
pub fn with_timeout<T: Send + 'static>(
    answer: &Mailbox<T>,
    timeout_ms: u64,
    timeout_message: &str,
    cancel: &CancelToken,
) -> Result<T, McpWaitError> {
    if let Some(reason) = cancel.reason() {
        return Err(McpWaitError::Cancelled(reason));
    }
    match answer.recv_timeout(Duration::from_millis(timeout_ms), cancel) {
        Ok(Some(value)) => Ok(value),
        Ok(None) => Err(McpWaitError::Timeout(McpTimeoutError {
            message: timeout_message.to_string(),
        })),
        Err(RtError::Cancelled(reason)) => Err(McpWaitError::Cancelled(reason)),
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
}
