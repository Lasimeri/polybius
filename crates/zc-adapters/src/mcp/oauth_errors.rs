//! Port of `apps/zcode-cli/packages/adapters/src/mcp/oauth-errors.ts` (155 lines): the errors of
//! MCP OAuth and their classification as "interactive authorization needed".
//!
//! Differences:
//! - The original brands `Error` objects with `Symbol.for(...)` so that two copies of the
//!   adapter in one process agree; Rust has one copy, so the brand is the variant of
//!   [`McpOAuthError`]. The `cause` chain of the original is `Other { cause }`.
//! - The MCP SDK error classes the original classifies (`InsufficientScopeError`,
//!   `UnauthorizedError`, `SdkHttpError` with `ClientHttpAuthentication`) are variants here;
//!   their messages are the SDK's defaults (read, not probed).
//! - `Cancelled` is added (the OAuth functions block on HTTP and locks).

use std::fmt;

use serde::{Deserialize, Serialize};
use zc_rt::CancelReason;

pub const MCP_OAUTH_INTERACTIVE_REQUIRED_ERROR_CODE: &str = "MCP_OAUTH_INTERACTIVE_REQUIRED";
pub const MCP_OAUTH_TEMPORARY_REFRESH_FAILURE_ERROR_CODE: &str =
    "MCP_OAUTH_TEMPORARY_REFRESH_FAILURE";

/// Why interactive authorization is needed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum McpOAuthInteractiveRequiredReason {
    NoCredentials,
    NoRefreshToken,
    InvalidGrant,
    InvalidClient,
    InsufficientScope,
    Unauthorized,
    LegacyProviderSeam,
}

impl McpOAuthInteractiveRequiredReason {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::NoCredentials => "no_credentials",
            Self::NoRefreshToken => "no_refresh_token",
            Self::InvalidGrant => "invalid_grant",
            Self::InvalidClient => "invalid_client",
            Self::InsufficientScope => "insufficient_scope",
            Self::Unauthorized => "unauthorized",
            Self::LegacyProviderSeam => "legacy_provider_seam",
        }
    }
}

/// `McpOAuthInteractiveRequiredError` (code [`MCP_OAUTH_INTERACTIVE_REQUIRED_ERROR_CODE`]).
#[derive(Debug, Clone, PartialEq)]
pub struct McpOAuthInteractiveRequiredError {
    pub message: String,
    pub reason: McpOAuthInteractiveRequiredReason,
    pub required_scope: Option<String>,
    pub resource_metadata_url: Option<String>,
    pub cause: Option<Box<McpOAuthError>>,
}

/// `McpOAuthTemporaryRefreshFailureError` (code
/// [`MCP_OAUTH_TEMPORARY_REFRESH_FAILURE_ERROR_CODE`]).
#[derive(Debug, Clone, PartialEq)]
pub struct McpOAuthTemporaryRefreshFailureError {
    pub message: String,
    pub cause: Option<Box<McpOAuthError>>,
}

/// Every failure of the MCP OAuth files.
#[derive(Debug, Clone, PartialEq)]
pub enum McpOAuthError {
    InteractiveRequired(McpOAuthInteractiveRequiredError),
    TemporaryRefreshFailure(McpOAuthTemporaryRefreshFailureError),
    /// The SDK's `InsufficientScopeError` (HTTP 403 of Streamable HTTP).
    InsufficientScope {
        message: String,
        required_scope: Option<String>,
        resource_metadata_url: Option<String>,
    },
    /// The SDK's `UnauthorizedError`.
    Unauthorized(String),
    /// The SDK's `SdkHttpError` with `SdkErrorCode.ClientHttpAuthentication` (401 after retry).
    SdkHttpAuthentication(String),
    /// The SDK's `OAuthError`: an error answer of the authorization server (`code` is the
    /// OAuth `error`, the message its `error_description` or else the code).
    OAuth {
        code: String,
        message: String,
    },
    /// Any other error, with the error it wraps.
    Other {
        message: String,
        cause: Option<Box<McpOAuthError>>,
    },
    Cancelled(CancelReason),
}

impl McpOAuthError {
    /// A plain error without a cause.
    pub fn other(message: impl Into<String>) -> Self {
        McpOAuthError::Other {
            message: message.into(),
            cause: None,
        }
    }

    /// The error message (`error.message`).
    pub fn message(&self) -> String {
        match self {
            Self::InteractiveRequired(error) => error.message.clone(),
            Self::TemporaryRefreshFailure(error) => error.message.clone(),
            Self::InsufficientScope { message, .. }
            | Self::Unauthorized(message)
            | Self::SdkHttpAuthentication(message)
            | Self::OAuth { message, .. }
            | Self::Other { message, .. } => message.clone(),
            Self::Cancelled(reason) => format!("{reason:?}"),
        }
    }

    /// The `code` of the error, when it has one.
    pub fn code(&self) -> Option<&'static str> {
        match self {
            Self::InteractiveRequired(_) => Some(MCP_OAUTH_INTERACTIVE_REQUIRED_ERROR_CODE),
            Self::TemporaryRefreshFailure(_) => {
                Some(MCP_OAUTH_TEMPORARY_REFRESH_FAILURE_ERROR_CODE)
            }
            _ => None,
        }
    }
}

impl fmt::Display for McpOAuthError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.message())
    }
}

impl std::error::Error for McpOAuthError {}

/// The input of [`create_interactive_authorization_required_error`].
#[derive(Debug, Clone)]
pub struct InteractiveAuthorizationRequiredInput {
    pub cause: Option<McpOAuthError>,
    pub reason: McpOAuthInteractiveRequiredReason,
    pub required_scope: Option<String>,
    pub resource_metadata_url: Option<String>,
    pub server_name: String,
}

pub fn create_interactive_authorization_required_error(
    input: InteractiveAuthorizationRequiredInput,
) -> McpOAuthError {
    McpOAuthError::InteractiveRequired(McpOAuthInteractiveRequiredError {
        message: format!(
            "MCP server {} requires interactive OAuth authorization ({})",
            input.server_name,
            input.reason.as_str()
        ),
        reason: input.reason,
        required_scope: input.required_scope.filter(|scope| !scope.is_empty()),
        resource_metadata_url: input.resource_metadata_url.filter(|url| !url.is_empty()),
        cause: input.cause.map(Box::new),
    })
}

/// A network or 5xx failure of a reactive refresh.
///
/// It must stay apart from "interactive required": a temporary failure of the authorization
/// server does not mean the grant is gone, and turning it into interactive authorization would
/// interrupt the user for nothing; returning the old token the resource server already
/// rejected would surely give a second 401.
pub fn create_temporary_refresh_failure_error(
    cause: Option<McpOAuthError>,
    server_name: &str,
) -> McpOAuthError {
    McpOAuthError::TemporaryRefreshFailure(McpOAuthTemporaryRefreshFailureError {
        message: format!("MCP server {server_name} OAuth token refresh failed temporarily"),
        cause: cause.map(Box::new),
    })
}

pub fn is_interactive_authorization_required_error(error: &McpOAuthError) -> bool {
    matches!(error, McpOAuthError::InteractiveRequired(_))
}

pub fn is_temporary_refresh_failure_error(error: &McpOAuthError) -> bool {
    matches!(error, McpOAuthError::TemporaryRefreshFailure(_))
}

/// What made interactive authorization necessary.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct InteractiveAuthorizationTrigger {
    pub reason: McpOAuthInteractiveRequiredReason,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub required_scope: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub resource_metadata_url: Option<String>,
}

/// Classifies a connect-time or run-time error as "interactive authorization needed".
///
/// With a plain AuthProvider the SDK can only give these deterministic authentication errors:
/// our own "interactive required" (token missing, invalid_grant, invalid_client); the 401 after
/// the retry (`SdkHttpError(ClientHttpAuthentication)`); `UnauthorizedError` without
/// `onUnauthorized` (defensive path); the Streamable HTTP 403 `InsufficientScopeError` (with
/// requiredScope). A temporary refresh failure is explicitly not among them: it must keep the
/// credentials and fail as it is.
pub fn classify_interactive_authorization_trigger(
    error: &McpOAuthError,
) -> Option<InteractiveAuthorizationTrigger> {
    match error {
        McpOAuthError::TemporaryRefreshFailure(_) => None,
        McpOAuthError::InteractiveRequired(error) => Some(InteractiveAuthorizationTrigger {
            reason: error.reason,
            required_scope: error.required_scope.clone().filter(|s| !s.is_empty()),
            resource_metadata_url: error
                .resource_metadata_url
                .clone()
                .filter(|s| !s.is_empty()),
        }),
        McpOAuthError::InsufficientScope {
            required_scope,
            resource_metadata_url,
            ..
        } => Some(InteractiveAuthorizationTrigger {
            reason: McpOAuthInteractiveRequiredReason::InsufficientScope,
            required_scope: required_scope.clone().filter(|s| !s.is_empty()),
            resource_metadata_url: resource_metadata_url.clone().filter(|s| !s.is_empty()),
        }),
        McpOAuthError::Unauthorized(_) | McpOAuthError::SdkHttpAuthentication(_) => {
            Some(InteractiveAuthorizationTrigger {
                reason: McpOAuthInteractiveRequiredReason::Unauthorized,
                required_scope: None,
                resource_metadata_url: None,
            })
        }
        // The cause chain: the SDK wraps errors at several seams, so the classification
        // cannot look at the outermost one only.
        McpOAuthError::Other {
            cause: Some(cause), ..
        } => classify_interactive_authorization_trigger(cause),
        McpOAuthError::Other { cause: None, .. }
        | McpOAuthError::OAuth { .. }
        | McpOAuthError::Cancelled(_) => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const PROBE: &str = include_str!("../../../../lanes/t22/leaves_probe.out");

    fn expect(op: &str) -> &'static str {
        let prefix = format!("err\t{op}\t");
        let line = PROBE
            .lines()
            .find(|line| line.starts_with(&prefix))
            .expect("every step has a probe row");
        &line[prefix.len()..]
    }

    fn interactive(reason: McpOAuthInteractiveRequiredReason, scope: &str) -> McpOAuthError {
        create_interactive_authorization_required_error(InteractiveAuthorizationRequiredInput {
            cause: None,
            reason,
            required_scope: Some(scope.to_string()),
            resource_metadata_url: (!scope.is_empty()).then(|| "http://127.0.0.1/m".to_string()),
            server_name: "srv".to_string(),
        })
    }

    fn classify(error: &McpOAuthError) -> String {
        serde_json::to_string(&classify_interactive_authorization_trigger(error))
            .expect("plain data serializes")
    }

    #[test]
    fn errors_match_probe() {
        let e1 = interactive(McpOAuthInteractiveRequiredReason::InvalidGrant, "a b");
        let McpOAuthError::InteractiveRequired(fields) = &e1 else {
            panic!("interactive error expected");
        };
        let got = serde_json::json!([
            e1.message(),
            e1.code(),
            fields.reason,
            fields.required_scope,
            fields.resource_metadata_url
        ]);
        assert_eq!(got.to_string(), expect("interactive"));
        let e2 = create_temporary_refresh_failure_error(None, "srv");
        let got = serde_json::json!([e2.message(), e2.code()]);
        assert_eq!(got.to_string(), expect("temporary"));
        assert_eq!(classify(&e1), expect("classify interactive"));
        assert_eq!(classify(&e2), expect("classify temporary"));
        let wrapped = McpOAuthError::Other {
            message: "x".into(),
            cause: Some(Box::new(e1.clone())),
        };
        assert_eq!(classify(&wrapped), expect("classify wrapped"));
        assert_eq!(
            classify(&McpOAuthError::other("x")),
            expect("classify plain")
        );
        let e3 = interactive(McpOAuthInteractiveRequiredReason::NoCredentials, "");
        assert_eq!(classify(&e3), expect("classify empty scope"));
    }
}
