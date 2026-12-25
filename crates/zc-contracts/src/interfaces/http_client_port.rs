//! Port of `apps/zcode-cli/packages/contracts/src/interfaces/http-client.port.ts`: the network
//! I/O boundary.
//!
//! Differences from the TypeScript:
//! - `cause?: unknown` is an optional shared `dyn Error`.
//! - The port's method fails with [`HttpClientPortError`], whose code includes `cancelled`.
//! - `HttpClientRunOptions.signal` is the `cancel` parameter; the options keep `context`.
//! - Header records are ordered lists of name and value pairs (a JavaScript object keeps the
//!   insertion order).
//! - The debug texts of the error, its details, the request and the response name an address and
//!   a body by their lengths and a header by its name and its value's length.

use std::error::Error;
use std::fmt;
use std::sync::Arc;

use serde::{Deserialize, Serialize};
use zc_rt::{CancelReason, CancelToken};

use crate::tracing::tracer::{ExecutionContext, TraceContext};

/// `"GET" | "HEAD" | "POST"`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum HttpClientMethod {
    /// `"GET"`
    #[serde(rename = "GET")]
    Get,
    /// `"HEAD"`
    #[serde(rename = "HEAD")]
    Head,
    /// `"POST"`
    #[serde(rename = "POST")]
    Post,
}

/// `"manual" | "follow"`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum HttpClientRedirectPolicy {
    /// `"manual"`
    #[serde(rename = "manual")]
    Manual,
    /// `"follow"`
    #[serde(rename = "follow")]
    Follow,
}

/// `"public"`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum HttpClientEgressPolicy {
    /// `"public"`
    #[serde(rename = "public")]
    Public,
}

/// Why a request failed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum HttpClientErrorCode {
    /// `"invalid_url"`
    #[serde(rename = "invalid_url")]
    InvalidUrl,
    /// `"unsupported_protocol"`
    #[serde(rename = "unsupported_protocol")]
    UnsupportedProtocol,
    /// `"timeout"`
    #[serde(rename = "timeout")]
    Timeout,
    /// `"cancelled"`
    #[serde(rename = "cancelled")]
    Cancelled,
    /// `"too_large"`
    #[serde(rename = "too_large")]
    TooLarge,
    /// `"egress_blocked"`
    #[serde(rename = "egress_blocked")]
    EgressBlocked,
    /// `"network_error"`
    #[serde(rename = "network_error")]
    NetworkError,
    /// `"proxy_error"`
    #[serde(rename = "proxy_error")]
    ProxyError,
}

/// The length of an address or a body, for a debug text: either can hold a password or a token,
/// and this crate has no cut for an address (`zc_net::url::address_for_message` has).
struct Length(usize);

impl fmt::Debug for Length {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{} bytes", self.0)
    }
}

/// What [`create_http_client_error`] builds an error from.
#[derive(Clone)]
pub struct HttpClientErrorDetails {
    pub code: HttpClientErrorCode,
    pub url: Option<String>,
    pub status: Option<i64>,
    pub message: String,
    pub cause: Option<Arc<dyn Error + Send + Sync>>,
}

/// The address by its length, the cause by its message.
impl fmt::Debug for HttpClientErrorDetails {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("HttpClientErrorDetails")
            .field("code", &self.code)
            .field("url", &self.url.as_ref().map(|url| Length(url.len())))
            .field("status", &self.status)
            .field("message", &self.message)
            .field("cause", &self.cause.as_ref().map(ToString::to_string))
            .finish()
    }
}

/// `class HttpClientPortError extends Error` (`name` is `HttpClientPortError`).
#[derive(Clone)]
pub struct HttpClientPortError {
    pub code: HttpClientErrorCode,
    pub url: Option<String>,
    pub status: Option<i64>,
    pub message: String,
    pub cause: Option<Arc<dyn Error + Send + Sync>>,
}

/// The address by its length, the cause by its message.
impl fmt::Debug for HttpClientPortError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("HttpClientPortError")
            .field("code", &self.code)
            .field("url", &self.url.as_ref().map(|url| Length(url.len())))
            .field("status", &self.status)
            .field("message", &self.message)
            .field("cause", &self.cause.as_ref().map(ToString::to_string))
            .finish()
    }
}

impl HttpClientPortError {
    /// The error class name.
    pub const NAME: &'static str = "HttpClientPortError";

    pub fn new(details: HttpClientErrorDetails) -> HttpClientPortError {
        HttpClientPortError {
            code: details.code,
            url: details.url,
            status: details.status,
            message: details.message,
            cause: details.cause,
        }
    }
}

impl fmt::Display for HttpClientPortError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.message)
    }
}

impl Error for HttpClientPortError {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        self.cause
            .as_deref()
            .map(|cause| cause as &(dyn Error + 'static))
    }
}

impl From<CancelReason> for HttpClientPortError {
    fn from(reason: CancelReason) -> Self {
        HttpClientPortError::new(HttpClientErrorDetails {
            code: HttpClientErrorCode::Cancelled,
            url: None,
            status: None,
            message: reason.to_string(),
            cause: None,
        })
    }
}

/// `createHttpClientError(details)`.
pub fn create_http_client_error(details: HttpClientErrorDetails) -> HttpClientPortError {
    HttpClientPortError::new(details)
}

/// `isHttpClientPortError(error)`.
pub fn is_http_client_port_error(error: &(dyn Error + 'static)) -> bool {
    error.downcast_ref::<HttpClientPortError>().is_some()
}

/// One request.
#[derive(Clone, PartialEq, Default)]
pub struct HttpClientRequest {
    pub url: String,
    pub method: Option<HttpClientMethod>,
    pub headers: Option<Vec<(String, String)>>,
    pub body: Option<Vec<u8>>,
    pub timeout_ms: Option<i64>,
    pub max_response_bytes: Option<i64>,
    pub redirect: Option<HttpClientRedirectPolicy>,
    pub egress_policy: Option<HttpClientEgressPolicy>,
    pub trace: Option<TraceContext>,
}

/// The names of headers with the length of each value, for a debug text.
struct HeaderLengths<'a>(&'a [(String, String)]);

impl fmt::Debug for HeaderLengths<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let lengths = self.0.iter();
        f.debug_map()
            .entries(lengths.map(|(name, value)| (name, Length(value.len()))))
            .finish()
    }
}

/// The address and the body by their lengths, the headers by name and length.
impl fmt::Debug for HttpClientRequest {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("HttpClientRequest")
            .field("url", &Length(self.url.len()))
            .field("method", &self.method)
            .field("headers", &self.headers.as_deref().map(HeaderLengths))
            .field("body", &self.body.as_ref().map(|body| Length(body.len())))
            .field("timeout_ms", &self.timeout_ms)
            .field("max_response_bytes", &self.max_response_bytes)
            .field("redirect", &self.redirect)
            .field("egress_policy", &self.egress_policy)
            .field("trace", &self.trace)
            .finish()
    }
}

/// How the request left the machine.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HttpClientEgressInfo {
    pub proxied: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub proxy_source: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub proxy_host: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub no_proxy_matched: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub custom_ca: Option<bool>,
}

/// The response, read whole.
#[derive(Clone, PartialEq, Eq)]
pub struct HttpClientResponse {
    pub url: String,
    pub status: i64,
    pub status_text: String,
    pub headers: Vec<(String, String)>,
    pub body: Vec<u8>,
    pub bytes: i64,
    pub duration_ms: i64,
    pub egress: Option<HttpClientEgressInfo>,
}

/// The address and the body by their lengths, the headers by name and length.
impl fmt::Debug for HttpClientResponse {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("HttpClientResponse")
            .field("url", &Length(self.url.len()))
            .field("status", &self.status)
            .field("status_text", &self.status_text)
            .field("headers", &HeaderLengths(&self.headers))
            .field("body", &Length(self.body.len()))
            .field("bytes", &self.bytes)
            .field("duration_ms", &self.duration_ms)
            .field("egress", &self.egress)
            .finish()
    }
}

/// The `options` of [`HttpClientPort::request`] (`signal` is the `cancel` parameter).
#[derive(Clone, Default)]
pub struct HttpClientRunOptions {
    pub context: Option<ExecutionContext>,
}

/// The network I/O boundary.
pub trait HttpClientPort: Send + Sync {
    fn request(
        &self,
        request: &HttpClientRequest,
        options: &HttpClientRunOptions,
        cancel: &CancelToken,
    ) -> Result<HttpClientResponse, HttpClientPortError>;
}

#[cfg(test)]
mod tests {
    use super::*;

    /// No debug text of the four types holds an address, a header's value or a body. The failure
    /// says which type leaked what, never the text.
    #[test]
    fn the_debug_texts_hold_no_address_no_header_value_and_no_body() {
        const URL: &str = "http://someone:hidden-word@127.0.0.1/a?key=hidden-word";
        const SECRET: &str = "hidden-word";
        let details = |cause| HttpClientErrorDetails {
            code: HttpClientErrorCode::EgressBlocked,
            url: Some(URL.to_string()),
            status: Some(502),
            message: "blocked".to_string(),
            cause,
        };
        let inner: Arc<dyn Error + Send + Sync> = Arc::new(create_http_client_error(details(None)));
        let headers = vec![("x-key".to_string(), SECRET.to_string())];
        let request = HttpClientRequest {
            url: URL.to_string(),
            headers: Some(headers.clone()),
            body: Some(SECRET.as_bytes().to_vec()),
            ..HttpClientRequest::default()
        };
        let response = HttpClientResponse {
            url: URL.to_string(),
            status: 200,
            status_text: "OK".to_string(),
            headers,
            body: SECRET.as_bytes().to_vec(),
            bytes: 11,
            duration_ms: 1,
            egress: None,
        };
        // A list of bytes prints as numbers.
        let numbers = format!("{:?}", SECRET.as_bytes());
        let numbers = numbers.trim_matches(['[', ']']);
        let mut leaks = Vec::new();
        for (what, text, named) in [
            ("the details", format!("{:?}", details(None)), "54 bytes"),
            (
                "the error",
                format!("{:?}", create_http_client_error(details(None))),
                "54 bytes",
            ),
            (
                "the error's cause",
                format!("{:?}", create_http_client_error(details(Some(inner)))),
                "blocked",
            ),
            ("the request", format!("{request:?}"), "x-key"),
            ("the response", format!("{response:?}"), "x-key"),
        ] {
            if text.contains(SECRET) {
                leaks.push(format!("{what}: a secret as text"));
            }
            if text.contains(numbers) {
                leaks.push(format!("{what}: a secret as numbers"));
            }
            if !text.contains(named) {
                leaks.push(format!("{what}: lacks {named}"));
            }
        }
        assert!(leaks.is_empty(), "{}", leaks.join("; "));
    }

    #[test]
    fn errors_keep_their_details() {
        let error = create_http_client_error(HttpClientErrorDetails {
            code: HttpClientErrorCode::EgressBlocked,
            url: Some("http://127.0.0.1/".to_string()),
            status: None,
            message: "blocked".to_string(),
            cause: None,
        });
        assert_eq!(error.to_string(), "blocked");
        assert!(is_http_client_port_error(&error));
        assert!(!is_http_client_port_error(&std::io::Error::other("x")));
        let cancelled = HttpClientPortError::from(CancelReason::User);
        assert_eq!(cancelled.code, HttpClientErrorCode::Cancelled);
        assert_eq!(
            serde_json::to_value(HttpClientErrorCode::ProxyError).expect("serializes"),
            serde_json::json!("proxy_error")
        );
    }
}
