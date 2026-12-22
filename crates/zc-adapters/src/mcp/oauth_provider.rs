//! Port of `apps/zcode-cli/packages/adapters/src/mcp/oauth-provider.ts` (71 lines): the
//! run-time `AuthProvider` of an MCP server with `authorization_code` OAuth.
//!
//! Differences:
//! - The SDK's `AuthProvider` interface (`token()`, `onUnauthorized()`) is the trait
//!   [`McpAuthProvider`]; both methods block and take a cancel token.
//! - The configuration is the `client_id` of `McpOAuthConfig::AuthorizationCode` (the only
//!   field the original reads), passed as `static_client_id`.

use std::sync::Arc;

use zc_contracts::logging::logger::Logger;
use zc_rt::CancelToken;

use super::oauth_credentials::{
    McpOAuthCredentialStore, is_canonical_token_near_expiry_now, load_credential_pair, oauth_str,
};
use super::oauth_errors::{
    InteractiveAuthorizationRequiredInput, McpOAuthError, McpOAuthInteractiveRequiredReason,
    create_interactive_authorization_required_error,
};
use super::oauth_refresh::{
    FetchLike, RefreshMcpOAuthTokensInput, refresh_mcp_oauth_tokens_under_lock,
};

/// The SDK's `AuthProvider`.
pub trait McpAuthProvider: Send + Sync {
    /// The bearer token of the next request; `None` sends the request without one.
    fn token(&self, cancel: &CancelToken) -> Result<Option<String>, McpOAuthError>;
    /// Called once after a 401; makes the next `token()` return a usable token.
    fn on_unauthorized(&self, cancel: &CancelToken) -> Result<(), McpOAuthError>;
}

/// The input of [`create_mcp_oauth_token_provider`].
#[derive(Clone)]
pub struct CreateMcpOAuthTokenProviderInput {
    /// `config.clientId` of the `authorization_code` configuration.
    pub static_client_id: Option<String>,
    pub credential_store: Arc<dyn McpOAuthCredentialStore>,
    pub fetch_fn: Option<FetchLike>,
    pub key_prefix: String,
    pub logger: Option<Arc<dyn Logger>>,
    pub server_name: String,
    pub server_url: String,
}

struct McpOAuthTokenProvider {
    input: CreateMcpOAuthTokenProviderInput,
}

impl McpOAuthTokenProvider {
    fn refresh_input(&self, reactive: bool) -> RefreshMcpOAuthTokensInput {
        RefreshMcpOAuthTokensInput {
            credential_store: self.input.credential_store.clone(),
            fetch_fn: self.input.fetch_fn.clone(),
            key_prefix: self.input.key_prefix.clone(),
            logger: self.input.logger.clone(),
            reactive,
            server_name: self.input.server_name.clone(),
            server_url: self.input.server_url.clone(),
            static_client_id: self
                .input
                .static_client_id
                .clone()
                .filter(|id| !id.is_empty()),
        }
    }
}

impl McpAuthProvider for McpOAuthTokenProvider {
    fn token(&self, cancel: &CancelToken) -> Result<Option<String>, McpOAuthError> {
        let pair =
            load_credential_pair(self.input.credential_store.as_ref(), &self.input.key_prefix)?;
        // Without a token: `None`. The request goes out, gets a 401, and `on_unauthorized`
        // classifies it in one place.
        let Some(pair) = pair else { return Ok(None) };
        let Some(tokens) = &pair.tokens else {
            return Ok(None);
        };
        let access_token = oauth_str(tokens, "access_token")
            .unwrap_or_default()
            .to_string();
        if !is_canonical_token_near_expiry_now(pair.expires_at) {
            return Ok(Some(access_token));
        }
        // Near expiry: refresh proactively. Without a refresh token the current value carries
        // on until the 401; no refresh is invented.
        if oauth_str(tokens, "refresh_token").is_none_or(str::is_empty) {
            return Ok(Some(access_token));
        }
        refresh_mcp_oauth_tokens_under_lock(&self.refresh_input(false), cancel).map(Some)
    }

    fn on_unauthorized(&self, cancel: &CancelToken) -> Result<(), McpOAuthError> {
        let pair =
            load_credential_pair(self.input.credential_store.as_ref(), &self.input.key_prefix)?;
        let tokens = pair.and_then(|p| p.tokens);
        let has_refresh = tokens
            .as_ref()
            .and_then(|t| oauth_str(t, "refresh_token"))
            .is_some_and(|t| !t.is_empty());
        if !has_refresh {
            return Err(create_interactive_authorization_required_error(
                InteractiveAuthorizationRequiredInput {
                    cause: None,
                    reason: if tokens.is_some() {
                        McpOAuthInteractiveRequiredReason::NoRefreshToken
                    } else {
                        McpOAuthInteractiveRequiredReason::NoCredentials
                    },
                    required_scope: None,
                    resource_metadata_url: None,
                    server_name: self.input.server_name.clone(),
                },
            ));
        }
        // The contract is "the next token() returns a usable token"; the SDK ignores the
        // value. The result is published to canonical and the next token() reads it again.
        refresh_mcp_oauth_tokens_under_lock(&self.refresh_input(true), cancel).map(|_| ())
    }
}

/// The phase 1 run-time AuthProvider.
///
/// It implements only `token()` and `onUnauthorized()` and is NOT an `OAuthClientProvider`:
/// the transport therefore does no discovery, no DCR and no callback listener at connect, and
/// a 401 calls only our `on_unauthorized()` and retries once; the SDK's `auth()` takes no part,
/// so every refresh goes through our cross-process single-flight lock.
///
/// Never hand an `OAuthClientProvider` to a run-time transport: the SDK would wrap it, a 401
/// would go through the SDK's `auth()`, bypass the refresh lock, and the concurrent refresh
/// problem would return at once.
pub fn create_mcp_oauth_token_provider(
    input: CreateMcpOAuthTokenProviderInput,
) -> Arc<dyn McpAuthProvider> {
    Arc::new(McpOAuthTokenProvider { input })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mcp::oauth_credentials::memory_store::MemoryStore;

    #[test]
    fn token_and_unauthorized_without_credentials() {
        let store = Arc::new(MemoryStore::default());
        let provider = create_mcp_oauth_token_provider(CreateMcpOAuthTokenProviderInput {
            static_client_id: None,
            credential_store: store.clone(),
            fetch_fn: None,
            key_prefix: "mcp:x".into(),
            logger: None,
            server_name: "srv".into(),
            server_url: "http://127.0.0.1:9/mcp".into(),
        });
        let cancel = CancelToken::new();
        assert_eq!(provider.token(&cancel).expect("no error"), None);
        let e = provider.on_unauthorized(&cancel).expect_err("interactive");
        assert_eq!(
            e.message(),
            "MCP server srv requires interactive OAuth authorization (no_credentials)"
        );
        store.set(
            "mcp:x:tokens",
            r#"{"access_token":"a","token_type":"Bearer"}"#,
        );
        assert_eq!(
            provider.token(&cancel).expect("no error").as_deref(),
            Some("a")
        );
        let e = provider.on_unauthorized(&cancel).expect_err("interactive");
        assert_eq!(
            e.message(),
            "MCP server srv requires interactive OAuth authorization (no_refresh_token)"
        );
    }
}
