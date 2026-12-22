//! Port of `apps/zcode-cli/packages/adapters/src/mcp/oauth-interactive.ts` (497 lines): phase 2,
//! the interactive authorization transaction (discovery, dynamic client registration,
//! authorize in the browser, code exchange) under the cross-process lease.
//!
//! The SDK pieces the original drives (`auth()` with an `OAuthClientProvider`,
//! `registerClient`, `startAuthorization`, `exchangeAuthorization`) are written here: the
//! request formats are the ones recorded in `lanes/t22/sdk_auth_probe.out`; the order of the
//! steps inside `auth()` is read from the SDK, not probed.
//!
//! Seams (no test and no probe opens a browser or a real listener of the original):
//! - `open_authorization_url` and `on_authorization_required` are the original's callbacks;
//!   nothing opens a browser unless the caller passes one.
//! - The localhost callback listener of `auth/localhost-callback.ts` is the trait
//!   [`McpOAuthCallbackServer`], created by [`CreateMcpOAuthCallbackServer`]. Without a
//!   factory the leader uses `auth::localhost_callback::create_mcp_oauth_callback_server()`
//!   (a real listener on 127.0.0.1, port assigned by the system).
//!
//! Differences:
//! - `withTimeout(waitForCallback(), ttl, text, signal)` is the callback server's own wait with
//!   a timeout; on timeout the error text is the original's
//!   `MCP server <name> OAuth authorization timed out`.
//! - The follower polls with the clock-free `CancelToken`-aware sleep of `std::thread` in steps
//!   of 500 ms and stops early when the token fires.
//! - `failed` carries an [`McpOAuthError`].

use std::sync::{Arc, Mutex};
use std::time::Duration;

use ring::digest;
use ring::rand::SecureRandom;
use serde_json::{Map, Value};
use zc_contracts::logging::logger::{LogContext, Logger};
use zc_net::fetch::{FetchBody, FetchRequest};
use zc_rt::CancelToken;

use super::oauth_credentials::{
    CanonicalCredentialSnapshot, McpOAuthCredentialStore, OAuthClientInformationMixed, OAuthTokens,
    PublishCanonicalCredentialsInput, load_canonical_credentials, oauth_str,
    publish_canonical_credentials,
};
use super::oauth_errors::McpOAuthError;
use super::oauth_lease::{
    PendingAuthorizationRecord, delete_pending_authorization_if_owned, load_pending_authorization,
    publish_pending_authorization, try_acquire_authorization_lease,
};
use super::oauth_refresh::{
    FetchLike, RefreshAuthorizationOptions, discover_oauth_server_info, refresh_authorization,
    select_resource_url, token_endpoint, token_request,
};
use super::oauth_shared::{
    LoadDiscoveryRecordOptions, McpOAuthAuthorizationContext, OAuthDiscoveryState,
    load_discovery_record, save_discovery_record,
};
use crate::network::proxy_fetch::{NetworkProxyFetchOptions, create_network_proxy_fetch};

/// The global lifetime of an authorization transaction. Independent of the caller's wait
/// budget (15 s in a session), which the caller enforces itself.
pub const MCP_OAUTH_AUTHORIZATION_TRANSACTION_TTL_MS: u64 = 5 * 60 * 1000;
const FOLLOWER_POLL_INTERVAL_MS: u64 = 500;

/// The answer of a callback listener: the full callback URL and its `code`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct McpOAuthCallback {
    pub url: String,
    pub code: String,
}

/// The seam of `LocalhostOAuthCallbackServer`.
pub trait McpOAuthCallbackServer: Send + Sync {
    /// `callbackUrl`: `http://127.0.0.1:<port><path>`.
    fn callback_url(&self) -> String;
    /// Waits for the callback with the right state; `Ok(None)` when `timeout` passed.
    fn wait_for_callback(
        &self,
        timeout: Duration,
        cancel: &CancelToken,
    ) -> Result<Option<McpOAuthCallback>, McpOAuthError>;
    fn close(&self);
}

/// `createLocalhostOAuthCallbackServer({ callbackPath, state })`.
pub type CreateMcpOAuthCallbackServer =
    Arc<dyn Fn(&str, &str) -> Result<Arc<dyn McpOAuthCallbackServer>, McpOAuthError> + Send + Sync>;

/// A callback the original awaits (`onAuthorizationRequired`, `openAuthorizationUrl`).
pub type McpOAuthAuthorizationCallback =
    Arc<dyn Fn(&McpOAuthAuthorizationContext) -> Result<(), McpOAuthError> + Send + Sync>;

/// The outcome of [`run_mcp_interactive_authorization`].
#[derive(Debug, Clone, PartialEq)]
pub enum McpInteractiveAuthorizationOutcome {
    /// This call completed the authorization; the credentials are published.
    Authorized,
    /// Another transaction completed it (new generation); reconnect through phase 1.
    AlreadyAuthorized,
    /// The transaction still runs (this call is a follower, or the TTL passed); the URL can be
    /// shown.
    Pending {
        authorization_url: Option<String>,
    },
    Failed {
        error: McpOAuthError,
    },
}

/// The `authorization_code` configuration the transaction reads.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct McpAuthorizationCodeOAuthConfig {
    pub client_id: Option<String>,
    pub client_secret: Option<String>,
    pub client_name: Option<String>,
    pub redirect_path: Option<String>,
    pub scope: Option<String>,
}

/// The input of [`run_mcp_interactive_authorization`].
#[derive(Clone)]
pub struct McpInteractiveAuthorizationInput {
    pub adapter_instance_id: Option<String>,
    pub config: McpAuthorizationCodeOAuthConfig,
    pub credential_store: Arc<dyn McpOAuthCredentialStore>,
    pub create_callback_server: Option<CreateMcpOAuthCallbackServer>,
    pub fetch_fn: Option<FetchLike>,
    /// 403 step-up: when the union scope is a strict superset of requiredScope a refresh
    /// cannot widen the grant; a new authorization is forced.
    pub force_reauthorization: bool,
    pub key_prefix: String,
    pub logger: Option<Arc<dyn Logger>>,
    pub on_authorization_required: Option<McpOAuthAuthorizationCallback>,
    pub open_authorization_url: Option<McpOAuthAuthorizationCallback>,
    /// The final scope computed by the orchestration (config scope, token scope and
    /// challenge scope united).
    pub requested_scope: Option<String>,
    pub resource_metadata_url: Option<String>,
    pub server_name: String,
    pub server_url: String,
    pub transaction_ttl_ms: Option<u64>,
}

fn now_ms() -> f64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as f64)
        .unwrap_or_default()
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

fn sha256_hex(value: &str) -> String {
    hex(digest::digest(&digest::SHA256, value.as_bytes()).as_ref())
}

/// Base64url without padding.
pub(crate) fn base64url(bytes: &[u8]) -> String {
    super::oauth_refresh::base64_encode(bytes)
        .trim_end_matches('=')
        .replace('+', "-")
        .replace('/', "_")
}

pub(crate) fn random_base64url(len: usize) -> Result<String, McpOAuthError> {
    let mut bytes = vec![0u8; len];
    ring::rand::SystemRandom::new()
        .fill(&mut bytes)
        .map_err(|_| McpOAuthError::other("the system random source failed"))?;
    Ok(base64url(&bytes))
}

fn log(
    logger: Option<&Arc<dyn Logger>>,
    warn: bool,
    message: &str,
    event: &str,
    extra: Map<String, Value>,
) {
    let Some(logger) = logger else { return };
    let context = LogContext {
        event: Some(event.into()),
        extra,
        ..LogContext::default()
    };
    if warn {
        logger.warn(message, Some(&context));
    } else {
        logger.info(message, Some(&context));
    }
}

fn log_context(
    input: &McpInteractiveAuthorizationInput,
    state: Option<&str>,
) -> Map<String, Value> {
    let mut extra = Map::new();
    if let Some(id) = &input.adapter_instance_id {
        extra.insert("adapterInstanceId".into(), id.clone().into());
    }
    extra.insert(
        "credentialKeyPrefix".into(),
        input.key_prefix.clone().into(),
    );
    extra.insert("mcpServerName".into(), input.server_name.clone().into());
    if let Some(state) = state {
        extra.insert("oauthStateId".into(), sha256_hex(state)[..16].into());
    }
    extra.insert("processId".into(), std::process::id().into());
    extra
}

fn fetch_of(fetch_fn: Option<&FetchLike>) -> FetchLike {
    fetch_fn
        .cloned()
        .unwrap_or_else(|| create_network_proxy_fetch(NetworkProxyFetchOptions::default()))
}

/// Phase 2: the interactive authorization transaction.
///
/// It creates no MCP transport. The SDK flow (discovery, DCR, authorize, code exchange) runs
/// directly, so no phase 2 transport has to be torn down: after success the caller reconnects
/// with the plain phase 1 AuthProvider.
pub fn run_mcp_interactive_authorization(
    input: &McpInteractiveAuthorizationInput,
    cancel: &CancelToken,
) -> Result<McpInteractiveAuthorizationOutcome, McpOAuthError> {
    let transaction_ttl_ms = input
        .transaction_ttl_ms
        .unwrap_or(MCP_OAUTH_AUTHORIZATION_TRANSACTION_TTL_MS);
    let store = input.credential_store.as_ref();
    let baseline = load_canonical_credentials(store, &input.key_prefix)?;
    let baseline_generation = baseline.map(|b| b.generation);

    let Some(lease) =
        try_acquire_authorization_lease(&store.file_path(), &input.key_prefix, cancel)?
    else {
        return follow_authorization(
            input,
            baseline_generation.as_deref(),
            transaction_ttl_ms,
            cancel,
        );
    };
    let attempt_id = lease.attempt_id.clone();
    let outcome = (|| {
        // Read again inside the lease: someone may have finished while this one waited.
        let current = load_canonical_credentials(store, &input.key_prefix)?;
        if has_newer_credentials(current.as_ref(), baseline_generation.as_deref()) {
            return Ok(McpInteractiveAuthorizationOutcome::AlreadyAuthorized);
        }
        lead_authorization(
            input,
            &attempt_id,
            baseline_generation.as_deref(),
            transaction_ttl_ms,
            cancel,
        )
    })();
    let _ = delete_pending_authorization_if_owned(store, &input.key_prefix, &attempt_id);
    lease.release();
    outcome
}

fn lead_authorization(
    input: &McpInteractiveAuthorizationInput,
    attempt_id: &str,
    baseline_generation: Option<&str>,
    transaction_ttl_ms: u64,
    cancel: &CancelToken,
) -> Result<McpInteractiveAuthorizationOutcome, McpOAuthError> {
    let state = random_base64url(24)?;
    let callback_path =
        normalize_callback_path(input.config.redirect_path.as_deref(), &input.server_name);
    // A fresh listen(0) for every authorization. Port reuse is given up entirely: a listener
    // lives through the whole connection and reuse would collide; the fresh DCR writes the URL
    // of the live listener into redirect_uris, so a changed port no longer mismatches.
    let created = match &input.create_callback_server {
        Some(create) => create(&callback_path, &state),
        None => crate::auth::localhost_callback::create_mcp_oauth_callback_server()(
            &callback_path,
            &state,
        ),
    };
    let callback_server = match created {
        Ok(server) => server,
        Err(error) => {
            // EACCES/EMFILE/ENFILE/EADDRNOTAVAIL alike are a failed leader; EADDRINUSE gets no
            // special case.
            let mut extra = log_context(input, Some(&state));
            extra.insert("error".into(), error.message().into());
            extra.insert("status".into(), "failed".into());
            log(
                input.logger.as_ref(),
                true,
                "MCP OAuth callback listener failed",
                "mcp.oauth.callback_listener.failed",
                extra,
            );
            return Ok(McpInteractiveAuthorizationOutcome::Failed { error });
        }
    };

    let provider = InteractiveAuthorizationProvider {
        attempt_id: attempt_id.to_string(),
        baseline_generation: baseline_generation.map(str::to_string),
        callback_url: callback_server.callback_url(),
        config: input.config.clone(),
        credential_store: input.credential_store.clone(),
        key_prefix: input.key_prefix.clone(),
        logger: input.logger.clone(),
        on_authorization_required: input.on_authorization_required.clone(),
        open_authorization_url: input.open_authorization_url.clone(),
        requested_scope: input.requested_scope.clone(),
        server_name: input.server_name.clone(),
        transaction_id: sha256_hex(&state),
        state,
        transaction_ttl_ms,
        memory: Mutex::new(ProviderMemory::default()),
    };
    let fetch = fetch_of(input.fetch_fn.as_ref());
    let options = |code: Option<String>, iss: Option<String>, force: bool| SdkAuthOptions {
        server_url: input.server_url.clone(),
        authorization_code: code,
        iss,
        scope: input.requested_scope.clone().filter(|s| !s.is_empty()),
        resource_metadata_url: input.resource_metadata_url.clone(),
        force_reauthorization: force,
    };
    let flow = (|| {
        let redirected = sdk_auth(
            &provider,
            &options(None, None, input.force_reauthorization),
            &fetch,
            cancel,
        )?;
        if redirected == SdkAuthResult::Authorized {
            // A static client that the server lets through may not need a browser.
            return Ok(());
        }
        // Only the wait for the human has a timeout. The code exchange always runs to the end
        // and never races the timeout: otherwise the lease could be released while the token
        // answer is in and saveTokens still runs, and the fencing would leak.
        let callback = callback_server
            .wait_for_callback(Duration::from_millis(transaction_ttl_ms), cancel)?
            .ok_or_else(|| {
                McpOAuthError::other(format!(
                    "MCP server {} OAuth authorization timed out",
                    input.server_name
                ))
            })?;
        let params = zc_net::url::Url::parse(&callback.url)
            .map(|url| url.query_pairs())
            .unwrap_or_default();
        let param = |name: &str| {
            params
                .iter()
                .find(|(k, _)| k == name)
                .map(|(_, v)| v.clone())
        };
        let code = param("code").unwrap_or(callback.code);
        let iss = param("iss").filter(|i| !i.is_empty());
        sdk_auth(&provider, &options(Some(code), iss, false), &fetch, cancel)?;
        Ok(())
    })();
    callback_server.close();
    match flow {
        Ok(()) => {
            let mut extra = log_context(input, Some(&provider.state));
            extra.insert("status".into(), "completed".into());
            log(
                input.logger.as_ref(),
                false,
                "MCP OAuth authorization completed",
                "mcp.oauth.authorization.completed",
                extra,
            );
            Ok(McpInteractiveAuthorizationOutcome::Authorized)
        }
        Err(McpOAuthError::Cancelled(reason)) => Err(McpOAuthError::Cancelled(reason)),
        Err(error) => {
            // At the TTL the authorization may still run in the browser, but this leader gave
            // up: the listener closes so the next connection becomes leader, rather than leaving
            // a callback port nobody consumes.
            let published =
                load_canonical_credentials(input.credential_store.as_ref(), &input.key_prefix)?;
            if has_newer_credentials(published.as_ref(), baseline_generation) {
                return Ok(McpInteractiveAuthorizationOutcome::AlreadyAuthorized);
            }
            let mut extra = log_context(input, Some(&provider.state));
            extra.insert("error".into(), error.message().into());
            extra.insert("status".into(), "failed".into());
            log(
                input.logger.as_ref(),
                true,
                "MCP OAuth authorization failed",
                "mcp.oauth.authorization.failed",
                extra,
            );
            Ok(McpInteractiveAuthorizationOutcome::Failed { error })
        }
    }
}

fn follow_authorization(
    input: &McpInteractiveAuthorizationInput,
    baseline_generation: Option<&str>,
    transaction_ttl_ms: u64,
    cancel: &CancelToken,
) -> Result<McpInteractiveAuthorizationOutcome, McpOAuthError> {
    let deadline = std::time::Instant::now() + Duration::from_millis(transaction_ttl_ms);
    let mut projected_url: Option<String> = None;
    let mut extra = log_context(input, None);
    extra.insert("status".into(), "waiting".into());
    log(
        input.logger.as_ref(),
        false,
        "MCP OAuth authorization is already in progress elsewhere",
        "mcp.oauth.authorization.following",
        extra,
    );
    let store = input.credential_store.as_ref();
    while std::time::Instant::now() < deadline && !cancel.is_cancelled() {
        let current = load_canonical_credentials(store, &input.key_prefix)?;
        if has_newer_credentials(current.as_ref(), baseline_generation) {
            return Ok(McpInteractiveAuthorizationOutcome::AlreadyAuthorized);
        }
        let pending = load_pending_authorization(store, &input.key_prefix, now_ms())?;
        if let Some(pending) = pending
            && projected_url.as_deref() != Some(pending.authorization_url.as_str())
        {
            // The settings page and the session hold separate leases; the leader's
            // onAuthorizationRequired is invisible to a follower, which projects the same URL
            // from the shared pending key into its own state.
            projected_url = Some(pending.authorization_url.clone());
            if let Some(callback) = &input.on_authorization_required {
                callback(&McpOAuthAuthorizationContext {
                    authorization_url: pending.authorization_url,
                    redirect_url: String::new(),
                    server_name: input.server_name.clone(),
                })?;
            }
        }
        let remaining = deadline.saturating_duration_since(std::time::Instant::now());
        let step = remaining.min(Duration::from_millis(FOLLOWER_POLL_INTERVAL_MS));
        let wake = std::time::Instant::now() + step;
        while std::time::Instant::now() < wake && !cancel.is_cancelled() {
            std::thread::sleep(Duration::from_millis(10).min(wake - std::time::Instant::now()));
        }
    }
    Ok(McpInteractiveAuthorizationOutcome::Pending {
        authorization_url: projected_url,
    })
}

#[derive(Default)]
struct ProviderMemory {
    issuer: Option<String>,
    code_verifier: Option<String>,
    discovery_state: Option<OAuthDiscoveryState>,
    transaction_client_information: Option<OAuthClientInformationMixed>,
}

/// The `OAuthClientProvider` of phase 2.
///
/// Unlike the plain phase 1 AuthProvider this must be a full client provider to drive the
/// flow, but it lives only inside the transaction, and:
/// - `client_information()` accepts only a statically configured clientId, otherwise `None`,
///   forcing a fresh DCR;
/// - `save_client_information()` writes transaction memory only, never the disk;
/// - `tokens()` is always `None`, never triggering a refresh (refresh is phase 1's alone);
/// - the PKCE verifier lives in memory: the transaction finishes in one process and one lease.
struct InteractiveAuthorizationProvider {
    attempt_id: String,
    baseline_generation: Option<String>,
    callback_url: String,
    config: McpAuthorizationCodeOAuthConfig,
    credential_store: Arc<dyn McpOAuthCredentialStore>,
    key_prefix: String,
    logger: Option<Arc<dyn Logger>>,
    on_authorization_required: Option<McpOAuthAuthorizationCallback>,
    open_authorization_url: Option<McpOAuthAuthorizationCallback>,
    /// The final scope of the orchestration (the union at step-up); DCR and the authorize
    /// request must use the same value.
    requested_scope: Option<String>,
    server_name: String,
    state: String,
    transaction_id: String,
    transaction_ttl_ms: u64,
    memory: Mutex<ProviderMemory>,
}

impl InteractiveAuthorizationProvider {
    fn memory(&self) -> std::sync::MutexGuard<'_, ProviderMemory> {
        self.memory.lock().unwrap_or_else(|p| p.into_inner())
    }

    fn provider_log_context(&self) -> Map<String, Value> {
        let mut extra = Map::new();
        extra.insert("credentialKeyPrefix".into(), self.key_prefix.clone().into());
        extra.insert("mcpServerName".into(), self.server_name.clone().into());
        extra.insert(
            "oauthAttemptId".into(),
            self.attempt_id.chars().take(12).collect::<String>().into(),
        );
        extra.insert("oauthStateId".into(), self.transaction_id[..16].into());
        extra.insert("processId".into(), std::process::id().into());
        extra
    }
}

/// The client metadata of a DCR (`clientMetadata`).
pub(crate) fn client_metadata(
    config: &McpAuthorizationCodeOAuthConfig,
    server_name: &str,
    redirect_url: &str,
    scope: Option<&str>,
) -> Map<String, Value> {
    let mut metadata = Map::new();
    metadata.insert(
        "client_name".into(),
        config
            .client_name
            .clone()
            .unwrap_or_else(|| format!("ZCode {server_name}"))
            .into(),
    );
    metadata.insert(
        "grant_types".into(),
        serde_json::json!(["authorization_code", "refresh_token"]),
    );
    metadata.insert("redirect_uris".into(), serde_json::json!([redirect_url]));
    metadata.insert("response_types".into(), serde_json::json!(["code"]));
    if config
        .client_secret
        .as_deref()
        .is_some_and(|s| !s.is_empty())
    {
        metadata.insert(
            "token_endpoint_auth_method".into(),
            "client_secret_basic".into(),
        );
    }
    if let Some(scope) = scope.filter(|s| !s.is_empty()) {
        metadata.insert("scope".into(), scope.into());
    }
    metadata
}

/// The static client of a configuration with a clientId.
pub(crate) fn static_client(
    config: &McpAuthorizationCodeOAuthConfig,
) -> Option<OAuthClientInformationMixed> {
    let client_id = config.client_id.as_deref().filter(|id| !id.is_empty())?;
    let mut client = Map::new();
    client.insert("client_id".into(), client_id.into());
    if let Some(secret) = config.client_secret.as_deref().filter(|s| !s.is_empty()) {
        client.insert("client_secret".into(), secret.into());
    }
    Some(client)
}

impl McpOAuthClientProvider for InteractiveAuthorizationProvider {
    fn redirect_url(&self) -> String {
        self.callback_url.clone()
    }

    fn client_metadata(&self) -> Map<String, Value> {
        // The scope registered by DCR and the scope of the authorize request must be the same
        // union; a client registered with the config scope only would disagree with the union
        // request, and a strict server would refuse or silently narrow it.
        let scope = self
            .requested_scope
            .clone()
            .or_else(|| self.config.scope.clone());
        client_metadata(
            &self.config,
            &self.server_name,
            &self.callback_url,
            scope.as_deref(),
        )
    }

    fn state(&self) -> String {
        self.state.clone()
    }

    fn client_information(&self) -> Result<Option<OAuthClientInformationMixed>, McpOAuthError> {
        if let Some(client) = static_client(&self.config) {
            return Ok(Some(client));
        }
        // A persisted DCR client was preferred here before, but its redirect_uris are fixed to
        // the random port of its registration. The authorize request then carried "old
        // client_id + new redirect_uri"; by RFC 6749 4.1.2.1 the server refuses to redirect,
        // the callback never arrives and retries never heal. `None` makes the SDK register
        // again with the URL of the live listener.
        Ok(self.memory().transaction_client_information.clone())
    }

    fn save_client_information(
        &self,
        client: OAuthClientInformationMixed,
    ) -> Result<(), McpOAuthError> {
        // Transaction memory only. A DCR client means something only paired with the token of
        // this authorization; writing it alone would also pollute other transactions' pairs.
        self.memory().transaction_client_information = Some(client);
        Ok(())
    }

    fn tokens(&self) -> Result<Option<OAuthTokens>, McpOAuthError> {
        Ok(None)
    }

    fn save_tokens(&self, tokens: OAuthTokens) -> Result<(), McpOAuthError> {
        let client = self.client_information()?.ok_or_else(|| {
            McpOAuthError::other(format!(
                "Missing MCP OAuth client information for {}",
                self.server_name
            ))
        })?;
        let issuer = self.memory().issuer.clone();
        let published = publish_canonical_credentials(
            self.credential_store.as_ref(),
            &self.key_prefix,
            PublishCanonicalCredentialsInput {
                client_information: client.clone(),
                issuer,
                obtained_at: None,
                published_by: self.transaction_id.clone(),
                tokens: tokens.clone(),
            },
        )?;
        let mut extra = self.provider_log_context();
        if let Some(id) = oauth_str(&client, "client_id").filter(|id| !id.is_empty()) {
            extra.insert("clientIdHash".into(), sha256_hex(id)[..12].into());
        }
        extra.insert("grantKind".into(), "authorization_code".into());
        extra.insert(
            "hasRefreshToken".into(),
            oauth_str(&tokens, "refresh_token")
                .is_some_and(|t| !t.is_empty())
                .into(),
        );
        extra.insert(
            "publishedGeneration".into(),
            published.generation[..12].into(),
        );
        extra.insert("status".into(), "completed".into());
        if let Some(expires_in) = tokens.get("expires_in") {
            extra.insert("tokenExpiresInSeconds".into(), expires_in.clone());
        }
        log(
            self.logger.as_ref(),
            false,
            "MCP OAuth credentials published",
            "mcp.oauth.credentials.published",
            extra,
        );
        Ok(())
    }

    fn redirect_to_authorization(&self, authorization_url: &str) -> Result<(), McpOAuthError> {
        let context = McpOAuthAuthorizationContext {
            authorization_url: authorization_url.to_string(),
            redirect_url: self.callback_url.clone(),
            server_name: self.server_name.clone(),
        };
        // The pending record is bound to the attempt: deletion is a CAS on the attempt, and an
        // old leader's finally never wipes a new leader's record. The TTL serves display only.
        publish_pending_authorization(
            self.credential_store.as_ref(),
            &self.key_prefix,
            &PendingAuthorizationRecord {
                attempt_id: self.attempt_id.clone(),
                authorization_url: context.authorization_url.clone(),
                baseline_generation: self.baseline_generation.clone(),
                expires_at: now_ms() + self.transaction_ttl_ms as f64,
                state: self.state.clone(),
            },
        )?;
        let mut extra = self.provider_log_context();
        let port = zc_net::url::Url::parse(&self.callback_url)
            .ok()
            .and_then(|u| u.port())
            .map_or(Value::from(0), Value::from);
        extra.insert("callbackPort".into(), port);
        extra.insert("status".into(), "waiting".into());
        log(
            self.logger.as_ref(),
            false,
            "MCP OAuth authorization required",
            "mcp.oauth.authorization.required",
            extra,
        );
        if let Some(callback) = &self.on_authorization_required {
            callback(&context)?;
        }
        // By default only the URL is exposed and the user clicks it in the settings page; a
        // browser opened by itself would interrupt the current work.
        if let Some(open) = &self.open_authorization_url {
            open(&context)?;
        }
        Ok(())
    }

    fn save_code_verifier(&self, code_verifier: &str) -> Result<(), McpOAuthError> {
        self.memory().code_verifier = Some(code_verifier.to_string());
        Ok(())
    }

    fn code_verifier(&self) -> Result<String, McpOAuthError> {
        self.memory().code_verifier.clone().ok_or_else(|| {
            McpOAuthError::other(format!(
                "Missing MCP OAuth PKCE verifier for {}",
                self.server_name
            ))
        })
    }

    fn save_authorization_server_url(&self, authorization_server_url: &str) {
        self.memory().issuer = Some(authorization_server_url.to_string());
    }

    fn save_discovery_state(&self, state: &OAuthDiscoveryState) -> Result<(), McpOAuthError> {
        // A memory copy inside the transaction too: the code exchange leg must read back the
        // issuer the authorize leg recorded, or the SDK throws AuthorizationServerMismatchError.
        // The shared record may be rewritten by another process or expire.
        self.memory().discovery_state = Some(state.clone());
        save_discovery_record(
            self.credential_store.as_ref(),
            &self.key_prefix,
            state,
            now_ms(),
        )
    }

    fn discovery_state(&self) -> Result<Option<OAuthDiscoveryState>, McpOAuthError> {
        if let Some(state) = self.memory().discovery_state.clone() {
            return Ok(Some(state));
        }
        load_discovery_record(
            self.credential_store.as_ref(),
            &self.key_prefix,
            &LoadDiscoveryRecordOptions::default(),
        )
    }
}

fn has_newer_credentials(
    current: Option<&CanonicalCredentialSnapshot>,
    baseline_generation: Option<&str>,
) -> bool {
    current.is_some_and(|c| Some(c.generation.as_str()) != baseline_generation)
}

/// `encodeURIComponent`.
pub(crate) fn encode_uri_component(value: &str) -> String {
    let mut out = String::new();
    for byte in value.bytes() {
        if byte.is_ascii_alphanumeric() || b"-_.!~*'()".contains(&byte) {
            out.push(byte as char);
        } else {
            out.push_str(&format!("%{byte:02X}"));
        }
    }
    out
}

pub(crate) fn normalize_callback_path(value: Option<&str>, server_name: &str) -> String {
    match value.filter(|v| !v.is_empty()) {
        None => format!("/oauth/callback/mcp/{}", encode_uri_component(server_name)),
        Some(path) if path.starts_with('/') => path.to_string(),
        Some(path) => format!("/{path}"),
    }
}

// ---- the SDK client provider flow -----------------------------------------------------

/// The part of the SDK's `OAuthClientProvider` the flow uses.
pub trait McpOAuthClientProvider: Send + Sync {
    fn redirect_url(&self) -> String;
    fn client_metadata(&self) -> Map<String, Value>;
    fn state(&self) -> String;
    fn client_information(&self) -> Result<Option<OAuthClientInformationMixed>, McpOAuthError>;
    fn save_client_information(
        &self,
        client: OAuthClientInformationMixed,
    ) -> Result<(), McpOAuthError>;
    fn tokens(&self) -> Result<Option<OAuthTokens>, McpOAuthError>;
    fn save_tokens(&self, tokens: OAuthTokens) -> Result<(), McpOAuthError>;
    fn redirect_to_authorization(&self, authorization_url: &str) -> Result<(), McpOAuthError>;
    fn save_code_verifier(&self, code_verifier: &str) -> Result<(), McpOAuthError>;
    fn code_verifier(&self) -> Result<String, McpOAuthError>;
    fn save_authorization_server_url(&self, _authorization_server_url: &str) {}
    fn save_discovery_state(&self, state: &OAuthDiscoveryState) -> Result<(), McpOAuthError>;
    fn discovery_state(&self) -> Result<Option<OAuthDiscoveryState>, McpOAuthError>;
    /// `invalidateCredentials(scope)` (`all`, `client`, `tokens`, `verifier`, `discovery`).
    fn invalidate_credentials(&self, _scope: &str) -> Result<(), McpOAuthError> {
        Ok(())
    }
}

/// The options of [`sdk_auth`] (the SDK's `auth(provider, options)`).
#[derive(Debug, Clone, Default)]
pub struct SdkAuthOptions {
    pub server_url: String,
    pub authorization_code: Option<String>,
    pub iss: Option<String>,
    pub scope: Option<String>,
    pub resource_metadata_url: Option<String>,
    pub force_reauthorization: bool,
}

/// The answer of [`sdk_auth`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SdkAuthResult {
    Authorized,
    Redirect,
}

/// The SDK's `auth()`: discovery, client registration, code exchange or refresh, or the start
/// of an authorization (read from the SDK, not probed as a whole).
pub fn sdk_auth(
    provider: &dyn McpOAuthClientProvider,
    options: &SdkAuthOptions,
    fetch: &FetchLike,
    cancel: &CancelToken,
) -> Result<SdkAuthResult, McpOAuthError> {
    let cached = provider.discovery_state()?.filter(|s| {
        s.get("authorizationServerUrl")
            .is_some_and(Value::is_string)
    });
    let discovered = match cached {
        Some(state) => state,
        None => {
            let state = discover_oauth_server_info(fetch, &options.server_url, cancel)?;
            provider.save_discovery_state(&state)?;
            state
        }
    };
    let as_url = discovered
        .get("authorizationServerUrl")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string();
    provider.save_authorization_server_url(&as_url);
    let metadata = discovered
        .get("authorizationServerMetadata")
        .and_then(Value::as_object)
        .cloned();
    let resource = select_resource_url(
        &options.server_url,
        discovered
            .get("resourceMetadata")
            .and_then(Value::as_object),
    )?;

    let client = match provider.client_information()? {
        Some(client) => client,
        None => {
            if options.authorization_code.is_some() {
                return Err(McpOAuthError::other(
                    "Existing OAuth client information is required when exchanging an authorization code",
                ));
            }
            let client = register_client(
                fetch,
                &as_url,
                metadata.as_ref(),
                &provider.client_metadata(),
                cancel,
            )?;
            provider.save_client_information(client.clone())?;
            client
        }
    };

    if let Some(code) = &options.authorization_code {
        if let (Some(iss), Some(issuer)) = (
            options.iss.as_deref(),
            metadata
                .as_ref()
                .and_then(|m| m.get("issuer"))
                .and_then(Value::as_str),
        ) && iss != issuer
        {
            return Err(McpOAuthError::other(format!(
                "Authorization server issuer mismatch: expected {issuer}, got {iss}"
            )));
        }
        let tokens = exchange_authorization(
            fetch,
            &as_url,
            &ExchangeAuthorizationOptions {
                metadata: metadata.clone(),
                client_information: client,
                authorization_code: code.clone(),
                code_verifier: provider.code_verifier()?,
                redirect_uri: provider.redirect_url(),
                resource,
            },
            cancel,
        )?;
        provider.save_tokens(tokens)?;
        return Ok(SdkAuthResult::Authorized);
    }

    if !options.force_reauthorization
        && let Some(tokens) = provider.tokens()?
        && let Some(refresh_token) = oauth_str(&tokens, "refresh_token").filter(|t| !t.is_empty())
    {
        let refreshed = refresh_authorization(
            fetch,
            &as_url,
            &RefreshAuthorizationOptions {
                metadata: metadata.clone(),
                client_information: client.clone(),
                refresh_token: refresh_token.to_string(),
                resource: resource.clone(),
            },
            cancel,
        );
        match refreshed {
            Ok(tokens) => {
                provider.save_tokens(tokens)?;
                return Ok(SdkAuthResult::Authorized);
            }
            Err(McpOAuthError::OAuth { code, .. }) if code == "invalid_grant" => {
                provider.invalidate_credentials("tokens")?;
            }
            Err(McpOAuthError::OAuth { code, .. })
                if code == "invalid_client" || code == "unauthorized_client" =>
            {
                provider.invalidate_credentials("all")?;
            }
            Err(error) => return Err(error),
        }
    }

    let started = start_authorization(
        &as_url,
        &StartAuthorizationOptions {
            metadata,
            client_information: client,
            redirect_url: provider.redirect_url(),
            scope: options.scope.clone(),
            state: provider.state(),
            resource,
        },
    )?;
    provider.save_code_verifier(&started.code_verifier)?;
    provider.redirect_to_authorization(&started.authorization_url)?;
    Ok(SdkAuthResult::Redirect)
}

/// `registerClient(authorizationServerUrl, { metadata, clientMetadata })`.
pub fn register_client(
    fetch: &FetchLike,
    authorization_server_url: &str,
    metadata: Option<&Map<String, Value>>,
    client_metadata: &Map<String, Value>,
    cancel: &CancelToken,
) -> Result<OAuthClientInformationMixed, McpOAuthError> {
    let url = match metadata {
        Some(m) => m
            .get("registration_endpoint")
            .and_then(Value::as_str)
            .map(str::to_string)
            .ok_or_else(|| {
                McpOAuthError::other(
                    "Incompatible auth server: does not support dynamic client registration",
                )
            })?,
        None => zc_net::url::Url::parse(authorization_server_url)
            .and_then(|u| u.join("/register"))
            .map(|u| u.href())
            .map_err(|e| McpOAuthError::other(e.to_string()))?,
    };
    let mut request = FetchRequest::new("POST", &url).header("Content-Type", "application/json");
    request.body = Some(FetchBody::Text(zc_json::stringify::to_string(
        &Value::Object(client_metadata.clone()),
    )));
    let response = fetch(request, cancel).map_err(|e| McpOAuthError::other(e.to_string()))?;
    let status = response.status;
    let ok = response.ok();
    let text = response
        .text()
        .map_err(|e| McpOAuthError::other(e.to_string()))?;
    let body = serde_json::from_str::<Value>(&text).ok();
    if !ok {
        if let Some(code) = body
            .as_ref()
            .and_then(|b| b.get("error"))
            .and_then(Value::as_str)
        {
            let message = body
                .as_ref()
                .and_then(|b| b.get("error_description"))
                .and_then(Value::as_str)
                .unwrap_or(code)
                .to_string();
            return Err(McpOAuthError::OAuth {
                code: code.to_string(),
                message,
            });
        }
        return Err(McpOAuthError::OAuth {
            code: "server_error".into(),
            message: format!("HTTP {status}: Invalid OAuth error response. Raw body: {text}"),
        });
    }
    body.and_then(|b| b.as_object().cloned())
        .filter(|b| b.get("client_id").is_some_and(Value::is_string))
        .ok_or_else(|| {
            McpOAuthError::other("Invalid client registration response: missing client_id")
        })
}

/// The options of [`exchange_authorization`].
#[derive(Debug, Clone)]
pub struct ExchangeAuthorizationOptions {
    pub metadata: Option<Map<String, Value>>,
    pub client_information: OAuthClientInformationMixed,
    pub authorization_code: String,
    pub code_verifier: String,
    pub redirect_uri: String,
    pub resource: Option<String>,
}

/// `exchangeAuthorization(authorizationServerUrl, options)`: the authorization code grant.
pub fn exchange_authorization(
    fetch: &FetchLike,
    authorization_server_url: &str,
    options: &ExchangeAuthorizationOptions,
    cancel: &CancelToken,
) -> Result<OAuthTokens, McpOAuthError> {
    let url = token_endpoint(authorization_server_url, options.metadata.as_ref())?;
    let mut params = vec![
        ("grant_type".to_string(), "authorization_code".to_string()),
        ("code".to_string(), options.authorization_code.clone()),
        ("code_verifier".to_string(), options.code_verifier.clone()),
        ("redirect_uri".to_string(), options.redirect_uri.clone()),
    ];
    if let Some(resource) = &options.resource {
        params.push(("resource".into(), resource.clone()));
    }
    token_request(
        fetch,
        &url,
        params,
        options.metadata.as_ref(),
        &options.client_information,
        cancel,
    )
}

/// The options of [`start_authorization`].
#[derive(Debug, Clone)]
pub struct StartAuthorizationOptions {
    pub metadata: Option<Map<String, Value>>,
    pub client_information: OAuthClientInformationMixed,
    pub redirect_url: String,
    pub scope: Option<String>,
    pub state: String,
    pub resource: Option<String>,
}

/// The answer of [`start_authorization`].
#[derive(Debug, Clone)]
pub struct StartedAuthorization {
    pub authorization_url: String,
    pub code_verifier: String,
}

/// `startAuthorization(authorizationServerUrl, options)`: the authorize URL with PKCE (S256).
pub fn start_authorization(
    authorization_server_url: &str,
    options: &StartAuthorizationOptions,
) -> Result<StartedAuthorization, McpOAuthError> {
    let endpoint = match options
        .metadata
        .as_ref()
        .and_then(|m| m.get("authorization_endpoint"))
        .and_then(Value::as_str)
    {
        Some(endpoint) => endpoint.to_string(),
        None => zc_net::url::Url::parse(authorization_server_url)
            .and_then(|u| u.join("/authorize"))
            .map(|u| u.href())
            .map_err(|e| McpOAuthError::other(e.to_string()))?,
    };
    let code_verifier = random_base64url(32)?;
    let challenge = base64url(digest::digest(&digest::SHA256, code_verifier.as_bytes()).as_ref());
    let mut params = vec![
        ("response_type".to_string(), "code".to_string()),
        (
            "client_id".to_string(),
            oauth_str(&options.client_information, "client_id")
                .unwrap_or_default()
                .to_string(),
        ),
        ("code_challenge".to_string(), challenge),
        ("code_challenge_method".to_string(), "S256".to_string()),
        ("redirect_uri".to_string(), options.redirect_url.clone()),
        ("state".to_string(), options.state.clone()),
    ];
    if let Some(scope) = options.scope.as_deref().filter(|s| !s.is_empty()) {
        params.push(("scope".into(), scope.into()));
    }
    if let Some(resource) = &options.resource {
        params.push(("resource".into(), resource.clone()));
    }
    let separator = if endpoint.contains('?') { '&' } else { '?' };
    Ok(StartedAuthorization {
        authorization_url: format!(
            "{endpoint}{separator}{}",
            zc_net::url::form_urlencode(&params)
        ),
        code_verifier,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mcp::oauth_credentials::memory_store::MemoryStore;
    use crate::mcp::oauth_refresh::test_server::TestServer;

    const PROBE: &str = include_str!("../../../../lanes/t22/sdk_auth_probe.out");

    fn row(kind: &str, name: &str) -> Value {
        let prefix = format!("{kind}\t{name}\t");
        let line = PROBE
            .lines()
            .find(|line| line.starts_with(&prefix))
            .unwrap_or_else(|| panic!("probe row {prefix:?}"));
        serde_json::from_str(&line[prefix.len()..]).expect("JSON row")
    }

    fn core(rows: &Value) -> Vec<String> {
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
    fn sdk_requests_match_probe() {
        let server = TestServer::start();
        let base = server.base.clone();
        let fetch = fetch_of(None);
        let cancel = CancelToken::new();
        let meta = obj(
            serde_json::json!({"issuer": format!("{base}/as"), "authorization_endpoint": format!("{base}/as/authorize"), "token_endpoint": format!("{base}/as/token"), "registration_endpoint": format!("{base}/as/register")}),
        );
        server.reply(
            "POST /as/token",
            200,
            r#"{"access_token":"at2","token_type":"Bearer","expires_in":60,"refresh_token":"rt2"}"#,
        );
        server.reply(
            "POST /as/register",
            201,
            r#"{"client_id":"new-cid","redirect_uris":["http://127.0.0.1:1/cb"]}"#,
        );
        let tokens = exchange_authorization(
            &fetch,
            &format!("{base}/as"),
            &ExchangeAuthorizationOptions {
                metadata: Some(meta.clone()),
                client_information: obj(serde_json::json!({"client_id": "cid"})),
                authorization_code: "code1".into(),
                code_verifier: "ver1".into(),
                redirect_uri: "http://127.0.0.1:1/cb".into(),
                resource: Some(format!("{base}/mcp")),
            },
            &cancel,
        )
        .expect("exchanged");
        assert_eq!(Value::Object(tokens), row("exchange", "ok"));
        let seen: Vec<String> = server.take_seen().iter().map(|s| server.mask(s)).collect();
        assert_eq!(seen, core(&row("seen", "exchange")));
        let client_meta = obj(
            serde_json::json!({"client_name": "polybius", "redirect_uris": ["http://127.0.0.1:1/cb"], "grant_types": ["authorization_code", "refresh_token"], "response_types": ["code"], "token_endpoint_auth_method": "none"}),
        );
        let client = register_client(
            &fetch,
            &format!("{base}/as"),
            Some(&meta),
            &client_meta,
            &cancel,
        )
        .expect("registered");
        assert_eq!(Value::Object(client), row("register", "ok"));
        let seen: Vec<String> = server.take_seen().iter().map(|s| server.mask(s)).collect();
        assert_eq!(seen, core(&row("seen", "register")));
        let started = start_authorization(
            &format!("{base}/as"),
            &StartAuthorizationOptions {
                metadata: Some(meta),
                client_information: obj(serde_json::json!({"client_id": "cid"})),
                redirect_url: "http://127.0.0.1:1/cb".into(),
                scope: Some("a b".into()),
                state: "st1".into(),
                resource: Some(format!("{base}/mcp")),
            },
        )
        .expect("started");
        let url = zc_net::url::Url::parse(&started.authorization_url).expect("URL");
        let pairs = url.query_pairs();
        let get = |k: &str| pairs.iter().find(|(n, _)| n == k).map(|(_, v)| v.clone());
        let keys: Vec<String> = pairs.iter().map(|(k, _)| k.clone()).collect();
        let got = serde_json::json!([
            format!("{}{}", url.origin(), url.pathname()),
            keys,
            get("code_challenge_method"),
            get("state"),
            get("scope"),
            get("resource"),
            get("redirect_uri"),
            started.code_verifier.len(),
            get("code_challenge").map(|c| c.len())
        ]);
        let got: Value = serde_json::from_str(&server.mask(&got.to_string())).expect("JSON");
        assert_eq!(got, row("start", "params"));
    }

    struct FakeCallbackServer {
        url: String,
        code: Mutex<Option<String>>,
    }

    impl McpOAuthCallbackServer for FakeCallbackServer {
        fn callback_url(&self) -> String {
            self.url.clone()
        }
        fn wait_for_callback(
            &self,
            _timeout: Duration,
            _cancel: &CancelToken,
        ) -> Result<Option<McpOAuthCallback>, McpOAuthError> {
            Ok(self
                .code
                .lock()
                .unwrap_or_else(|p| p.into_inner())
                .take()
                .map(|code| McpOAuthCallback {
                    url: format!("{}?code={code}&state=s", self.url),
                    code,
                }))
        }
        fn close(&self) {}
    }

    #[test]
    fn a_leader_registers_redirects_and_publishes() {
        let server = TestServer::start();
        let base = server.base.clone();
        server.reply(
            "GET /.well-known/oauth-authorization-server",
            200,
            &serde_json::json!({"issuer": base, "authorization_endpoint": format!("{base}/authorize"), "token_endpoint": format!("{base}/token"), "registration_endpoint": format!("{base}/register")}).to_string(),
        );
        server.reply("POST /register", 201, r#"{"client_id":"dcr-1"}"#);
        server.reply(
            "POST /token",
            200,
            r#"{"access_token":"fresh","token_type":"Bearer","refresh_token":"r"}"#,
        );
        let dir = std::env::current_exe()
            .expect("the test executable path")
            .with_file_name(format!("t22-interactive-{}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("scratch");
        struct DirStore(MemoryStore, String);
        impl McpOAuthCredentialStore for DirStore {
            fn file_path(&self) -> String {
                self.1.clone()
            }
            fn load(&self, k: &str) -> Result<Option<String>, McpOAuthError> {
                self.0.load(k)
            }
            fn load_many(
                &self,
                k: &[String],
            ) -> Result<std::collections::BTreeMap<String, Option<String>>, McpOAuthError>
            {
                self.0.load_many(k)
            }
            fn save_many(&self, e: &[(String, String)]) -> Result<(), McpOAuthError> {
                self.0.save_many(e)
            }
            fn delete(&self, k: &str) -> Result<(), McpOAuthError> {
                self.0.delete(k)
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
                e: &[(String, String)],
            ) -> Result<std::collections::BTreeMap<String, bool>, McpOAuthError> {
                self.0.delete_if_values(e)
            }
        }
        let store = Arc::new(DirStore(
            MemoryStore::default(),
            dir.join("credentials.json").to_string_lossy().into_owned(),
        ));
        let shown: Arc<Mutex<Vec<String>>> = Arc::default();
        let sink = shown.clone();
        let input = McpInteractiveAuthorizationInput {
            adapter_instance_id: None,
            config: McpAuthorizationCodeOAuthConfig::default(),
            credential_store: store.clone(),
            create_callback_server: Some(Arc::new(|path: &str, _state: &str| {
                Ok(Arc::new(FakeCallbackServer {
                    url: format!("http://127.0.0.1:1{path}"),
                    code: Mutex::new(Some("the-code".into())),
                }) as Arc<dyn McpOAuthCallbackServer>)
            })),
            fetch_fn: None,
            force_reauthorization: false,
            key_prefix: "mcp:oauth:t".into(),
            logger: None,
            on_authorization_required: Some(Arc::new(move |c: &McpOAuthAuthorizationContext| {
                sink.lock()
                    .unwrap_or_else(|p| p.into_inner())
                    .push(c.authorization_url.clone());
                Ok(())
            })),
            open_authorization_url: None,
            requested_scope: None,
            resource_metadata_url: None,
            server_name: "srv one".into(),
            server_url: format!("{base}/mcp"),
            transaction_ttl_ms: Some(2_000),
        };
        let outcome = run_mcp_interactive_authorization(&input, &CancelToken::new()).expect("ran");
        assert_eq!(outcome, McpInteractiveAuthorizationOutcome::Authorized);
        let canonical = load_canonical_credentials(store.as_ref(), "mcp:oauth:t")
            .expect("load")
            .expect("published");
        assert_eq!(oauth_str(&canonical.tokens, "access_token"), Some("fresh"));
        assert_eq!(
            oauth_str(&canonical.client_information, "client_id"),
            Some("dcr-1")
        );
        assert!(
            shown.lock().unwrap_or_else(|p| p.into_inner())[0].starts_with(&format!(
                "{base}/authorize?response_type=code&client_id=dcr-1"
            ))
        );
        let seen = server.take_seen();
        assert!(seen.iter().any(
            |s| s.starts_with("POST /register") && s.contains("/oauth/callback/mcp/srv%20one")
        ));
        assert!(
            seen.iter()
                .any(|s| s.starts_with("POST /token") && s.contains("code=the-code"))
        );
        assert!(store.get_pending().is_none());
        std::fs::remove_dir_all(&dir).expect("scratch removed");

        impl DirStore {
            fn get_pending(&self) -> Option<String> {
                self.0.get("mcp:oauth:t:pending_authorization")
            }
        }
    }

    /// The whole interactive flow with the real pieces: the shared credential store in a
    /// scratch directory, the real localhost callback listener, and a fake browser opener that
    /// calls the callback URL the way a browser following the redirect would.
    #[test]
    fn the_whole_flow_with_the_shared_store_and_the_real_listener() {
        use crate::auth::shared_credentials::{
            SharedZCodeCredentialStoreOptions, create_shared_zcode_credential_store,
        };
        let server = TestServer::start();
        let base = server.base.clone();
        server.reply(
            "GET /.well-known/oauth-authorization-server",
            200,
            &serde_json::json!({"issuer": base, "authorization_endpoint": format!("{base}/authorize"), "token_endpoint": format!("{base}/token"), "registration_endpoint": format!("{base}/register")}).to_string(),
        );
        server.reply("POST /register", 201, r#"{"client_id":"dcr-2"}"#);
        server.reply(
            "POST /token",
            200,
            r#"{"access_token":"real-flow","token_type":"Bearer","refresh_token":"r2"}"#,
        );
        let dir = std::env::current_exe()
            .expect("the test executable path")
            .with_file_name(format!("t22-real-flow-{}", std::process::id()));
        let store = Arc::new(create_shared_zcode_credential_store(
            &SharedZCodeCredentialStoreOptions {
                base_dir: Some(dir.to_string_lossy().into_owned()),
                env: std::collections::BTreeMap::from([(
                    "ZCODE_CREDENTIAL_SECRET".to_string(),
                    "test".to_string(),
                )]),
                home: dir.to_string_lossy().into_owned(),
                ..Default::default()
            },
        ));
        // The lease is a non-recursive mkdir beside the credential file (as in the original's
        // acquireFileLock): its directory must exist.
        let credentials_file =
            crate::mcp::oauth_credentials::McpOAuthCredentialStore::file_path(store.as_ref());
        std::fs::create_dir_all(
            std::path::Path::new(&credentials_file)
                .parent()
                .expect("dir"),
        )
        .expect("credential directory");
        let callback_answers: Arc<Mutex<Vec<(u16, String)>>> = Arc::default();
        let answers = callback_answers.clone();
        // The fake opener: no browser; it reads redirect_uri and state of the authorization
        // URL and calls the listener with a code.
        let opener: McpOAuthAuthorizationCallback =
            Arc::new(move |c: &McpOAuthAuthorizationContext| {
                let url = zc_net::url::Url::parse(&c.authorization_url).expect("URL");
                let pairs = url.query_pairs();
                let get = |k: &str| {
                    pairs
                        .iter()
                        .find(|(n, _)| n == k)
                        .map(|(_, v)| v.clone())
                        .unwrap_or_default()
                };
                let target = format!(
                    "{}?code=browser-code&state={}",
                    get("redirect_uri"),
                    zc_net::url::encode_uri_component(&get("state"))
                );
                let answers = answers.clone();
                std::thread::spawn(move || {
                    let client = zc_net::client::Client::new(Default::default());
                    let response = client
                        .send(
                            zc_net::client::Request::get(
                                zc_net::url::Url::parse(&target).expect("callback URL"),
                            ),
                            &CancelToken::new(),
                        )
                        .expect("callback answered");
                    let status = response.status;
                    let text = response.text(1 << 16).unwrap_or_default();
                    answers
                        .lock()
                        .unwrap_or_else(|p| p.into_inner())
                        .push((status, text));
                });
                Ok(())
            });
        let input = McpInteractiveAuthorizationInput {
            adapter_instance_id: None,
            config: McpAuthorizationCodeOAuthConfig::default(),
            credential_store: store.clone(),
            create_callback_server: None,
            fetch_fn: None,
            force_reauthorization: false,
            key_prefix: "mcp:oauth:real".into(),
            logger: None,
            on_authorization_required: None,
            open_authorization_url: Some(opener),
            requested_scope: None,
            resource_metadata_url: None,
            server_name: "real".into(),
            server_url: format!("{base}/mcp"),
            transaction_ttl_ms: Some(5_000),
        };
        let outcome = run_mcp_interactive_authorization(&input, &CancelToken::new()).expect("ran");
        assert_eq!(outcome, McpInteractiveAuthorizationOutcome::Authorized);
        let canonical = load_canonical_credentials(store.as_ref(), "mcp:oauth:real")
            .expect("load")
            .expect("published");
        assert_eq!(
            oauth_str(&canonical.tokens, "access_token"),
            Some("real-flow")
        );
        assert_eq!(
            oauth_str(&canonical.client_information, "client_id"),
            Some("dcr-2")
        );
        let seen = server.take_seen();
        assert!(
            seen.iter()
                .any(|s| s.starts_with("POST /token") && s.contains("code=browser-code")),
            "{seen:?}"
        );
        assert!(
            seen.iter().any(|s| s.starts_with("POST /register")
                && s.contains("http://127.0.0.1:")
                && s.contains("/oauth/callback/mcp/real")),
            "{seen:?}"
        );
        let answers = callback_answers.lock().unwrap_or_else(|p| p.into_inner());
        assert_eq!(
            answers.as_slice(),
            &[(
                200,
                crate::auth::localhost_callback::SUCCESS_TEXT.to_string()
            )]
        );
        // The file on disk holds only encrypted values.
        let raw = std::fs::read_to_string(
            crate::mcp::oauth_credentials::McpOAuthCredentialStore::file_path(store.as_ref()),
        )
        .expect("credential file");
        let record: Map<String, Value> = serde_json::from_str(&raw).expect("JSON object");
        assert!(!record.is_empty());
        assert!(
            record
                .values()
                .all(|v| v.as_str().is_some_and(|s| s.starts_with("enc:v1:")))
        );
    }

    #[test]
    fn callback_paths_are_normalized() {
        assert_eq!(normalize_callback_path(Some("cb"), "x"), "/cb");
        assert_eq!(
            normalize_callback_path(None, "a/b"),
            "/oauth/callback/mcp/a%2Fb"
        );
    }
}
