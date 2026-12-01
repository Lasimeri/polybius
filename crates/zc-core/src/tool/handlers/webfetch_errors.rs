//! Port of `apps/zcode-cli/packages/core/src/tool/handlers/webfetch-errors.ts`: the errors of
//! WebFetch (a `ToolExecutionFailed` core error with a `webFetchCode`).

use std::error::Error;
use std::sync::Arc;

use serde_json::{Map, Value};
use zc_contracts::errors::index::{CoreErrorType, CreateCoreErrorOptions, create_core_error};

use crate::tool::handlers::webfetch_constants::WEBFETCH_TOOL_NAME;
use crate::tool::types::ToolError;

/// The kinds of WebFetch failure (`WEBFETCH_ERROR_CODE_MAP`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WebFetchErrorCode {
    /// `webfetch_invalid_url`
    InvalidUrl,
    /// `webfetch_unsupported_protocol`
    UnsupportedProtocol,
    /// `webfetch_credentials_in_url`
    CredentialsInUrl,
    /// `webfetch_missing_redirect_location`
    MissingRedirectLocation,
    /// `webfetch_unsafe_redirect`
    UnsafeRedirect,
    /// `webfetch_egress_blocked`
    EgressBlocked,
    /// `webfetch_too_many_redirects`
    TooManyRedirects,
    /// `webfetch_response_too_large`
    ResponseTooLarge,
    /// `webfetch_fetch_failed`
    FetchFailed,
    /// `webfetch_processing_failed`
    ProcessingFailed,
}

impl WebFetchErrorCode {
    /// The code in the error's context.
    pub fn as_str(self) -> &'static str {
        match self {
            WebFetchErrorCode::InvalidUrl => "webfetch_invalid_url",
            WebFetchErrorCode::UnsupportedProtocol => "webfetch_unsupported_protocol",
            WebFetchErrorCode::CredentialsInUrl => "webfetch_credentials_in_url",
            WebFetchErrorCode::MissingRedirectLocation => "webfetch_missing_redirect_location",
            WebFetchErrorCode::UnsafeRedirect => "webfetch_unsafe_redirect",
            WebFetchErrorCode::EgressBlocked => "webfetch_egress_blocked",
            WebFetchErrorCode::TooManyRedirects => "webfetch_too_many_redirects",
            WebFetchErrorCode::ResponseTooLarge => "webfetch_response_too_large",
            WebFetchErrorCode::FetchFailed => "webfetch_fetch_failed",
            WebFetchErrorCode::ProcessingFailed => "webfetch_processing_failed",
        }
    }
}

/// A WebFetch failure: `message` reaches the model; `context` is extended with the code and the
/// tool name; fetch and processing failures are retryable.
pub fn web_fetch_error(
    code: WebFetchErrorCode,
    message: &str,
    context: Map<String, Value>,
    cause: Option<Arc<dyn Error + Send + Sync>>,
) -> ToolError {
    let mut context = context;
    context.insert("webFetchCode".to_string(), Value::from(code.as_str()));
    context.insert("toolName".to_string(), Value::from(WEBFETCH_TOOL_NAME));
    Box::new(create_core_error(
        CoreErrorType::ToolExecutionFailed,
        message,
        Some(CreateCoreErrorOptions {
            cause,
            context: Some(context),
            recoverable: Some(true),
            retryable: Some(matches!(
                code,
                WebFetchErrorCode::FetchFailed | WebFetchErrorCode::ProcessingFailed
            )),
        }),
    ))
}

/// The `webFetchCode` of an error, if it has one.
pub fn web_fetch_error_code(error: &ToolError) -> Option<&str> {
    error
        .context
        .as_ref()?
        .get("webFetchCode")
        .and_then(Value::as_str)
}

/// A context record of string fields.
pub(crate) fn fields(pairs: &[(&str, Value)]) -> Map<String, Value> {
    pairs
        .iter()
        .map(|(key, value)| ((*key).to_string(), value.clone()))
        .collect()
}
