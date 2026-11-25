//! Port of `packages/shared/src/api.ts`: the HTTP client interface of the shared services and
//! its error class.
//!
//! Differences from the TypeScript:
//! - `RequestInit` is spelled out as the fields the callers use (method, headers, body,
//!   redirect) over the types of `zc_net::fetch`; `Response` is `zc_net::fetch::FetchResponse`.
//! - `request` blocks and takes a cancel token (the `signal` of `RequestInit`). It fails with
//!   [`SharedError`]: an [`ApiError`] is `SharedError::Api`, an abort is `SharedError::Cancelled`.
//! - `cause` is kept as the text of the underlying error (`String(cause)`), since an arbitrary
//!   JavaScript value has no Rust form.

use std::fmt;

use zc_net::fetch::{FetchBody, FetchResponse, RedirectMode};
use zc_net::headers::Headers;
use zc_rt::CancelToken;

use crate::errors::SharedError;

/// `RequestInit` plus a timeout.
#[derive(Default)]
pub struct ApiRequestInit {
    /// The HTTP method; `GET` when absent.
    pub method: Option<String>,
    /// The request headers.
    pub headers: Headers,
    /// The request body.
    pub body: Option<FetchBody>,
    /// How redirects are handled; the client's default when absent.
    pub redirect: Option<RedirectMode>,
    /// The timeout of the whole request, in milliseconds.
    pub timeout_ms: Option<u64>,
}

/// The HTTP client the shared services call.
pub trait ApiClient: Send + Sync {
    /// Sends one request. `input` is the URL (`string | URL`, as its `href`).
    fn request(
        &self,
        input: &str,
        init: ApiRequestInit,
        cancel: &CancelToken,
    ) -> Result<FetchResponse, SharedError>;
}

/// The constructor options of [`ApiError`].
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ApiErrorOptions {
    /// The error message.
    pub message: String,
    /// The request URL.
    pub url: String,
    /// The request method; `GET` when absent.
    pub method: Option<String>,
    /// The response status, when a response arrived.
    pub status: Option<u16>,
    /// The response headers, when a response arrived.
    pub response_headers: Option<Vec<(String, String)>>,
    /// The underlying error, as text.
    pub cause: Option<String>,
}

/// A failed API request (`class ApiError extends Error`, `name = "ApiError"`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ApiError {
    /// The error message.
    pub message: String,
    /// The request URL.
    pub url: String,
    /// The request method, upper case.
    pub method: String,
    /// The response status, when a response arrived.
    pub status: Option<u16>,
    /// The response headers, when a response arrived.
    pub response_headers: Option<Vec<(String, String)>>,
    /// The underlying error, as text.
    pub cause: Option<String>,
}

impl ApiError {
    /// The class name, `"ApiError"`.
    pub const NAME: &'static str = "ApiError";

    /// `new ApiError(options)`.
    pub fn new(options: ApiErrorOptions) -> ApiError {
        ApiError {
            message: options.message,
            url: options.url,
            method: options
                .method
                .as_deref()
                .unwrap_or("GET")
                .to_uppercase(),
            status: options.status,
            response_headers: options.response_headers,
            cause: options.cause,
        }
    }
}

impl fmt::Display for ApiError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.message)
    }
}

impl std::error::Error for ApiError {}

impl From<ApiError> for SharedError {
    fn from(error: ApiError) -> Self {
        SharedError::Api(error)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn method_defaults_to_get_and_is_upper_cased() {
        let error = ApiError::new(ApiErrorOptions {
            message: "boom".to_owned(),
            url: "https://example.test/a".to_owned(),
            ..ApiErrorOptions::default()
        });
        assert_eq!(error.method, "GET");
        assert_eq!(error.to_string(), "boom");
        let error = ApiError::new(ApiErrorOptions {
            message: "nope".to_owned(),
            url: "https://example.test/b".to_owned(),
            method: Some("post".to_owned()),
            status: Some(500),
            ..ApiErrorOptions::default()
        });
        assert_eq!(error.method, "POST");
        assert_eq!(error.status, Some(500));
        let shared: SharedError = error.into();
        assert_eq!(shared.to_string(), "nope");
    }
}
