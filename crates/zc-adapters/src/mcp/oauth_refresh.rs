//! Port of `apps/zcode-cli/packages/adapters/src/mcp/oauth-refresh.ts` (287 lines): the token
//! refresh under a cross-process single-flight lock.
//!
//! The MCP SDK auth helpers the original imports (`discoverOAuthServerInfo`,
//! `selectResourceURL`, `refreshAuthorization`) are not a Rust crate; they are written here
//! from the requests and answers of SDK 2.0.0 recorded in `lanes/t22/sdk_auth_probe.out`
//! (`sdk_auth_probe.ts` against a server of the probe on 127.0.0.1).
//!
//! Differences:
//! - `withFileLock` is `zc_libs::fsx::FileLock::acquire_with` with the 45 s budget (default
//!   retry delays and ownerless grace); the in-process FIFO queue of `withFileLock` in front of
//!   the OS lock is not reproduced (callers of one process poll the lock themselves).
//! - Discovery: an OpenID configuration is not checked against the OIDC metadata schema (the
//!   SDK rejects one without `jwks_uri`, `subject_types_supported`,
//!   `id_token_signing_alg_values_supported`); the discovery URLs of an authorization server
//!   with a path beyond the first one are read, not probed. A 5xx of a well-known URL fails
//!   the discovery (read, not probed).
//! - RECORDED DEVIATION: a refused token answer that is no OAuth error gives the SDK text `HTTP
//!   <status>: Invalid OAuth error response: <error>. Raw body: <N> bytes`: the SDK prints the
//!   body, which may echo a token. A parse error of the engine that quotes the answer (`... is
//!   not valid JSON`) is `the answer is not valid JSON` for the same reason; the parse errors
//!   that give a position, and the schema's texts, are the original's
//!   (`lanes/t23/engine_errors_oauth_probe.out`, node v26.15.0; 24.14.0 is not measured).
//! - A token answer without `access_token` / `token_type` is an error with
//!   the text `Invalid token response: missing access_token or token_type`, not zod's issues.
//! - `client_secret_post` is used only when the metadata lists it and not
//!   `client_secret_basic` (read, not probed); a secret without a list is Basic (probed).
//! - `process.pid` in the log context is `std::process::id()`.

use std::path::Path;
use std::sync::Arc;

use serde_json::{Map, Value};
use zc_contracts::logging::logger::{LogContext, Logger};
use zc_libs::fsx::{FileLock, FileLockOptions, FsxError};
use zc_net::fetch::{FetchBody, FetchRequest};
use zc_net::url::{Url, address_for_message, form_urlencode};
use zc_rt::CancelToken;
use zc_schema::object::object;
use zc_schema::schema::{Schema, string};

use super::oauth_credentials::{
    CanonicalInvalidationScope, CredentialPairSnapshot, McpOAuthCredentialStore,
    OAuthClientInformationMixed, OAuthTokens, PublishCanonicalCredentialsInput,
    invalidate_canonical_credentials, load_credential_pair, oauth_str,
    publish_canonical_credentials,
};
use super::oauth_errors::{
    InteractiveAuthorizationRequiredInput, McpOAuthError, McpOAuthInteractiveRequiredReason,
    create_interactive_authorization_required_error, create_temporary_refresh_failure_error,
};
use super::oauth_lease::{sanitize_key_prefix, sibling_path};
use super::oauth_shared::{
    LoadDiscoveryRecordOptions, OAuthDiscoveryState, load_discovery_record, save_discovery_record,
};
use crate::network::proxy_fetch::{
    NetworkFetch, NetworkProxyFetchOptions, create_network_proxy_fetch,
};

/// The acquire budget of the refresh lock.
///
/// It must cover the network budget inside the lock (one discovery and one token request), or
/// waiters time out before the winner published its result. The default of `withFileLock` is
/// only 8 seconds, not enough.
const REFRESH_LOCK_MAX_WAIT_MS: u64 = 45_000;

/// The protocol version header the SDK sends on discovery requests.
pub(crate) const MCP_PROTOCOL_VERSION_HEADER_VALUE: &str = "2025-11-25";

/// The SDK's `FetchLike`.
pub type FetchLike = NetworkFetch;

/// The input of [`refresh_mcp_oauth_tokens_under_lock`].
#[derive(Clone)]
pub struct RefreshMcpOAuthTokensInput {
    pub credential_store: Arc<dyn McpOAuthCredentialStore>,
    pub fetch_fn: Option<FetchLike>,
    pub key_prefix: String,
    pub logger: Option<Arc<dyn Logger>>,
    /// Reactive = started by `onUnauthorized` after a 401.
    ///
    /// It decides what a network failure means: a proactive refresh (near expiry) may fail
    /// soft and return the current token, which the resource server has not rejected yet; a
    /// reactive one cannot: the token was just rejected, returning it surely gives a second
    /// 401 and `ClientHttpAuthentication`, and would turn a temporary AS failure into
    /// interactive authorization.
    pub reactive: bool,
    pub server_name: String,
    pub server_url: String,
    /// The statically configured clientId. With one, `invalid_client` cannot be healed by
    /// interactive authorization.
    pub static_client_id: Option<String>,
}

/// The authorization server metadata and the checked resource.
#[derive(Debug, Clone, PartialEq)]
pub struct ResolvedAsMetadata {
    pub authorization_server_url: String,
    pub metadata: Option<Map<String, Value>>,
    pub resource: Option<String>,
}

fn fetch_of(fetch_fn: Option<&FetchLike>) -> FetchLike {
    fetch_fn
        .cloned()
        .unwrap_or_else(|| create_network_proxy_fetch(NetworkProxyFetchOptions::default()))
}

fn net_error(error: impl std::fmt::Display) -> McpOAuthError {
    McpOAuthError::other(error.to_string())
}

fn interactive(
    reason: McpOAuthInteractiveRequiredReason,
    server_name: &str,
    cause: Option<McpOAuthError>,
) -> McpOAuthError {
    create_interactive_authorization_required_error(InteractiveAuthorizationRequiredInput {
        cause,
        reason,
        required_scope: None,
        resource_metadata_url: None,
        server_name: server_name.to_string(),
    })
}

fn access_token_of(pair: &CredentialPairSnapshot) -> Option<String> {
    pair.tokens
        .as_ref()
        .map(|t| oauth_str(t, "access_token").unwrap_or_default().to_string())
}

/// Refreshes the access token inside the cross-process single-flight lock and returns a usable
/// access token.
///
/// The concurrent refresh problem: several CLI processes share one credential file; the file
/// lock of the store covers credential reads and writes, not the network token exchange. When
/// the access token expires, every process refreshes with the same refresh token at once,
/// trips the rotation reuse detection of the authorization server, the whole token family is
/// revoked, and everything degrades to a new authorization.
pub fn refresh_mcp_oauth_tokens_under_lock(
    input: &RefreshMcpOAuthTokensInput,
    cancel: &CancelToken,
) -> Result<String, McpOAuthError> {
    let store = input.credential_store.as_ref();
    let observed_generation =
        load_credential_pair(store, &input.key_prefix)?.and_then(|pair| pair.generation);
    let lock_path = resolve_refresh_lock_path(&store.file_path(), &input.key_prefix);
    let options = FileLockOptions {
        max_wait_ms: REFRESH_LOCK_MAX_WAIT_MS,
        ..FileLockOptions::default()
    };
    match FileLock::acquire_with(Path::new(&lock_path), cancel, &options) {
        Ok(lock) => {
            let result = refresh_locked(input, observed_generation.as_deref(), cancel);
            lock.release();
            result
        }
        Err(FsxError::Cancelled(reason)) => Err(McpOAuthError::Cancelled(reason)),
        Err(timeout @ FsxError::LockTimeout { .. }) => {
            // A lock timeout is not a failed refresh: the winner may have published already.
            // Read again; a new generation with a token is used as it is.
            let current = load_credential_pair(store, &input.key_prefix)?;
            if let Some(current) = current
                && current.tokens.is_some()
                && current.generation != observed_generation
                && let Some(token) = access_token_of(&current)
            {
                return Ok(token);
            }
            Err(create_temporary_refresh_failure_error(
                Some(net_error(timeout)),
                &input.server_name,
            ))
        }
        Err(other) => Err(net_error(other)),
    }
}

fn refresh_locked(
    input: &RefreshMcpOAuthTokensInput,
    observed_generation: Option<&str>,
    cancel: &CancelToken,
) -> Result<String, McpOAuthError> {
    let store = input.credential_store.as_ref();
    let current = load_credential_pair(store, &input.key_prefix)?;

    // Coalescing: someone refreshed while this one waited; reuse it, no second request. This
    // is the key against rotation reuse detection.
    if let Some(current) = &current
        && current.tokens.is_some()
        && current.generation.as_deref() != observed_generation
        && let Some(token) = access_token_of(current)
    {
        return Ok(token);
    }
    let Some(current) = current.filter(|c| c.tokens.is_some()) else {
        // The generation changed but the winner left no token (it got invalid_grant, say):
        // this is not "no credentials" to return silently; it must become interactive.
        return Err(interactive(
            McpOAuthInteractiveRequiredReason::NoCredentials,
            &input.server_name,
            None,
        ));
    };
    let tokens = current.tokens.clone().unwrap_or_default();
    let refresh_token = oauth_str(&tokens, "refresh_token")
        .filter(|t| !t.is_empty())
        .map(str::to_string);
    let (Some(refresh_token), Some(client_information)) =
        (refresh_token, current.client_information.clone())
    else {
        return Err(interactive(
            McpOAuthInteractiveRequiredReason::NoRefreshToken,
            &input.server_name,
            None,
        ));
    };

    let fetch = fetch_of(input.fetch_fn.as_ref());
    let resolved = match resolve_as_metadata(
        store,
        &fetch,
        &input.key_prefix,
        &input.server_url,
        current.issuer.as_deref(),
        cancel,
    ) {
        Ok(resolved) => resolved,
        Err(McpOAuthError::Cancelled(reason)) => return Err(McpOAuthError::Cancelled(reason)),
        // A failed discovery never counts as a lost grant.
        Err(error) => return fail_soft(input, &current, error),
    };

    let refreshed = refresh_authorization(
        &fetch,
        &resolved.authorization_server_url,
        &RefreshAuthorizationOptions {
            metadata: resolved.metadata.clone(),
            client_information: client_information.clone(),
            refresh_token: refresh_token.clone(),
            resource: resolved.resource.clone(),
        },
        cancel,
    );
    let next = match refreshed {
        Ok(next) => next,
        Err(McpOAuthError::Cancelled(reason)) => return Err(McpOAuthError::Cancelled(reason)),
        Err(error) => return handle_refresh_failure(input, &current, error),
    };
    let published = publish_canonical_credentials(
        store,
        &input.key_prefix,
        PublishCanonicalCredentialsInput {
            client_information,
            issuer: current.issuer.clone().filter(|i| !i.is_empty()),
            obtained_at: None,
            published_by: format!("refresh:{}", input.key_prefix),
            tokens: next.clone(),
        },
    )?;
    if let Some(logger) = &input.logger {
        let mut extra = Map::new();
        extra.insert(
            "credentialKeyPrefix".into(),
            input.key_prefix.clone().into(),
        );
        extra.insert("mcpServerName".into(), input.server_name.clone().into());
        extra.insert("processId".into(), std::process::id().into());
        extra.insert(
            "publishedGeneration".into(),
            published
                .generation
                .chars()
                .take(12)
                .collect::<String>()
                .into(),
        );
        extra.insert("reactive".into(), input.reactive.into());
        extra.insert(
            "refreshTokenRotated".into(),
            (oauth_str(&next, "refresh_token") != Some(refresh_token.as_str())).into(),
        );
        extra.insert("status".into(), "completed".into());
        logger.info(
            "MCP OAuth access token refreshed",
            Some(&LogContext {
                event: Some("mcp.oauth.refresh.completed".into()),
                extra,
                ..LogContext::default()
            }),
        );
    }
    Ok(oauth_str(&next, "access_token")
        .unwrap_or_default()
        .to_string())
}

fn handle_refresh_failure(
    input: &RefreshMcpOAuthTokensInput,
    current: &CredentialPairSnapshot,
    error: McpOAuthError,
) -> Result<String, McpOAuthError> {
    let oauth_error_code = match &error {
        McpOAuthError::OAuth { code, .. } => Some(code.clone()),
        _ => None,
    };
    if let Some(logger) = &input.logger {
        let mut extra = Map::new();
        extra.insert(
            "credentialKeyPrefix".into(),
            input.key_prefix.clone().into(),
        );
        extra.insert(
            "credentialSource".into(),
            serde_json::to_value(current.source).unwrap_or(Value::Null),
        );
        extra.insert("mcpServerName".into(), input.server_name.clone().into());
        if let Some(code) = &oauth_error_code {
            extra.insert("oauthErrorCode".into(), code.clone().into());
        }
        extra.insert("processId".into(), std::process::id().into());
        extra.insert("reactive".into(), input.reactive.into());
        extra.insert("status".into(), "failed".into());
        logger.warn(
            "MCP OAuth access token refresh failed",
            Some(&LogContext {
                event: Some("mcp.oauth.refresh.failed".into()),
                extra,
                ..LogContext::default()
            }),
        );
    }
    let store = input.credential_store.as_ref();
    match oauth_error_code.as_deref() {
        Some("invalid_grant") => {
            // A deterministic loss: the refresh token was revoked or expired. CAS-clear the
            // tokens, keep the client as the seed of a new authorization.
            if let Some(raw) = &current.raw {
                invalidate_canonical_credentials(
                    store,
                    &input.key_prefix,
                    raw,
                    CanonicalInvalidationScope::Tokens,
                )?;
            }
            Err(interactive(
                McpOAuthInteractiveRequiredReason::InvalidGrant,
                &input.server_name,
                Some(error),
            ))
        }
        Some("invalid_client") | Some("unauthorized_client") => {
            if input
                .static_client_id
                .as_deref()
                .is_some_and(|id| !id.is_empty())
            {
                // invalid_client of a statically configured client cannot heal through
                // interactive authorization: phase 2 would use the same client again, a loop.
                // It is reported as a configuration error.
                return Err(McpOAuthError::Other {
                    message: format!(
                        "MCP server {} OAuth client was rejected by the authorization server \
                         (invalid_client). The configured clientId is not usable; fix the MCP \
                         oauth configuration.",
                        input.server_name
                    ),
                    cause: Some(Box::new(error)),
                });
            }
            if let Some(raw) = &current.raw {
                invalidate_canonical_credentials(
                    store,
                    &input.key_prefix,
                    raw,
                    CanonicalInvalidationScope::All,
                )?;
            }
            Err(interactive(
                McpOAuthInteractiveRequiredReason::InvalidClient,
                &input.server_name,
                Some(error),
            ))
        }
        _ => fail_soft(input, current, error),
    }
}

/// A non-deterministic failure (network, 5xx, `server_error`).
///
/// Proactive returns the current token: it has not been rejected, the request goes on and the
/// 401 path keeps the last word. Reactive must fail temporarily: the current token was just
/// rejected and would surely give another 401.
fn fail_soft(
    input: &RefreshMcpOAuthTokensInput,
    current: &CredentialPairSnapshot,
    error: McpOAuthError,
) -> Result<String, McpOAuthError> {
    match access_token_of(current) {
        Some(token) if !input.reactive => Ok(token),
        _ => Err(create_temporary_refresh_failure_error(
            Some(error),
            &input.server_name,
        )),
    }
}

/// Resolves the authorization server metadata and the checked resource.
///
/// The discovery record has a TTL and is shared with phase 2; the `resource` must be computed
/// and sent with the refresh (RFC 8707). The SDK's own refresh sends it; bypassing `auth()`
/// means adding it here, or the audience binding is lost.
pub fn resolve_as_metadata(
    credential_store: &dyn McpOAuthCredentialStore,
    fetch: &FetchLike,
    key_prefix: &str,
    server_url: &str,
    issuer: Option<&str>,
    cancel: &CancelToken,
) -> Result<ResolvedAsMetadata, McpOAuthError> {
    let cached = load_discovery_record(
        credential_store,
        key_prefix,
        &LoadDiscoveryRecordOptions {
            expected_issuer: issuer.filter(|i| !i.is_empty()).map(str::to_string),
            now: None,
            ttl_ms: None,
        },
    )?;
    let discovered = match cached {
        Some(cached) => cached,
        None => {
            let discovered = discover_oauth_server_info(fetch, server_url, cancel)?;
            save_discovery_record(credential_store, key_prefix, &discovered, now_ms())?;
            discovered
        }
    };
    let resource = select_resource_url(
        server_url,
        discovered
            .get("resourceMetadata")
            .and_then(Value::as_object),
    )?;
    Ok(ResolvedAsMetadata {
        authorization_server_url: discovered
            .get("authorizationServerUrl")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string(),
        metadata: discovered
            .get("authorizationServerMetadata")
            .and_then(Value::as_object)
            .cloned(),
        resource,
    })
}

fn now_ms() -> f64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as f64)
        .unwrap_or_default()
}

/// The refresh lock path.
///
/// It must differ from the credentials file: inside the lock `publish_canonical_credentials`
/// locks credentials.json itself; the same path would deadlock on re-entry. The basename holds
/// only the hash and hyphens (no colon in Windows file names).
pub fn resolve_refresh_lock_path(credentials_file_path: &str, key_prefix: &str) -> String {
    sibling_path(
        credentials_file_path,
        &format!("{}.refresh", sanitize_key_prefix(key_prefix)),
    )
}

// ---- the SDK auth helpers -------------------------------------------------------------

fn parse_url(value: &str) -> Result<Url, McpOAuthError> {
    // A RECORDED DEVIATION: without user name, password and the content of the query.
    let named = || address_for_message(value);
    Url::parse(value).map_err(|e| McpOAuthError::other(format!("Invalid URL: {} ({e})", named())))
}

fn get_json(
    fetch: &FetchLike,
    url: &str,
    accept: Option<&str>,
    cancel: &CancelToken,
) -> Result<Option<Map<String, Value>>, McpOAuthError> {
    let mut request =
        FetchRequest::get(url).header("MCP-Protocol-Version", MCP_PROTOCOL_VERSION_HEADER_VALUE);
    if let Some(accept) = accept {
        request = request.header("Accept", accept);
    }
    let response = fetch(request, cancel).map_err(net_error)?;
    let status = response.status;
    // The SDK asks the next address after a 4xx and after a 502 (a proxy that reaches no server;
    // rows "refresh, proxy answers 502" of lanes/t23/mcp_fetch_node_probe.out).
    if (400..500).contains(&status) || status == 502 {
        return Ok(None);
    }
    if !response.ok() {
        return Err(McpOAuthError::other(format!(
            "HTTP {status} trying to load well-known OAuth metadata"
        )));
    }
    let value = response.json().map_err(net_error)?;
    Ok(value.as_object().cloned())
}

fn well_known(base: &Url, name: &str, path: &str) -> String {
    let path = path.trim_end_matches('/');
    format!("{}/.well-known/{name}{path}", base.origin())
}

/// `discoverOAuthServerInfo(serverUrl)`: the protected resource metadata (RFC 9728) and the
/// authorization server metadata (RFC 8414, then OpenID).
pub fn discover_oauth_server_info(
    fetch: &FetchLike,
    server_url: &str,
    cancel: &CancelToken,
) -> Result<OAuthDiscoveryState, McpOAuthError> {
    let server = parse_url(server_url)?;
    let path = server.pathname().to_string();
    let mut resource_metadata = None;
    let mut prm_urls = Vec::new();
    if path != "/" {
        prm_urls.push(well_known(&server, "oauth-protected-resource", &path));
    }
    prm_urls.push(well_known(&server, "oauth-protected-resource", ""));
    for url in prm_urls {
        cancel
            .check()
            .map_err(|e| McpOAuthError::other(e.to_string()))?;
        if let Some(found) = get_json(fetch, &url, None, cancel)? {
            resource_metadata = Some(found);
            break;
        }
    }
    let authorization_server_url = resource_metadata
        .as_ref()
        .and_then(|m| m.get("authorization_servers"))
        .and_then(Value::as_array)
        .and_then(|servers| servers.first())
        .and_then(Value::as_str)
        .map(str::to_string)
        .unwrap_or_else(|| format!("{}/", server.origin()));
    let as_url = parse_url(&authorization_server_url)?;
    let as_path = as_url.pathname().trim_end_matches('/').to_string();
    let discovery_urls = if as_path.is_empty() {
        vec![
            well_known(&as_url, "oauth-authorization-server", ""),
            well_known(&as_url, "openid-configuration", ""),
        ]
    } else {
        vec![
            well_known(&as_url, "oauth-authorization-server", &as_path),
            well_known(&as_url, "openid-configuration", &as_path),
            format!(
                "{}{as_path}/.well-known/openid-configuration",
                as_url.origin()
            ),
        ]
    };
    let mut metadata = None;
    for url in discovery_urls {
        if let Some(found) = get_json(fetch, &url, Some("application/json"), cancel)? {
            metadata = Some(found);
            break;
        }
    }
    let mut state = Map::new();
    state.insert(
        "authorizationServerUrl".into(),
        Value::String(authorization_server_url),
    );
    if let Some(metadata) = metadata {
        state.insert(
            "authorizationServerMetadata".into(),
            Value::Object(metadata),
        );
    }
    if let Some(resource_metadata) = resource_metadata {
        state.insert("resourceMetadata".into(), Value::Object(resource_metadata));
    }
    Ok(state)
}

/// `selectResourceURL(serverUrl, provider, resourceMetadata)` without a provider hook.
pub fn select_resource_url(
    server_url: &str,
    resource_metadata: Option<&Map<String, Value>>,
) -> Result<Option<String>, McpOAuthError> {
    let Some(metadata) = resource_metadata else {
        return Ok(None);
    };
    let server = parse_url(server_url)?;
    let default_resource = server.without_fragment();
    let Some(configured) = metadata.get("resource").and_then(Value::as_str) else {
        return Ok(None);
    };
    let configured_url = parse_url(configured)?;
    let with_slash = |p: &str| {
        if p.ends_with('/') {
            p.to_string()
        } else {
            format!("{p}/")
        }
    };
    let allowed = server.origin() == configured_url.origin()
        && with_slash(server.pathname()).starts_with(&with_slash(configured_url.pathname()));
    if !allowed {
        let expected = parse_url(&default_resource)?;
        return Err(McpOAuthError::other(format!(
            "Protected resource {} does not match expected {}{} (or origin)",
            configured_url.href(),
            expected.origin(),
            expected.pathname()
        )));
    }
    Ok(Some(configured_url.href()))
}

/// The options of [`refresh_authorization`].
#[derive(Debug, Clone)]
pub struct RefreshAuthorizationOptions {
    pub metadata: Option<Map<String, Value>>,
    pub client_information: OAuthClientInformationMixed,
    pub refresh_token: String,
    pub resource: Option<String>,
}

/// The token endpoint of an authorization server.
pub(crate) fn token_endpoint(
    authorization_server_url: &str,
    metadata: Option<&Map<String, Value>>,
) -> Result<String, McpOAuthError> {
    if let Some(endpoint) = metadata
        .and_then(|m| m.get("token_endpoint"))
        .and_then(Value::as_str)
    {
        return Ok(endpoint.to_string());
    }
    let base = parse_url(authorization_server_url)?;
    Ok(base.join("/token").map_err(net_error)?.href())
}

const BASE64: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

/// Standard base64 with padding.
pub(crate) fn base64_encode(bytes: &[u8]) -> String {
    let mut out = String::new();
    for chunk in bytes.chunks(3) {
        let b = [
            chunk[0],
            *chunk.get(1).unwrap_or(&0),
            *chunk.get(2).unwrap_or(&0),
        ];
        let n = (u32::from(b[0]) << 16) | (u32::from(b[1]) << 8) | u32::from(b[2]);
        for i in 0..4 {
            if i <= chunk.len() {
                out.push(BASE64[(n >> (18 - 6 * i) & 63) as usize] as char);
            } else {
                out.push('=');
            }
        }
    }
    out
}

/// `OAuthErrorResponseSchema` of the SDK (@modelcontextprotocol/core 2.0.0).
fn oauth_error_response_schema() -> Schema {
    object([
        ("error", string()),
        ("error_description", string().optional()),
        ("error_uri", string().optional()),
    ])
}

/// Posts a token request with the client authentication of the SDK and parses the tokens.
pub(crate) fn token_request(
    fetch: &FetchLike,
    url: &str,
    mut params: Vec<(String, String)>,
    metadata: Option<&Map<String, Value>>,
    client: &OAuthClientInformationMixed,
    cancel: &CancelToken,
) -> Result<OAuthTokens, McpOAuthError> {
    let client_id = oauth_str(client, "client_id")
        .unwrap_or_default()
        .to_string();
    let secret = oauth_str(client, "client_secret").filter(|s| !s.is_empty());
    let supported: Vec<&str> = metadata
        .and_then(|m| m.get("token_endpoint_auth_methods_supported"))
        .and_then(Value::as_array)
        .map(|a| a.iter().filter_map(Value::as_str).collect())
        .unwrap_or_default();
    let mut request = FetchRequest::new("POST", url)
        .header("Content-Type", "application/x-www-form-urlencoded")
        .header("Accept", "application/json");
    match secret {
        Some(secret)
            if supported.contains(&"client_secret_post")
                && !supported.contains(&"client_secret_basic") =>
        {
            params.push(("client_id".into(), client_id));
            params.push(("client_secret".into(), secret.to_string()));
        }
        Some(secret) => {
            let credentials = base64_encode(format!("{client_id}:{secret}").as_bytes());
            request = request.header("Authorization", &format!("Basic {credentials}"));
        }
        None => params.push(("client_id".into(), client_id)),
    }
    request.body = Some(FetchBody::Text(form_urlencode(&params)));
    let response = fetch(request, cancel).map_err(net_error)?;
    let status = response.status;
    let ok = response.ok();
    let text = response.text().map_err(net_error)?;
    if !ok {
        let body = zc_json::js_parse::js_json_parse(&text)
            .map_err(|error| {
                // Only the texts with this end quote the answer; the others give a position.
                if error.ends_with(" is not valid JSON") {
                    "SyntaxError: the answer is not valid JSON".to_string()
                } else {
                    format!("SyntaxError: {error}")
                }
            })
            .and_then(|body| {
                let parsed = oauth_error_response_schema().parse(&body);
                parsed.map_err(|error| error.message())
            });
        return Err(match body {
            Ok(body) => {
                let member = |name: &str| body.get(name).and_then(Value::as_str);
                let code = member("error").unwrap_or_default().to_string();
                let message = member("error_description").unwrap_or(&code).to_string();
                McpOAuthError::OAuth { code, message }
            }
            Err(error) => McpOAuthError::OAuth {
                code: "server_error".into(),
                message: format!(
                    "HTTP {status}: Invalid OAuth error response: {error}. Raw body: {} bytes",
                    text.len()
                ),
            },
        });
    }
    let tokens = serde_json::from_str::<Value>(&text)
        .ok()
        .and_then(|v| v.as_object().cloned())
        .filter(|t| {
            t.get("access_token").is_some_and(Value::is_string)
                && t.get("token_type").is_some_and(Value::is_string)
        })
        .ok_or_else(|| {
            McpOAuthError::other("Invalid token response: missing access_token or token_type")
        })?;
    Ok(tokens)
}

/// `refreshAuthorization(authorizationServerUrl, options)`: the refresh grant. The old refresh
/// token is kept when the answer has none.
pub fn refresh_authorization(
    fetch: &FetchLike,
    authorization_server_url: &str,
    options: &RefreshAuthorizationOptions,
    cancel: &CancelToken,
) -> Result<OAuthTokens, McpOAuthError> {
    let url = token_endpoint(authorization_server_url, options.metadata.as_ref())?;
    let mut params = vec![
        ("grant_type".to_string(), "refresh_token".to_string()),
        ("refresh_token".to_string(), options.refresh_token.clone()),
    ];
    if let Some(resource) = &options.resource {
        params.push(("resource".into(), resource.clone()));
    }
    let tokens = token_request(
        fetch,
        &url,
        params,
        options.metadata.as_ref(),
        &options.client_information,
        cancel,
    )?;
    let mut merged = Map::new();
    merged.insert(
        "refresh_token".into(),
        Value::String(options.refresh_token.clone()),
    );
    for (key, value) in tokens {
        merged.insert(key, value);
    }
    Ok(merged)
}

/// A server of the tests on 127.0.0.1 with a port the system assigns: answers by
/// `METHOD /path` and records every request as the probe does.
#[cfg(test)]
pub(crate) mod test_server {
    use std::io::{BufRead, BufReader, Read, Write};
    use std::net::TcpListener;
    use std::sync::{Arc, Mutex};

    pub(crate) type Replies = Arc<Mutex<Vec<(String, u16, String)>>>;

    pub(crate) struct TestServer {
        pub(crate) base: String,
        pub(crate) port: u16,
        pub(crate) replies: Replies,
        pub(crate) seen: Arc<Mutex<Vec<String>>>,
    }

    impl TestServer {
        pub(crate) fn start() -> TestServer {
            let listener = TcpListener::bind("127.0.0.1:0").expect("bind 127.0.0.1");
            let port = listener.local_addr().expect("address").port();
            let replies: Replies = Arc::default();
            let seen: Arc<Mutex<Vec<String>>> = Arc::default();
            let (r, s) = (replies.clone(), seen.clone());
            zc_rt::registry::spawn("t22-test-server", move || {
                for stream in listener.incoming() {
                    let Ok(mut stream) = stream else { break };
                    let mut reader = BufReader::new(stream.try_clone().expect("clone"));
                    let mut line = String::new();
                    if reader.read_line(&mut line).is_err() {
                        continue;
                    }
                    let mut parts = line.split_whitespace();
                    let method = parts.next().unwrap_or_default().to_string();
                    let target = parts.next().unwrap_or_default().to_string();
                    let mut headers = Vec::new();
                    loop {
                        let mut h = String::new();
                        if reader.read_line(&mut h).is_err() || h.trim().is_empty() {
                            break;
                        }
                        headers.push(h.trim().to_string());
                    }
                    let header = |name: &str| {
                        headers
                            .iter()
                            .find_map(|h| {
                                let (k, v) = h.split_once(':')?;
                                k.eq_ignore_ascii_case(name).then(|| v.trim().to_string())
                            })
                            .unwrap_or_else(|| "-".into())
                    };
                    let length: usize = header("content-length").parse().unwrap_or(0);
                    let mut body = vec![0; length];
                    let _ = reader.read_exact(&mut body);
                    let body = String::from_utf8_lossy(&body).into_owned();
                    let ct = header("content-type");
                    let ct = ct.split(';').next().unwrap_or_default().to_string();
                    s.lock().unwrap_or_else(|p| p.into_inner()).push(format!(
                        "{method} {target} auth={} ct={ct} body={body}",
                        header("authorization")
                    ));
                    let path = target.split('?').next().unwrap_or_default();
                    let key = format!("{method} {path}");
                    let reply = r
                        .lock()
                        .unwrap_or_else(|p| p.into_inner())
                        .iter()
                        .find(|(k, _, _)| *k == key)
                        .map(|(_, status, body)| (*status, body.clone()));
                    let (status, body) = reply.unwrap_or((404, "nf".into()));
                    let _ = write!(
                        stream,
                        "HTTP/1.1 {status} X\r\ncontent-type: application/json\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{body}",
                        body.len()
                    );
                }
            });
            TestServer {
                base: format!("http://127.0.0.1:{port}"),
                port,
                replies,
                seen,
            }
        }

        pub(crate) fn reply(&self, key: &str, status: u16, body: &str) {
            self.replies
                .lock()
                .unwrap_or_else(|p| p.into_inner())
                .push((key.into(), status, body.into()));
        }

        pub(crate) fn clear(&self) {
            self.replies
                .lock()
                .unwrap_or_else(|p| p.into_inner())
                .clear();
        }

        pub(crate) fn take_seen(&self) -> Vec<String> {
            std::mem::take(&mut *self.seen.lock().unwrap_or_else(|p| p.into_inner()))
        }

        /// The text with the address masked as the probe masks it.
        pub(crate) fn mask(&self, text: &str) -> String {
            text.replace(&self.base, "BASE")
                .replace(&self.port.to_string(), "PORT")
        }
    }
}

#[cfg(test)]
mod tests {
    use super::test_server::TestServer;
    use super::*;
    use crate::mcp::oauth_credentials::memory_store::MemoryStore;

    #[test]
    fn the_refusal_of_an_invalid_address_names_no_password_and_no_query() {
        let error =
            parse_url("http://invented-user:invented-password@h.test:port/p?key=invented-query")
                .expect_err("refused");
        let text = error.to_string();
        let leaks: Vec<&str> = [
            ("invented-user", "the user name"),
            ("invented-password", "the password"),
            ("invented-query", "the content of the query"),
        ]
        .into_iter()
        .filter(|(word, _)| text.contains(word))
        .map(|(_, what)| what)
        .collect();
        assert!(leaks.is_empty(), "the text holds {leaks:?}");
        assert!(
            text.contains("Invalid URL: http://h.test:port/p?... ("),
            "the text does not name the cut address"
        );
    }

    const PROBE: &str = include_str!("../../../../lanes/t22/sdk_auth_probe.out");

    fn row(kind: &str, name: &str) -> Value {
        let prefix = format!("{kind}\t{name}\t");
        let line = PROBE
            .lines()
            .find(|line| line.starts_with(&prefix))
            .unwrap_or_else(|| panic!("probe row {prefix:?}"));
        serde_json::from_str(&line[prefix.len()..]).expect("JSON row")
    }

    fn masked(server: &TestServer, value: &Value) -> Value {
        serde_json::from_str(&server.mask(&value.to_string())).expect("JSON")
    }

    /// The probe's request lines without the headers the Rust fetch does not print alike
    /// (accept, protocol version): method, target, authorization, content type and body.
    fn seen_core(rows: &Value) -> Vec<String> {
        rows.as_array()
            .expect("array")
            .iter()
            .map(|s| {
                let s = s.as_str().unwrap_or_default();
                let (head, body) = s.split_once(" body=").unwrap_or((s, ""));
                let (head, _) = head.split_once(" accept=").unwrap_or((head, ""));
                format!("{head} body={body}")
            })
            .collect()
    }

    fn obj(v: Value) -> Map<String, Value> {
        v.as_object().cloned().expect("object")
    }

    #[test]
    fn sdk_helpers_match_probe() {
        let server = TestServer::start();
        let base = server.base.clone();
        let fetch = fetch_of(None);
        let cancel = CancelToken::new();
        let as_meta = serde_json::json!({"issuer": format!("{base}/as"), "authorization_endpoint": format!("{base}/as/authorize"), "token_endpoint": format!("{base}/as/token"), "registration_endpoint": format!("{base}/as/register"), "response_types_supported": ["code"], "code_challenge_methods_supported": ["S256"]});
        server.reply(
            "GET /.well-known/oauth-protected-resource/mcp",
            200,
            &serde_json::json!({"resource": format!("{base}/mcp"), "authorization_servers": [format!("{base}/as")]}).to_string(),
        );
        server.reply(
            "GET /.well-known/oauth-authorization-server/as",
            200,
            &as_meta.to_string(),
        );
        let d1 = discover_oauth_server_info(&fetch, &format!("{base}/mcp"), &cancel)
            .expect("discovered");
        assert_eq!(
            masked(&server, &Value::Object(d1.clone())),
            row("discover", "prm+as")
        );
        let core: Vec<String> = server.take_seen().iter().map(|s| server.mask(s)).collect();
        let expected = seen_core(&row("seen", "prm+as"));
        assert_eq!(core, expected);
        let prm = d1.get("resourceMetadata").and_then(Value::as_object);
        let r = select_resource_url(&format!("{base}/mcp"), prm).expect("allowed");
        assert_eq!(
            masked(&server, &serde_json::json!(r)),
            row("resource", "prm")
        );
        assert_eq!(
            serde_json::json!(select_resource_url(&base, None).expect("none")),
            row("resource", "none")
        );
        let other = obj(serde_json::json!({"resource": format!("{base}/other")}));
        let e = select_resource_url(&format!("{base}/mcp"), Some(&other)).expect_err("mismatch");
        assert_eq!(
            masked(&server, &serde_json::json!({"message": e.message()})),
            row("resource", "mismatch")
        );
        let mcp = obj(serde_json::json!({"resource": format!("{base}/mcp")}));
        let p = select_resource_url(&format!("{base}/mcp/sub?q=1#f"), Some(&mcp)).expect("prefix");
        assert_eq!(
            masked(&server, &serde_json::json!(p)),
            row("resource", "prefix")
        );

        server.clear();
        let mut root_meta = as_meta.clone();
        root_meta["issuer"] = Value::String(base.clone());
        server.reply(
            "GET /.well-known/oauth-authorization-server",
            200,
            &root_meta.to_string(),
        );
        let d2 = discover_oauth_server_info(&fetch, &format!("{base}/mcp"), &cancel)
            .expect("discovered");
        assert_eq!(
            masked(&server, &Value::Object(d2)),
            row("discover", "no prm, root as")
        );
        let core: Vec<String> = server.take_seen().iter().map(|s| server.mask(s)).collect();
        assert_eq!(core, seen_core(&row("seen", "no prm, root as")));
        server.clear();
        let d3 = discover_oauth_server_info(&fetch, &format!("{base}/mcp"), &cancel)
            .expect("discovered");
        assert_eq!(
            masked(&server, &Value::Object(d3)),
            row("discover", "nothing")
        );
        let core: Vec<String> = server.take_seen().iter().map(|s| server.mask(s)).collect();
        assert_eq!(core, seen_core(&row("seen", "nothing")));

        let tok = serde_json::json!({"access_token": "at2", "token_type": "Bearer", "expires_in": 60, "refresh_token": "rt2"}).to_string();
        server.reply("POST /as/token", 200, &tok);
        let meta = obj(as_meta.clone());
        let refresh =
            |client: Value, meta: Option<Map<String, Value>>, resource: Option<String>| {
                refresh_authorization(
                    &fetch,
                    &format!("{base}/as"),
                    &RefreshAuthorizationOptions {
                        metadata: meta,
                        client_information: obj(client),
                        refresh_token: "rt1".into(),
                        resource,
                    },
                    &cancel,
                )
            };
        let public = refresh(
            serde_json::json!({"client_id": "cid"}),
            Some(meta.clone()),
            Some(format!("{base}/mcp")),
        )
        .expect("ok");
        assert_eq!(Value::Object(public), row("refresh", "ok public"));
        let seen: Vec<String> = server.take_seen().iter().map(|s| server.mask(s)).collect();
        assert_eq!(seen, seen_core(&row("seen", "refresh public")));
        let secret = refresh(
            serde_json::json!({"client_id": "cid", "client_secret": "sec"}),
            Some(meta.clone()),
            None,
        )
        .expect("ok");
        assert_eq!(Value::Object(secret), row("refresh", "ok secret"));
        let seen: Vec<String> = server.take_seen().iter().map(|s| server.mask(s)).collect();
        assert_eq!(seen, seen_core(&row("seen", "refresh secret")));
        server.clear();
        server.reply(
            "POST /token",
            200,
            r#"{"access_token":"at3","token_type":"Bearer"}"#,
        );
        let kept = refresh(serde_json::json!({"client_id": "cid"}), None, None).expect("ok");
        assert_eq!(
            Value::Object(kept),
            row("refresh", "no metadata keeps refresh token")
        );
        let seen: Vec<String> = server.take_seen().iter().map(|s| server.mask(s)).collect();
        assert_eq!(seen, seen_core(&row("seen", "refresh no metadata")));
        let errors = [
            (
                "invalid_grant",
                400,
                r#"{"error":"invalid_grant","error_description":"gone"}"#,
            ),
            ("invalid_client", 401, r#"{"error":"invalid_client"}"#),
            (
                "unauthorized_client",
                400,
                r#"{"error":"unauthorized_client"}"#,
            ),
            ("server_error", 500, r#"{"error":"server_error"}"#),
        ];
        for (name, status, body) in errors {
            server.clear();
            server.reply("POST /as/token", status, body);
            let e = refresh(
                serde_json::json!({"client_id": "cid"}),
                Some(meta.clone()),
                None,
            )
            .expect_err(name);
            let McpOAuthError::OAuth { code, message } = e else {
                panic!("{name}: an OAuth error");
            };
            assert_eq!(
                serde_json::json!({"oauth": code, "message": message}),
                row("refresh", name)
            );
        }
        // A refused answer that is no OAuth error may echo what was sent: nothing of it is named.
        // The failure says which body leaked, never the text.
        let mut leaks = Vec::new();
        for (what, body) in [
            ("a short body", "hidden-token"),
            (
                "a long body that begins with a secret",
                "hidden-token was refused by the upstream of this server",
            ),
            (
                "a body that ends too early",
                r#"{"refresh_token":"hidden-token"#,
            ),
            (
                "a body that is no OAuth error",
                r#"{"sent":{"refresh_token":"hidden-token"}}"#,
            ),
        ] {
            server.clear();
            server.reply("POST /as/token", 500, body);
            let client = serde_json::json!({"client_id": "cid"});
            let e = refresh(client, Some(meta.clone()), None).expect_err("refused");
            for (kind, text) in [("text", e.to_string()), ("debug text", format!("{e:?}"))] {
                if text.contains("hidden") {
                    leaks.push(format!("the {kind} holds {what}"));
                }
            }
        }
        assert!(leaks.is_empty(), "{}", leaks.join("; "));
        // The body of a refused request: `parseErrorResponse` of @modelcontextprotocol/client 2.0.0
        // under node v26.15.0 (24.14.0 is not measured). Eight bodies parse and are no OAuth error:
        // their text is the schema's.
        let (mut wrong, mut asked) = (Vec::new(), 0);
        for line in include_str!("../../../../lanes/t23/engine_errors_oauth_probe.out").lines() {
            let recorded: Value = serde_json::from_str(line).expect("a JSON row");
            let text = |key: &str| recorded[key].as_str().expect("a text").to_string();
            asked += 1;
            let status = recorded["status"].as_u64().expect("a status") as u16;
            server.clear();
            server.reply("POST /as/token", status, &text("input"));
            let client = serde_json::json!({"client_id": "cid"});
            let e = refresh(client, Some(meta.clone()), None).expect_err("refused");
            let McpOAuthError::OAuth { code, message } = e else {
                panic!("{:?}: an OAuth error", text("input"));
            };
            // The recorded deviation: the quoted part and the body itself are not named.
            let expected = match text("message").split_once(". Raw body: ") {
                Some((head, body)) => {
                    let head = match head.split_once("SyntaxError: ") {
                        Some((status, error)) if error.ends_with(" is not valid JSON") => {
                            format!("{status}SyntaxError: the answer is not valid JSON")
                        }
                        _ => head.to_string(),
                    };
                    format!("{head}. Raw body: {} bytes", body.len())
                }
                None => text("message"),
            };
            if (&code, &message) != (&text("code"), &expected) {
                wrong.push(format!("{:?}: {code}, {message:?}", text("input")));
            }
        }
        assert_eq!(asked, 23);
        let shown = wrong.iter().take(5).cloned().collect::<Vec<_>>();
        assert!(
            wrong.is_empty(),
            "{} of 23 wrong:\n{}",
            wrong.len(),
            shown.join("\n")
        );
    }

    #[test]
    fn refresh_under_lock_publishes_and_classifies() {
        let server = TestServer::start();
        let base = server.base.clone();
        let dir = std::env::current_exe()
            .expect("the test executable path")
            .with_file_name(format!("t22-refresh-{}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("scratch");
        struct FileStore(MemoryStore, String);
        impl McpOAuthCredentialStore for FileStore {
            fn file_path(&self) -> String {
                self.1.clone()
            }
            fn load(&self, key: &str) -> Result<Option<String>, McpOAuthError> {
                self.0.load(key)
            }
            fn load_many(
                &self,
                keys: &[String],
            ) -> Result<std::collections::BTreeMap<String, Option<String>>, McpOAuthError>
            {
                self.0.load_many(keys)
            }
            fn save_many(&self, entries: &[(String, String)]) -> Result<(), McpOAuthError> {
                self.0.save_many(entries)
            }
            fn delete(&self, key: &str) -> Result<(), McpOAuthError> {
                self.0.delete(key)
            }
            fn delete_many_if_value(
                &self,
                g: &str,
                e: &str,
                k: &[String],
            ) -> Result<bool, McpOAuthError> {
                self.0.delete_many_if_value(g, e, k)
            }
            fn delete_if_values(
                &self,
                expected: &[(String, String)],
            ) -> Result<std::collections::BTreeMap<String, bool>, McpOAuthError> {
                self.0.delete_if_values(expected)
            }
        }
        let store = Arc::new(FileStore(
            MemoryStore::default(),
            dir.join("credentials.json").to_string_lossy().into_owned(),
        ));
        publish_canonical_credentials(
            store.as_ref(),
            "mcp:r",
            PublishCanonicalCredentialsInput {
                client_information: obj(serde_json::json!({"client_id": "cid"})),
                issuer: None,
                obtained_at: Some(0.0),
                published_by: "seed".into(),
                tokens: obj(serde_json::json!({"access_token": "old", "token_type": "Bearer", "refresh_token": "rt1"})),
            },
        )
        .expect("seeded");
        server.reply(
            "GET /.well-known/oauth-authorization-server",
            200,
            &serde_json::json!({"issuer": base, "token_endpoint": format!("{base}/token")})
                .to_string(),
        );
        server.reply(
            "POST /token",
            200,
            r#"{"access_token":"new","token_type":"Bearer","refresh_token":"rt2"}"#,
        );
        let input = RefreshMcpOAuthTokensInput {
            credential_store: store.clone(),
            fetch_fn: None,
            key_prefix: "mcp:r".into(),
            logger: None,
            reactive: true,
            server_name: "srv".into(),
            server_url: format!("{base}/mcp"),
            static_client_id: None,
        };
        let cancel = CancelToken::new();
        assert_eq!(
            refresh_mcp_oauth_tokens_under_lock(&input, &cancel).expect("refreshed"),
            "new"
        );
        let pair = load_credential_pair(store.as_ref(), "mcp:r")
            .expect("load")
            .expect("pair");
        assert_eq!(
            pair.tokens
                .as_ref()
                .and_then(|t| oauth_str(t, "refresh_token")),
            Some("rt2")
        );
        server.clear();
        server.reply("POST /token", 400, r#"{"error":"invalid_grant"}"#);
        let e = refresh_mcp_oauth_tokens_under_lock(&input, &cancel).expect_err("invalid_grant");
        assert_eq!(
            e.message(),
            "MCP server srv requires interactive OAuth authorization (invalid_grant)"
        );
        let pair = load_credential_pair(store.as_ref(), "mcp:r")
            .expect("load")
            .expect("client kept");
        assert!(pair.tokens.is_none() && pair.client_information.is_some());
        std::fs::remove_dir_all(&dir).expect("scratch removed");
    }
}
