//! Error and cancellation-reason types shared by every crate of the port.

use std::fmt;

/// Why a [`crate::CancelToken`] was cancelled. Mirrors the reasons the TypeScript code passes to
/// `AbortController.abort(reason)`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CancelReason {
    /// The user interrupted the work (Esc, Ctrl+C, a stop command).
    User,
    /// A deadline or idle timeout expired.
    Timeout,
    /// The process, session or owner is shutting down.
    Shutdown,
    /// Newer work replaced this work (a new turn, a retry, a replaced request).
    Superseded,
    /// Any other reason, with the text the TypeScript code would have used.
    Other(String),
}

impl fmt::Display for CancelReason {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            CancelReason::User => f.write_str("cancelled by the user"),
            CancelReason::Timeout => f.write_str("timed out"),
            CancelReason::Shutdown => f.write_str("shutting down"),
            CancelReason::Superseded => f.write_str("superseded"),
            CancelReason::Other(text) => f.write_str(text),
        }
    }
}

/// The error type of the runtime primitives. Crates above wrap it in their own error enums; the
/// `Cancelled` case must stay distinguishable all the way up (it is never reported as a failure).
#[derive(Debug)]
pub enum RtError {
    /// The operation observed a cancelled token.
    Cancelled(CancelReason),
    /// The other side of a mailbox or pipe is gone.
    Closed,
    /// An operating-system error.
    Io(std::io::Error),
    /// Anything else, as text.
    Other(String),
}

/// Result alias for the runtime primitives.
pub type RtResult<T> = Result<T, RtError>;

impl RtError {
    /// True for the `Cancelled` case.
    pub fn is_cancelled(&self) -> bool {
        matches!(self, RtError::Cancelled(_))
    }
}

impl fmt::Display for RtError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            RtError::Cancelled(reason) => write!(f, "cancelled: {reason}"),
            RtError::Closed => f.write_str("channel closed"),
            RtError::Io(err) => write!(f, "{err}"),
            RtError::Other(text) => f.write_str(text),
        }
    }
}

impl std::error::Error for RtError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            RtError::Io(err) => Some(err),
            _ => None,
        }
    }
}

impl From<std::io::Error> for RtError {
    fn from(err: std::io::Error) -> Self {
        RtError::Io(err)
    }
}
