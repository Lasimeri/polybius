//! The error type of `zc-net`.
//!
//! The port has no TypeScript file for this: it replaces the failures that Node's `fetch` and
//! undici raise (`TypeError: fetch failed` with a `cause.code`, `AbortError`, `TimeoutError`,
//! TLS verification errors). [`NetError::code`] gives the Node-style code (`ECONNRESET`,
//! `ENOTFOUND`, `CERT_HAS_EXPIRED`, ...) that the failure classifiers of the TypeScript code
//! match on, so the callers keep the same decisions without parsing messages.
//!
//! `Cancelled` is never logged or shown as a failure (docs/PORTING.md section 6).

use std::fmt;
use std::io;

use zc_rt::{CancelReason, CancelToken, RtError};

/// The stage of a request that a [`NetError::Timeout`] belongs to.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Phase {
    /// Name resolution.
    Dns,
    /// TCP connection set-up (all addresses of the host).
    Connect,
    /// TLS handshake.
    Tls,
    /// Writing the request head and body.
    Request,
    /// Waiting for the response status line and headers.
    Headers,
    /// Waiting for the next piece of a response body (the stream idle timeout).
    Body,
    /// The whole request, body included (the total timeout).
    Total,
}

impl Phase {
    /// A short lowercase name, used in messages.
    pub fn name(self) -> &'static str {
        match self {
            Phase::Dns => "dns lookup",
            Phase::Connect => "connect",
            Phase::Tls => "tls handshake",
            Phase::Request => "request write",
            Phase::Headers => "response headers",
            Phase::Body => "response body",
            Phase::Total => "request",
        }
    }
}

impl fmt::Display for Phase {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.name())
    }
}

/// Everything that can go wrong between a URL and a response body.
#[derive(Debug)]
pub enum NetError {
    /// The cancel token fired. Never reported as a failure.
    Cancelled(CancelReason),
    /// A timeout of the given phase expired.
    Timeout(Phase),
    /// The URL could not be parsed or cannot be requested (the text says why).
    InvalidUrl(String),
    /// Name resolution failed.
    Dns {
        /// The host that was looked up.
        host: String,
        /// The resolver's message.
        message: String,
    },
    /// No address of the host accepted a connection.
    Connect {
        /// `host:port` that was dialled.
        target: String,
        /// The error of the last attempt.
        source: io::Error,
    },
    /// The TLS handshake or a TLS record failed.
    Tls {
        /// A Node-style code such as `CERT_HAS_EXPIRED` (contains `CERT` or `TLS`, or is `UNABLE_TO_VERIFY_LEAF_SIGNATURE`: the codes `isTlsFailure` accepts).
        code: &'static str,
        /// The underlying message.
        message: String,
    },
    /// The peer sent something that is not valid HTTP/1.1, or a limit was exceeded.
    Protocol(String),
    /// An HTTP status that the caller turned into an error (`Response::error_for_status`).
    Status {
        /// The status code.
        status: u16,
        /// The reason phrase as sent by the server.
        status_text: String,
    },
    /// A feature this client does not implement (compressed bodies, unknown schemes).
    Unsupported(String),
    /// A body is larger than the limit the caller gave.
    TooLarge {
        /// The limit in bytes.
        limit: usize,
    },
    /// More redirects than allowed.
    TooManyRedirects {
        /// The limit that was exceeded.
        limit: u8,
    },
    /// Any other socket error.
    Io(io::Error),
}

/// Result alias of the crate.
pub type NetResult<T> = Result<T, NetError>;

impl NetError {
    /// True for the `Cancelled` case.
    pub fn is_cancelled(&self) -> bool {
        matches!(self, NetError::Cancelled(_))
    }

    /// True for any timeout.
    pub fn is_timeout(&self) -> bool {
        matches!(self, NetError::Timeout(_))
    }

    /// True for a TLS failure (certificate or handshake).
    pub fn is_tls(&self) -> bool {
        matches!(self, NetError::Tls { .. })
    }

    /// The Node-style error code that the TypeScript failure classifiers look for.
    pub fn code(&self) -> &'static str {
        match self {
            NetError::Cancelled(_) => "ABORT_ERR",
            NetError::Timeout(_) => "ETIMEDOUT",
            NetError::InvalidUrl(_) => "ERR_INVALID_URL",
            NetError::Dns { .. } => "ENOTFOUND",
            NetError::Connect { source, .. } => match io_code(source) {
                "UND_ERR_SOCKET" => "ECONNREFUSED",
                code => code,
            },
            NetError::Tls { code, .. } => code,
            NetError::Protocol(_) => "ERR_HTTP_PROTOCOL",
            NetError::Status { .. } => "ERR_HTTP_STATUS",
            NetError::Unsupported(_) => "ERR_UNSUPPORTED",
            NetError::TooLarge { .. } => "ERR_BODY_TOO_LARGE",
            NetError::TooManyRedirects { .. } => "ERR_TOO_MANY_REDIRECTS",
            NetError::Io(err) => io_code(err),
        }
    }

    /// Turns an I/O error that ended a blocking call into the right error: when `cancel` has
    /// fired the call was interrupted on purpose, so the result is `Cancelled`, never a network
    /// failure (the rule of docs/FOUNDATIONS.md section f08).
    pub fn from_io_checked(err: io::Error, cancel: &CancelToken) -> NetError {
        match cancel.reason() {
            Some(reason) => NetError::Cancelled(reason),
            None => NetError::Io(err),
        }
    }
}

/// The Node-style code of an I/O error: the errno name when the operating system gave one,
/// otherwise a code derived from the error kind.
pub fn io_code(err: &io::Error) -> &'static str {
    if let Some(errno) = err.raw_os_error() {
        match errno {
            libc::ECONNREFUSED => return "ECONNREFUSED",
            libc::ECONNRESET => return "ECONNRESET",
            libc::ECONNABORTED => return "ECONNABORTED",
            libc::EPIPE => return "EPIPE",
            libc::ETIMEDOUT => return "ETIMEDOUT",
            libc::EHOSTUNREACH => return "EHOSTUNREACH",
            libc::ENETUNREACH => return "ENETUNREACH",
            libc::EADDRNOTAVAIL => return "EADDRNOTAVAIL",
            libc::EADDRINUSE => return "EADDRINUSE",
            libc::EMFILE => return "EMFILE",
            libc::ENOTCONN => return "ENOTCONN",
            _ => {}
        }
    }
    match err.kind() {
        io::ErrorKind::ConnectionRefused => "ECONNREFUSED",
        io::ErrorKind::ConnectionReset => "ECONNRESET",
        io::ErrorKind::ConnectionAborted => "ECONNABORTED",
        io::ErrorKind::BrokenPipe => "EPIPE",
        io::ErrorKind::TimedOut => "ETIMEDOUT",
        io::ErrorKind::NotConnected => "ENOTCONN",
        _ => "UND_ERR_SOCKET",
    }
}

impl fmt::Display for NetError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            NetError::Cancelled(reason) => write!(f, "The operation was aborted: {reason}"),
            NetError::Timeout(phase) => write!(f, "The {phase} timed out"),
            NetError::InvalidUrl(text) => write!(f, "Invalid URL: {text}"),
            NetError::Dns { host, message } => {
                write!(f, "getaddrinfo ENOTFOUND {host}: {message}")
            }
            NetError::Connect { target, source } => {
                write!(f, "connect {} {target}: {source}", io_code(source))
            }
            NetError::Tls { code, message } => write!(f, "TLS error {code}: {message}"),
            NetError::Protocol(text) => write!(f, "HTTP protocol error: {text}"),
            NetError::Status {
                status,
                status_text,
            } => {
                if status_text.is_empty() {
                    write!(f, "HTTP status {status}")
                } else {
                    write!(f, "HTTP status {status} {status_text}")
                }
            }
            NetError::Unsupported(text) => write!(f, "Unsupported: {text}"),
            NetError::TooLarge { limit } => {
                write!(f, "Response body exceeds the limit of {limit} bytes")
            }
            NetError::TooManyRedirects { limit } => {
                write!(f, "Too many redirects (limit {limit})")
            }
            NetError::Io(err) => write!(f, "{} {err}", io_code(err)),
        }
    }
}

impl std::error::Error for NetError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            NetError::Connect { source, .. } => Some(source),
            NetError::Io(err) => Some(err),
            _ => None,
        }
    }
}

impl From<io::Error> for NetError {
    fn from(err: io::Error) -> Self {
        NetError::Io(err)
    }
}

impl From<RtError> for NetError {
    fn from(err: RtError) -> Self {
        match err {
            RtError::Cancelled(reason) => NetError::Cancelled(reason),
            RtError::Closed => NetError::Protocol("internal channel closed".to_string()),
            RtError::Io(err) => NetError::Io(err),
            RtError::Other(text) => NetError::Protocol(text),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn codes_follow_the_node_names() {
        let refused = io::Error::from_raw_os_error(libc::ECONNREFUSED);
        let err = NetError::Connect {
            target: "127.0.0.1:9".into(),
            source: refused,
        };
        assert_eq!(err.code(), "ECONNREFUSED");
        assert_eq!(
            NetError::Io(io::Error::from_raw_os_error(libc::ECONNRESET)).code(),
            "ECONNRESET"
        );
        assert_eq!(
            NetError::Io(io::ErrorKind::BrokenPipe.into()).code(),
            "EPIPE"
        );
        assert_eq!(
            NetError::Io(io::ErrorKind::UnexpectedEof.into()).code(),
            "UND_ERR_SOCKET"
        );
        assert_eq!(
            NetError::Dns {
                host: "x".into(),
                message: "m".into()
            }
            .code(),
            "ENOTFOUND"
        );
        assert_eq!(NetError::Timeout(Phase::Connect).code(), "ETIMEDOUT");
        assert_eq!(NetError::Cancelled(CancelReason::User).code(), "ABORT_ERR");
        let tls = NetError::Tls {
            code: "CERT_HAS_EXPIRED",
            message: "expired".into(),
        };
        assert_eq!(tls.code(), "CERT_HAS_EXPIRED");
        assert!(tls.is_tls());
    }

    #[test]
    fn connect_without_an_errno_still_reports_a_connect_code() {
        let err = NetError::Connect {
            target: "h:1".into(),
            source: io::Error::other("no route"),
        };
        assert_eq!(err.code(), "ECONNREFUSED");
    }

    #[test]
    fn display_texts_are_stable() {
        assert_eq!(
            NetError::Timeout(Phase::Body).to_string(),
            "The response body timed out"
        );
        assert_eq!(
            NetError::Timeout(Phase::Dns).to_string(),
            "The dns lookup timed out"
        );
        assert_eq!(
            NetError::Status {
                status: 429,
                status_text: "Too Many Requests".into()
            }
            .to_string(),
            "HTTP status 429 Too Many Requests"
        );
        assert_eq!(
            NetError::Status {
                status: 599,
                status_text: String::new()
            }
            .to_string(),
            "HTTP status 599"
        );
        assert_eq!(
            NetError::TooLarge { limit: 10 }.to_string(),
            "Response body exceeds the limit of 10 bytes"
        );
        assert_eq!(
            NetError::Cancelled(CancelReason::User).to_string(),
            "The operation was aborted: cancelled by the user"
        );
        assert_eq!(
            NetError::InvalidUrl("x".into()).to_string(),
            "Invalid URL: x"
        );
    }

    #[test]
    fn conversions_keep_cancellation_distinguishable() {
        let err: NetError = RtError::Cancelled(CancelReason::Shutdown).into();
        assert!(err.is_cancelled());
        let err: NetError = RtError::Io(io::ErrorKind::TimedOut.into()).into();
        assert_eq!(err.code(), "ETIMEDOUT");
        let err: NetError = io::Error::from(io::ErrorKind::ConnectionReset).into();
        assert!(!err.is_cancelled() && !err.is_timeout());
        let err: NetError = RtError::Other("boom".into()).into();
        assert_eq!(err.to_string(), "HTTP protocol error: boom");
    }

    #[test]
    fn io_error_after_a_fired_token_is_a_cancellation() {
        let token = CancelToken::new();
        let plain = NetError::from_io_checked(io::ErrorKind::ConnectionReset.into(), &token);
        assert!(matches!(plain, NetError::Io(_)));
        token.cancel(CancelReason::User);
        let cancelled = NetError::from_io_checked(io::ErrorKind::ConnectionReset.into(), &token);
        assert!(matches!(cancelled, NetError::Cancelled(CancelReason::User)));
    }

    #[test]
    fn source_exposes_the_io_error() {
        use std::error::Error;
        let err = NetError::Io(io::ErrorKind::BrokenPipe.into());
        assert!(err.source().is_some());
        assert!(NetError::Protocol("x".into()).source().is_none());
    }
}
