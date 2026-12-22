//! Port of `apps/zcode-cli/packages/adapters/src/mcp/oauth.ts` (577 lines): the legacy
//! authorization code session and its `OAuthClientProvider`, which since the two-phase design
//! hands every authorization off to phase 2 (`oauth_interactive.rs`).
//!
//! Differences:
//! - The provider implements [`McpOAuthClientProvider`] (the SDK interface written out in
//!   `oauth_interactive.rs`); its state is behind one mutex, never held across store calls.
//! - `options.credentialStore ?? createSharedZCodeCredentialStore()`: without a store the
//!   session uses `auth::shared_credentials` with
//!   `process_shared_credential_store_options()` (the process environment and `HOME`, read
//!   through `zc_shared::port_env`); without a callback factory it uses
//!   `auth::localhost_callback::create_mcp_oauth_callback_server()`.
//! - `waitForAuthorizationCallback()` takes the session timeout and a cancel token; it answers
//!   the query pairs of the callback URL.

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use ring::digest;
use serde_json::{Map, Value};
use zc_contracts::logging::logger::{LogContext, Logger};
use zc_rt::CancelToken;

use super::oauth_credentials::{
    CredentialPairSource, MCP_OAUTH_CANONICAL_CREDENTIALS_KEY,
    MCP_OAUTH_SUPPORTED_CREDENTIAL_VERSIONS, McpOAuthCredentialStore, OAuthClientInformationMixed,
    OAuthTokens, PublishCanonicalCredentialsInput, derive_credential_pair,
    is_canonical_credentials, oauth_str, publish_canonical_credentials,
};
use super::oauth_errors::{
    InteractiveAuthorizationRequiredInput, McpOAuthError, McpOAuthInteractiveRequiredReason,
    create_interactive_authorization_required_error,
};
pub use super::oauth_interactive::McpAuthorizationCodeOAuthConfig;
use super::oauth_interactive::{
    CreateMcpOAuthCallbackServer, McpOAuthAuthorizationCallback, McpOAuthCallbackServer,
    McpOAuthClientProvider, client_metadata, normalize_callback_path, random_base64url,
    static_client,
};
pub use super::oauth_shared::McpOAuthAuthorizationContext;
use super::oauth_shared::{
    LoadDiscoveryRecordOptions, OAuthDiscoveryState, load_discovery_record, save_discovery_record,
};

const DEFAULT_MCP_OAUTH_CALLBACK_TIMEOUT_MS: u64 = 5 * 60 * 1000;

/// `options.credentialStore ?? createSharedZCodeCredentialStore()`.
pub fn credential_store_or_default(
    store: Option<Arc<dyn McpOAuthCredentialStore>>,
) -> Arc<dyn McpOAuthCredentialStore> {
    store.unwrap_or_else(|| {
        Arc::new(
            crate::auth::shared_credentials::create_shared_zcode_credential_store(
                &crate::auth::shared_credentials::process_shared_credential_store_options(),
            ),
        )
    })
}

#[derive(Debug, Clone)]
struct CredentialSnapshot {
    raw: String,
}

#[derive(Debug, Clone)]
struct StoredCredentialPair {
    client_information: Option<OAuthClientInformationMixed>,
    source: CredentialPairSource,
    tokens: Option<OAuthTokens>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum TransactionClientSource {
    Canonical,
    Legacy,
    Registered,
}

/// The run-time options of a session.
#[derive(Clone, Default)]
pub struct McpOAuthRuntimeOptions {
    pub authorization_timeout_ms: Option<u64>,
    pub credential_store: Option<Arc<dyn McpOAuthCredentialStore>>,
    pub create_callback_server: Option<CreateMcpOAuthCallbackServer>,
    pub on_authorization_required: Option<McpOAuthAuthorizationCallback>,
    pub open_authorization_url: Option<McpOAuthAuthorizationCallback>,
}

/// A legacy authorization code session.
pub struct McpOAuthSession {
    callback_server: Arc<dyn McpOAuthCallbackServer>,
    provider: Arc<ZCodeMcpAuthorizationCodeProvider>,
    pub timeout_ms: u64,
}

impl McpOAuthSession {
    pub fn close(&self) {
        self.callback_server.close();
        self.provider.close();
    }

    pub fn provider(&self) -> Arc<dyn McpOAuthClientProvider> {
        self.provider.clone()
    }

    pub fn has_pending_authorization(&self) -> bool {
        self.provider.lock().pending_authorization
    }

    /// The query pairs of the callback URL.
    pub fn wait_for_authorization_callback(
        &self,
        cancel: &CancelToken,
    ) -> Result<Vec<(String, String)>, McpOAuthError> {
        let callback = self
            .callback_server
            .wait_for_callback(Duration::from_millis(self.timeout_ms), cancel)?
            .ok_or_else(|| McpOAuthError::other("MCP OAuth authorization callback timed out"))?;
        Ok(zc_net::url::Url::parse(&callback.url)
            .map(|u| u.query_pairs())
            .unwrap_or_default())
    }
}

/// The input of [`create_mcp_authorization_code_oauth_session`].
#[derive(Clone)]
pub struct CreateMcpAuthorizationCodeOAuthSessionInput {
    pub adapter_instance_id: Option<String>,
    pub config: McpAuthorizationCodeOAuthConfig,
    pub logger: Option<Arc<dyn Logger>>,
    pub options: McpOAuthRuntimeOptions,
    pub server_name: String,
    pub server_url: String,
}

pub fn create_mcp_authorization_code_oauth_session(
    input: CreateMcpAuthorizationCodeOAuthSessionInput,
) -> Result<McpOAuthSession, McpOAuthError> {
    let state = random_base64url(24)?;
    let callback_path =
        normalize_callback_path(input.config.redirect_path.as_deref(), &input.server_name);
    let create = input
        .options
        .create_callback_server
        .clone()
        .unwrap_or_else(crate::auth::localhost_callback::create_mcp_oauth_callback_server);
    let callback_server = create(&callback_path, &state)?;
    let credential_store = credential_store_or_default(input.options.credential_store.clone());
    let key_prefix =
        create_credential_key_prefix(&input.server_name, &input.server_url, &input.config);
    let provider = Arc::new(ZCodeMcpAuthorizationCodeProvider {
        adapter_instance_id: input.adapter_instance_id,
        callback_url: callback_server.callback_url(),
        config: input.config,
        credential_store,
        key_prefix,
        logger: input.logger,
        on_authorization_required: input.options.on_authorization_required,
        open_authorization_url: input.options.open_authorization_url,
        server_name: input.server_name,
        transaction_id: sha256_hex(&state),
        state_value: state,
        memory: Mutex::new(ProviderState::default()),
    });
    Ok(McpOAuthSession {
        callback_server,
        provider,
        timeout_ms: input
            .options
            .authorization_timeout_ms
            .unwrap_or(DEFAULT_MCP_OAUTH_CALLBACK_TIMEOUT_MS),
    })
}

#[derive(Default)]
struct ProviderState {
    canonical_snapshot: Option<CredentialSnapshot>,
    credential_snapshots_loaded: bool,
    legacy_client_snapshot: Option<CredentialSnapshot>,
    legacy_tokens_snapshot: Option<CredentialSnapshot>,
    stored_credential_pair: Option<StoredCredentialPair>,
    stored_credential_pair_loaded: bool,
    pending_authorization: bool,
    transaction_client_information: Option<OAuthClientInformationMixed>,
    transaction_client_source: Option<TransactionClientSource>,
    verifier_persisted: bool,
}

impl ProviderState {
    fn reset_credential_snapshots(&mut self) {
        self.canonical_snapshot = None;
        self.credential_snapshots_loaded = false;
        self.legacy_client_snapshot = None;
        self.legacy_tokens_snapshot = None;
        self.stored_credential_pair = None;
        self.stored_credential_pair_loaded = false;
    }
}

struct ZCodeMcpAuthorizationCodeProvider {
    adapter_instance_id: Option<String>,
    callback_url: String,
    config: McpAuthorizationCodeOAuthConfig,
    credential_store: Arc<dyn McpOAuthCredentialStore>,
    key_prefix: String,
    logger: Option<Arc<dyn Logger>>,
    on_authorization_required: Option<McpOAuthAuthorizationCallback>,
    open_authorization_url: Option<McpOAuthAuthorizationCallback>,
    server_name: String,
    state_value: String,
    transaction_id: String,
    memory: Mutex<ProviderState>,
}

fn sha256_hex(value: &str) -> String {
    digest::digest(&digest::SHA256, value.as_bytes())
        .as_ref()
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

/// A redacted digest for logs: identifiers such as client_id are logged as a hash prefix.
fn hash_identifier(value: Option<&str>) -> Option<String> {
    value
        .filter(|v| !v.is_empty())
        .map(|v| sha256_hex(v)[..12].to_string())
}

impl ZCodeMcpAuthorizationCodeProvider {
    fn lock(&self) -> std::sync::MutexGuard<'_, ProviderState> {
        self.memory.lock().unwrap_or_else(|p| p.into_inner())
    }

    fn key(&self, name: &str) -> String {
        format!("{}:{name}", self.key_prefix)
    }

    fn verifier_key(&self) -> String {
        self.key(&format!("code_verifier:{}", self.state_value))
    }

    /// Diagnostic logs carry safe identifiers only: pid, adapter id, key prefix, state hash.
    fn log_context(&self) -> Map<String, Value> {
        let mut extra = Map::new();
        if let Some(id) = &self.adapter_instance_id {
            extra.insert("adapterInstanceId".into(), id.clone().into());
        }
        extra.insert("credentialKeyPrefix".into(), self.key_prefix.clone().into());
        extra.insert("mcpServerName".into(), self.server_name.clone().into());
        extra.insert("oauthStateId".into(), self.transaction_id[..16].into());
        extra.insert("processId".into(), std::process::id().into());
        extra
    }

    fn log(&self, warn: bool, message: &str, event: &str, extra: Map<String, Value>) {
        let Some(logger) = &self.logger else { return };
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

    fn delete_if_value(&self, key: &str, raw: &str) -> Result<bool, McpOAuthError> {
        self.credential_store
            .delete_many_if_value(key, raw, &[key.to_string()])
    }

    fn parse_json_snapshot(
        &self,
        key: &str,
        raw: Option<String>,
    ) -> Result<Option<(CredentialSnapshot, Value)>, McpOAuthError> {
        let Some(raw) = raw.filter(|r| !r.is_empty()) else {
            return Ok(None);
        };
        match serde_json::from_str::<Value>(&raw) {
            Ok(value) => Ok(Some((CredentialSnapshot { raw }, value))),
            Err(_) => {
                self.delete_if_value(key, &raw)?;
                Ok(None)
            }
        }
    }

    fn load_credential_snapshots(&self) -> Result<(), McpOAuthError> {
        if self.lock().credential_snapshots_loaded {
            return Ok(());
        }
        let canonical_key = self.key(MCP_OAUTH_CANONICAL_CREDENTIALS_KEY);
        let legacy_client_key = self.key("client_information");
        let legacy_tokens_key = self.key("tokens");
        let values: BTreeMap<String, Option<String>> = self.credential_store.load_many(&[
            canonical_key.clone(),
            legacy_client_key.clone(),
            legacy_tokens_key.clone(),
        ])?;
        let get = |k: &str| values.get(k).cloned().flatten();
        let parsed_canonical = self.parse_json_snapshot(&canonical_key, get(&canonical_key))?;
        let mut canonical_snapshot = None;
        if let Some((snapshot, value)) = parsed_canonical {
            let unknown_version = value
                .as_object()
                .and_then(|o| o.get("version"))
                .and_then(Value::as_f64)
                .is_some_and(|v| {
                    !(v.fract() == 0.0
                        && MCP_OAUTH_SUPPORTED_CREDENTIAL_VERSIONS.contains(&(v as i64)))
                });
            if unknown_version {
                // CLI and desktop upgrade independently and share the credential file. An old
                // version can only ignore an unknown version; it must not delete a pair a newer
                // version wrote as if it were corrupt.
            } else if !is_canonical_credentials(&value) {
                self.delete_if_value(&canonical_key, &snapshot.raw)?;
            } else {
                canonical_snapshot = Some(snapshot);
            }
        }
        let legacy_client = self
            .parse_json_snapshot(&legacy_client_key, get(&legacy_client_key))?
            .map(|(s, _)| s);
        let legacy_tokens = self
            .parse_json_snapshot(&legacy_tokens_key, get(&legacy_tokens_key))?
            .map(|(s, _)| s);
        // A shared credential read can fail on a lock timeout or a passing I/O error. Only a
        // complete snapshot publishes the cache and the loaded flag, so the next call of the
        // same provider retries.
        let mut state = self.lock();
        state.canonical_snapshot = canonical_snapshot;
        state.legacy_client_snapshot = legacy_client;
        state.legacy_tokens_snapshot = legacy_tokens;
        state.credential_snapshots_loaded = true;
        Ok(())
    }

    fn load_stored_credential_pair(&self) -> Result<Option<StoredCredentialPair>, McpOAuthError> {
        {
            let state = self.lock();
            if state.stored_credential_pair_loaded {
                return Ok(state.stored_credential_pair.clone());
            }
        }
        self.load_credential_snapshots()?;
        let mut state = self.lock();
        // Delegated to the shared pure function: the interleaved canonical and legacy rules
        // exist once. Derived from the snapshots already read; the snapshots stay here because
        // compare-and-delete needs the raw values this caller read.
        let pair = derive_credential_pair(
            state.canonical_snapshot.as_ref().map(|s| s.raw.as_str()),
            state
                .legacy_client_snapshot
                .as_ref()
                .map(|s| s.raw.as_str()),
            state
                .legacy_tokens_snapshot
                .as_ref()
                .map(|s| s.raw.as_str()),
        );
        state.stored_credential_pair = pair.map(|pair| StoredCredentialPair {
            client_information: pair.client_information,
            source: pair.source,
            tokens: pair.tokens,
        });
        state.stored_credential_pair_loaded = true;
        Ok(state.stored_credential_pair.clone())
    }

    fn invalidate_credential_snapshot(&self, scope: &str) -> Result<(), McpOAuthError> {
        self.load_credential_snapshots()?;
        let (canonical, legacy_client, legacy_tokens) = {
            let state = self.lock();
            (
                state.canonical_snapshot.clone(),
                state.legacy_client_snapshot.clone(),
                state.legacy_tokens_snapshot.clone(),
            )
        };
        let canonical_key = self.key(MCP_OAUTH_CANONICAL_CREDENTIALS_KEY);
        let mut expected: Vec<(String, String)> = Vec::new();
        if let Some(snapshot) = &canonical {
            expected.push((canonical_key.clone(), snapshot.raw.clone()));
        }
        if (scope == "all" || scope == "client")
            && let Some(snapshot) = &legacy_client
        {
            expected.push((self.key("client_information"), snapshot.raw.clone()));
        }
        if let Some(snapshot) = &legacy_tokens {
            expected.push((self.key("tokens"), snapshot.raw.clone()));
        }
        let deleted = self.credential_store.delete_if_values(&expected)?;
        let canonical_deleted = canonical
            .as_ref()
            .and_then(|_| deleted.get(&canonical_key).copied());
        let mut extra = self.log_context();
        if let Some(d) = canonical_deleted {
            extra.insert("canonicalDeleted".into(), d.into());
        }
        // canonicalDeleted=false means the compare-and-delete lost: another transaction
        // published a new pair and this invalidation keeps the winner. A normal outcome.
        extra.insert("hadCanonicalSnapshot".into(), canonical.is_some().into());
        extra.insert("invalidationScope".into(), scope.into());
        if let Some(d) = deleted.get(&self.key("client_information")) {
            extra.insert("legacyClientDeleted".into(), (*d).into());
        }
        if let Some(d) = deleted.get(&self.key("tokens")) {
            extra.insert("legacyTokensDeleted".into(), (*d).into());
        }
        extra.insert(
            "status".into(),
            if canonical_deleted == Some(false) {
                "cancelled"
            } else {
                "completed"
            }
            .into(),
        );
        self.log(
            true,
            "MCP OAuth credential snapshot invalidation resolved",
            "mcp.oauth.credentials.invalidate_snapshot",
            extra,
        );

        let mut state = self.lock();
        if scope == "all" || scope == "client" {
            state.transaction_client_information = None;
            state.transaction_client_source = None;
        } else if state.transaction_client_source == Some(TransactionClientSource::Canonical)
            || (canonical.is_some()
                && state.transaction_client_source == Some(TransactionClientSource::Legacy))
        {
            if canonical_deleted == Some(false) {
                // The snapshot was replaced by another process: the loser must not delete the
                // new pair; the local cache is cleared so the SDK's retry reads the winner.
                state.transaction_client_information = None;
                state.transaction_client_source = None;
            } else if canonical_deleted == Some(true) {
                // The token is gone but the dynamic client still serves a new authorization.
                state.transaction_client_source = Some(TransactionClientSource::Registered);
            }
        }
        state.reset_credential_snapshots();
        Ok(())
    }

    fn clear_verifier(&self) -> Result<(), McpOAuthError> {
        if !self.lock().verifier_persisted {
            return Ok(());
        }
        self.credential_store.delete(&self.verifier_key())?;
        self.lock().verifier_persisted = false;
        Ok(())
    }

    fn close(&self) {
        // The PKCE verifier belongs to this state only. On an adapter timeout or close this
        // transaction is cleaned, never the verifier another concurrent authorization of the
        // same configuration waits on. Best effort: after a successful exchange a lock timeout
        // or a corrupt file must not turn the main path into a connection failure.
        if let Err(error) = self.clear_verifier() {
            let mut extra = Map::new();
            if let Some(id) = &self.adapter_instance_id {
                extra.insert("adapterInstanceId".into(), id.clone().into());
            }
            extra.insert("error".into(), error.message().into());
            extra.insert("mcpServerName".into(), self.server_name.clone().into());
            extra.insert("oauthStateId".into(), self.transaction_id[..16].into());
            extra.insert("processId".into(), std::process::id().into());
            extra.insert("status".into(), "failed".into());
            self.log(
                true,
                "MCP OAuth verifier cleanup failed",
                "mcp.oauth.verifier.cleanup_failed",
                extra,
            );
        }
        let mut state = self.lock();
        state.transaction_client_information = None;
        state.transaction_client_source = None;
        state.reset_credential_snapshots();
    }
}

impl McpOAuthClientProvider for ZCodeMcpAuthorizationCodeProvider {
    fn redirect_url(&self) -> String {
        self.callback_url.clone()
    }

    fn client_metadata(&self) -> Map<String, Value> {
        client_metadata(
            &self.config,
            &self.server_name,
            &self.callback_url,
            self.config.scope.as_deref(),
        )
    }

    fn state(&self) -> String {
        self.state_value.clone()
    }

    fn client_information(&self) -> Result<Option<OAuthClientInformationMixed>, McpOAuthError> {
        if let Some(client) = static_client(&self.config) {
            return Ok(Some(client));
        }
        if let Some(client) = self.lock().transaction_client_information.clone() {
            return Ok(Some(client));
        }
        if let Some(pair) = self.load_stored_credential_pair()?
            && let Some(client) = pair.client_information
        {
            let mut state = self.lock();
            state.transaction_client_information = Some(client.clone());
            state.transaction_client_source = Some(match pair.source {
                CredentialPairSource::Canonical => TransactionClientSource::Canonical,
                CredentialPairSource::Legacy => TransactionClientSource::Legacy,
            });
            return Ok(Some(client));
        }
        // The transition seam: `None` would make the SDK register at once, but DCR belongs to
        // phase 2 now. Without a client there is no refresh token either and only interactive
        // authorization can help, so this fails as "interactive required" and leaves no unused
        // registration at the authorization server.
        Err(create_interactive_authorization_required_error(
            InteractiveAuthorizationRequiredInput {
                cause: None,
                reason: McpOAuthInteractiveRequiredReason::NoCredentials,
                required_scope: None,
                resource_metadata_url: None,
                server_name: self.server_name.clone(),
            },
        ))
    }

    fn save_client_information(
        &self,
        client: OAuthClientInformationMixed,
    ) -> Result<(), McpOAuthError> {
        // The SDK reads the provider again at the code exchange. The registration is pinned to
        // the provider of this state, and the legacy client is written first as the recovery
        // seed after a provider rebuild; this transaction then reads only the memory value.
        self.credential_store.save_many(&[(
            self.key("client_information"),
            zc_json::stringify::to_string(&Value::Object(client.clone())),
        )])?;
        let mut state = self.lock();
        state.transaction_client_information = Some(client);
        state.transaction_client_source = Some(TransactionClientSource::Registered);
        Ok(())
    }

    fn tokens(&self) -> Result<Option<OAuthTokens>, McpOAuthError> {
        Ok(self
            .load_stored_credential_pair()?
            .and_then(|pair| pair.tokens))
    }

    fn save_tokens(&self, tokens: OAuthTokens) -> Result<(), McpOAuthError> {
        let client = self.client_information()?.ok_or_else(|| {
            McpOAuthError::other(format!(
                "Missing MCP OAuth client information for {}",
                self.server_name
            ))
        })?;
        let previous_tokens = self
            .lock()
            .stored_credential_pair
            .as_ref()
            .and_then(|p| p.tokens.clone());
        // Published through the shared helper, so phase 2 and this provider write the same
        // canonical shape (with the unique generation). Client and refresh token come from one
        // authorization; the three keys are written in one cross-process section.
        let published = publish_canonical_credentials(
            self.credential_store.as_ref(),
            &self.key_prefix,
            PublishCanonicalCredentialsInput {
                client_information: client.clone(),
                issuer: None,
                obtained_at: None,
                published_by: self.transaction_id.clone(),
                tokens: tokens.clone(),
            },
        )?;
        {
            let mut state = self.lock();
            state.canonical_snapshot = Some(CredentialSnapshot {
                raw: published.raw.clone(),
            });
            state.legacy_client_snapshot = Some(CredentialSnapshot {
                raw: published.legacy_client_raw.clone(),
            });
            state.legacy_tokens_snapshot = Some(CredentialSnapshot {
                raw: published.legacy_tokens_raw.clone(),
            });
            state.credential_snapshots_loaded = true;
            state.stored_credential_pair = Some(StoredCredentialPair {
                client_information: Some(client.clone()),
                source: CredentialPairSource::Legacy,
                tokens: Some(tokens.clone()),
            });
            state.stored_credential_pair_loaded = true;
            state.transaction_client_source = Some(TransactionClientSource::Canonical);
        }
        // Authorization and refresh had no success event before; only safe identifiers and
        // shapes are logged, never a token.
        let mut extra = self.log_context();
        if let Some(hash) = hash_identifier(oauth_str(&client, "client_id")) {
            extra.insert("clientIdHash".into(), hash.into());
        }
        extra.insert(
            "grantKind".into(),
            if previous_tokens.is_some() {
                "refresh"
            } else {
                "authorization_code"
            }
            .into(),
        );
        let new_refresh = oauth_str(&tokens, "refresh_token").filter(|t| !t.is_empty());
        extra.insert("hasRefreshToken".into(), new_refresh.is_some().into());
        extra.insert(
            "publishedGeneration".into(),
            published.generation[..12].into(),
        );
        let old_refresh = previous_tokens
            .as_ref()
            .and_then(|t| oauth_str(t, "refresh_token"))
            .filter(|t| !t.is_empty());
        extra.insert(
            "refreshTokenRotated".into(),
            matches!((old_refresh, new_refresh), (Some(a), Some(b)) if a != b).into(),
        );
        extra.insert("status".into(), "completed".into());
        if let Some(expires_in) = tokens.get("expires_in") {
            extra.insert("tokenExpiresInSeconds".into(), expires_in.clone());
        }
        self.log(
            false,
            "MCP OAuth credentials published",
            "mcp.oauth.credentials.published",
            extra,
        );
        Ok(())
    }

    fn redirect_to_authorization(&self, _authorization_url: &str) -> Result<(), McpOAuthError> {
        self.lock().pending_authorization = true;
        // The transition seam: this provider reuses the persisted DCR client whose
        // redirect_uris are fixed to the random port of its registration, so the URL may carry
        // "old client_id + new redirect_uri"; the server refuses to redirect (RFC 6749
        // 4.1.2.1), the callback never arrives and retries never heal. The URL is therefore not
        // projected and no browser opens: "interactive required" hands the work to the fresh
        // DCR transaction of phase 2. The callbacks stay unused here, as in the original.
        let _ = (
            &self.on_authorization_required,
            &self.open_authorization_url,
        );
        let mut extra = self.log_context();
        let port = zc_net::url::Url::parse(&self.callback_url)
            .ok()
            .and_then(|u| u.port())
            .map_or(Value::from(0), Value::from);
        extra.insert("callbackPort".into(), port);
        extra.insert("status".into(), "cancelled".into());
        self.log(
            true,
            "MCP OAuth authorization handed off to interactive transaction",
            "mcp.oauth.authorization.handoff",
            extra,
        );
        Err(create_interactive_authorization_required_error(
            InteractiveAuthorizationRequiredInput {
                cause: None,
                reason: McpOAuthInteractiveRequiredReason::LegacyProviderSeam,
                required_scope: None,
                resource_metadata_url: None,
                server_name: self.server_name.clone(),
            },
        ))
    }

    fn save_code_verifier(&self, code_verifier: &str) -> Result<(), McpOAuthError> {
        self.credential_store
            .save_many(&[(self.verifier_key(), code_verifier.to_string())])?;
        self.lock().verifier_persisted = true;
        Ok(())
    }

    fn code_verifier(&self) -> Result<String, McpOAuthError> {
        let verifier = self
            .credential_store
            .load(&self.verifier_key())?
            .filter(|v| !v.is_empty())
            .ok_or_else(|| {
                McpOAuthError::other(format!(
                    "Missing MCP OAuth PKCE verifier for {}",
                    self.server_name
                ))
            })?;
        self.lock().verifier_persisted = true;
        Ok(verifier)
    }

    fn save_discovery_state(&self, state: &OAuthDiscoveryState) -> Result<(), McpOAuthError> {
        // The same timestamped discovery record as phase 2: otherwise one side refreshes the AS
        // metadata while the other keeps an old cache without TTL.
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_millis() as f64)
            .unwrap_or_default();
        save_discovery_record(self.credential_store.as_ref(), &self.key_prefix, state, now)
    }

    fn discovery_state(&self) -> Result<Option<OAuthDiscoveryState>, McpOAuthError> {
        load_discovery_record(
            self.credential_store.as_ref(),
            &self.key_prefix,
            &LoadDiscoveryRecordOptions::default(),
        )
    }

    fn invalidate_credentials(&self, scope: &str) -> Result<(), McpOAuthError> {
        // A failed refresh used to be classified inside the SDK only and left no trace. The SDK
        // does not hand the OAuth error code to the provider, but the scope maps one to one:
        // tokens from invalid_grant; client/all from invalid_client / unauthorized_client.
        let mut extra = self.log_context();
        extra.insert("invalidationScope".into(), scope.into());
        extra.insert("status".into(), "failed".into());
        self.log(
            true,
            "MCP OAuth credentials invalidated",
            "mcp.oauth.credentials.invalidated",
            extra,
        );
        if matches!(scope, "all" | "client" | "tokens") {
            self.invalidate_credential_snapshot(scope)?;
        }
        if matches!(scope, "all" | "verifier") {
            self.clear_verifier()?;
        }
        if matches!(scope, "all" | "discovery") {
            self.credential_store.delete(&self.key("discovery_state"))?;
        }
        Ok(())
    }
}

/// The credential key prefix of a server: OAuth tokens and dynamic client registrations depend
/// on the authorization semantics, so a change of scope, client or redirect needs a new
/// authorization.
pub fn create_credential_key_prefix(
    server_name: &str,
    server_url: &str,
    config: &McpAuthorizationCodeOAuthConfig,
) -> String {
    let joined = [
        server_name,
        server_url,
        config.client_id.as_deref().unwrap_or_default(),
        config.scope.as_deref().unwrap_or_default(),
        config.redirect_path.as_deref().unwrap_or_default(),
    ]
    .join("\n");
    format!("mcp:oauth:{}", &sha256_hex(&joined)[..24])
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mcp::oauth_credentials::memory_store::MemoryStore;
    use crate::mcp::oauth_interactive::McpOAuthCallback;

    const PROBE: &str = include_str!("../../../../lanes/t22/oauth_probe.out");

    fn row(name: &str) -> Value {
        let prefix = format!("prefix\t{name}\t");
        let line = PROBE
            .lines()
            .find(|l| l.starts_with(&prefix))
            .expect("probe row");
        serde_json::from_str(&line[prefix.len()..]).expect("JSON")
    }

    #[test]
    fn key_prefixes_match_probe() {
        let cases = [
            (
                "bare",
                "srv",
                "http://127.0.0.1:1/mcp",
                McpAuthorizationCodeOAuthConfig::default(),
            ),
            (
                "full",
                "srv",
                "http://127.0.0.1:1/mcp",
                McpAuthorizationCodeOAuthConfig {
                    client_id: Some("cid".into()),
                    scope: Some("a b".into()),
                    redirect_path: Some("/cb".into()),
                    ..McpAuthorizationCodeOAuthConfig::default()
                },
            ),
            (
                "scope only",
                "other",
                "http://127.0.0.1:2/",
                McpAuthorizationCodeOAuthConfig {
                    scope: Some("x".into()),
                    ..McpAuthorizationCodeOAuthConfig::default()
                },
            ),
        ];
        for (name, server, url, config) in &cases {
            assert_eq!(
                Value::from(create_credential_key_prefix(server, url, config)),
                row(name),
                "{name}"
            );
        }
    }

    struct NoCallback;
    impl McpOAuthCallbackServer for NoCallback {
        fn callback_url(&self) -> String {
            "http://127.0.0.1:1/cb".into()
        }
        fn wait_for_callback(
            &self,
            _: Duration,
            _: &CancelToken,
        ) -> Result<Option<McpOAuthCallback>, McpOAuthError> {
            Ok(None)
        }
        fn close(&self) {}
    }

    #[test]
    fn the_legacy_provider_hands_off_to_phase_two() {
        let store = Arc::new(MemoryStore::default());
        let session = create_mcp_authorization_code_oauth_session(
            CreateMcpAuthorizationCodeOAuthSessionInput {
                adapter_instance_id: None,
                config: McpAuthorizationCodeOAuthConfig::default(),
                logger: None,
                options: McpOAuthRuntimeOptions {
                    credential_store: Some(store.clone()),
                    create_callback_server: Some(Arc::new(|_: &str, _: &str| {
                        Ok(Arc::new(NoCallback) as Arc<dyn McpOAuthCallbackServer>)
                    })),
                    ..McpOAuthRuntimeOptions::default()
                },
                server_name: "srv".into(),
                server_url: "http://127.0.0.1:1/mcp".into(),
            },
        )
        .expect("session");
        let provider = session.provider();
        let e = provider.client_information().expect_err("no client");
        assert_eq!(
            e.message(),
            "MCP server srv requires interactive OAuth authorization (no_credentials)"
        );
        let e = provider
            .redirect_to_authorization("http://127.0.0.1:1/a")
            .expect_err("handoff");
        assert_eq!(
            e.message(),
            "MCP server srv requires interactive OAuth authorization (legacy_provider_seam)"
        );
        assert!(session.has_pending_authorization());
        provider.save_code_verifier("v").expect("saved");
        assert_eq!(provider.code_verifier().expect("read"), "v");
        session.close();
        assert!(store.keys().iter().all(|k| !k.contains("code_verifier")));
        // Without a factory the session listens on 127.0.0.1 with the real callback server.
        let listening = create_mcp_authorization_code_oauth_session(
            CreateMcpAuthorizationCodeOAuthSessionInput {
                adapter_instance_id: None,
                config: McpAuthorizationCodeOAuthConfig::default(),
                logger: None,
                options: McpOAuthRuntimeOptions {
                    credential_store: Some(store.clone()),
                    ..McpOAuthRuntimeOptions::default()
                },
                server_name: "srv".into(),
                server_url: "http://127.0.0.1:1/mcp".into(),
            },
        )
        .expect("session with the default listener");
        let url = listening.provider().redirect_url();
        assert!(url.starts_with("http://127.0.0.1:"), "{url}");
        assert!(
            url.ends_with("/mcp/oauth/callback/srv") || url.contains("/callback"),
            "{url}"
        );
        listening.close();
    }
}
