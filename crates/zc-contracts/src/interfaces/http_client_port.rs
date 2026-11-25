//! Port of `apps/zcode-cli/packages/contracts/src/interfaces/http-client.port.ts`: the network
//! I/O boundary.
//!
//! Differences from the TypeScript:
//! - `cause?: unknown` is an optional shared `dyn Error`.
//! - The port's method fails with [`HttpClientPortError`], whose code includes `cancelled`.
//! - `HttpClientRunOptions.signal` is the `cancel` parameter; the options keep `context`.
//! - Header records are ordered lists of name and value pairs (a JavaScript object keeps the
//!   insertion order).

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

/// What [`create_http_client_error`] builds an error from.
#[derive(Debug, Clone)]
pub struct HttpClientErrorDetails {
    pub code: HttpClientErrorCode,
    pub url: Option<String>,
    pub status: Option<i64>,
    pub message: String,
    pub cause: Option<Arc<dyn Error + Send + Sync>>,
}

/// `class HttpClientPortError extends Error` (`name` is `HttpClientPortError`).
#[derive(Debug, Clone)]
pub struct HttpClientPortError {
    pub code: HttpClientErrorCode,
    pub url: Option<String>,
    pub status: Option<i64>,
    pub message: String,
    pub cause: Option<Arc<dyn Error + Send + Sync>>,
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
#[derive(Debug, Clone, PartialEq, Default)]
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
#[derive(Debug, Clone, PartialEq, Eq)]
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
