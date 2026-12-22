//! Port of `apps/zcode-cli/packages/adapters/src/mcp/oauth-credentials.ts` (334 lines): the
//! canonical MCP OAuth credential pair, its legacy mirrors and the compatibility rules between
//! them.
//!
//! Differences:
//! - The original takes `SharedZCodeCredentialStore` (`auth/shared-credentials.ts`, lane t1/t3,
//!   not ported when this file was written). The methods this directory uses are the trait
//!   [`McpOAuthCredentialStore`] here; the shared store implements it once it exists (request
//!   in lanes/t22/REQUESTS.md). The store methods are blocking and return [`McpOAuthError`].
//! - The SDK types `OAuthTokens` and `OAuthClientInformationMixed` are JSON objects
//!   ([`OAuthTokens`], [`OAuthClientInformationMixed`]) so that every key survives and the key
//!   order of `JSON.stringify` stays the original's. `isDeepStrictEqual` is JSON equality (key
//!   order ignored, as in Node).

use std::collections::BTreeMap;

use ring::digest;
use serde::Serialize;
use serde_json::{Map, Value};

use super::oauth_errors::McpOAuthError;

pub const MCP_OAUTH_CANONICAL_CREDENTIALS_KEY: &str = "authorization_credentials";
pub const MCP_OAUTH_LEGACY_CLIENT_KEY: &str = "client_information";
pub const MCP_OAUTH_LEGACY_TOKENS_KEY: &str = "tokens";
pub const MCP_OAUTH_CREDENTIALS_VERSION: i64 = 2;
pub const MCP_OAUTH_SUPPORTED_CREDENTIAL_VERSIONS: [i64; 2] = [1, MCP_OAUTH_CREDENTIALS_VERSION];

/// The SDK's `OAuthTokens` (`access_token`, `token_type`, optional `refresh_token`,
/// `expires_in`, `scope`, ...).
pub type OAuthTokens = Map<String, Value>;
/// The SDK's `OAuthClientInformationMixed` (`client_id`, optional `client_secret`, ...).
pub type OAuthClientInformationMixed = Map<String, Value>;

/// The string field `key` of a token or client record.
pub fn oauth_str<'a>(record: &'a Map<String, Value>, key: &str) -> Option<&'a str> {
    record.get(key).and_then(Value::as_str)
}

/// The part of `SharedZCodeCredentialStore` the MCP OAuth files use.
pub trait McpOAuthCredentialStore: Send + Sync {
    /// `filePath`.
    fn file_path(&self) -> String;
    fn load(&self, key: &str) -> Result<Option<String>, McpOAuthError>;
    fn load_many(&self, keys: &[String])
    -> Result<BTreeMap<String, Option<String>>, McpOAuthError>;
    /// Writes every entry in one cross-process read-modify-write section (entries in order).
    fn save_many(&self, entries: &[(String, String)]) -> Result<(), McpOAuthError>;
    fn delete(&self, key: &str) -> Result<(), McpOAuthError>;
    /// Deletes `keys_to_delete` only while `guard_key` still holds `expected_guard_value`.
    fn delete_many_if_value(
        &self,
        guard_key: &str,
        expected_guard_value: &str,
        keys_to_delete: &[String],
    ) -> Result<bool, McpOAuthError>;
    /// `deleteIfValues`: deletes each key that still holds its expected value; answers per key.
    fn delete_if_values(
        &self,
        expected_values: &[(String, String)],
    ) -> Result<BTreeMap<String, bool>, McpOAuthError>;
}

/// The canonical credential pair.
///
/// `generation`, `obtained_at`, `expires_at` and `issuer` are optional added fields that do not
/// bump the version: an optional field is backward compatible (old readers ignore unknown
/// fields), while a new version would make CLIs and desktops not yet upgraded ignore the whole
/// record, fall back to the legacy mirrors and lose the pair guarantee.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct McpOAuthCanonicalCredentials {
    pub client_information: OAuthClientInformationMixed,
    /// The absolute expiry (epoch ms) derived from `expires_in` and `obtained_at`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub expires_at: Option<f64>,
    /// A random id unique to each publication.
    ///
    /// `published_by` cannot serve: it is the transaction id derived from the OAuth state,
    /// unchanged by several refreshes of one transaction, so it cannot let a follower see a
    /// new generation or guard an invalidating CAS. A random id also removes ABA.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub generation: Option<String>,
    /// The issuer of the authorization server. Kept only; not part of the credential key.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub issuer: Option<String>,
    /// When the token was obtained (epoch ms). `OAuthTokens` has only `expires_in`; without
    /// this the real expiry cannot be computed across processes.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub obtained_at: Option<f64>,
    pub published_by: String,
    pub tokens: OAuthTokens,
    pub version: i64,
}

/// A loaded canonical pair.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CanonicalCredentialSnapshot {
    pub client_information: OAuthClientInformationMixed,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub expires_at: Option<f64>,
    pub generation: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub issuer: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub obtained_at: Option<f64>,
    /// The raw JSON, for compare-and-delete.
    pub raw: String,
    pub tokens: OAuthTokens,
}

pub fn mcp_oauth_credential_key(key_prefix: &str, name: &str) -> String {
    format!("{key_prefix}:{name}")
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

/// 16 random bytes in hex.
pub fn create_credential_generation() -> String {
    let mut bytes = [0u8; 16];
    // The system random source failing is not recoverable; the generation then still differs
    // per call through the time-based fallback below.
    if ring::rand::SecureRandom::fill(&ring::rand::SystemRandom::new(), &mut bytes).is_err() {
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or_default();
        bytes = nanos.to_le_bytes();
    }
    hex(&bytes)
}

/// The migration baseline: an old record has no `generation`; a stable hash of the canonical
/// raw content stands in. A content change is a generation change, enough for a follower.
pub fn resolve_credential_generation(generation: Option<&str>, raw: &str) -> String {
    if let Some(generation) = generation.filter(|g| !g.is_empty()) {
        return generation.to_string();
    }
    let digest = digest::digest(&digest::SHA256, raw.as_bytes());
    format!("legacy-{}", &hex(digest.as_ref())[..32])
}

/// `isRecord`: an object that is not an array.
pub fn is_record(value: &Value) -> bool {
    value.is_object()
}

pub fn is_canonical_credentials(value: &Value) -> bool {
    let Some(object) = value.as_object() else {
        return false;
    };
    let version_ok = object
        .get("version")
        .and_then(Value::as_f64)
        .is_some_and(|v| {
            MCP_OAUTH_SUPPORTED_CREDENTIAL_VERSIONS.contains(&(v as i64)) && v.fract() == 0.0
        });
    if !version_ok {
        return false;
    }
    if !object
        .get("published_by")
        .and_then(Value::as_str)
        .is_some_and(|p| !p.is_empty())
    {
        return false;
    }
    let (Some(client), Some(tokens)) = (
        object.get("client_information").and_then(Value::as_object),
        object.get("tokens").and_then(Value::as_object),
    ) else {
        return false;
    };
    client.get("client_id").is_some_and(Value::is_string)
        && tokens.get("access_token").is_some_and(Value::is_string)
        && tokens.get("token_type").is_some_and(Value::is_string)
}

/// Converts a value that passed [`is_canonical_credentials`].
fn to_canonical(value: &Value) -> Option<McpOAuthCanonicalCredentials> {
    if !is_canonical_credentials(value) {
        return None;
    }
    let object = value.as_object()?;
    let number = |key: &str| object.get(key).and_then(Value::as_f64);
    let string = |key: &str| object.get(key).and_then(Value::as_str).map(str::to_string);
    Some(McpOAuthCanonicalCredentials {
        client_information: object.get("client_information")?.as_object()?.clone(),
        expires_at: number("expires_at"),
        generation: string("generation"),
        issuer: string("issuer"),
        obtained_at: number("obtained_at"),
        published_by: string("published_by")?,
        tokens: object.get("tokens")?.as_object()?.clone(),
        version: object.get("version")?.as_f64()? as i64,
    })
}

fn parse_json(raw: Option<&str>) -> Option<Value> {
    let raw = raw.filter(|raw| !raw.is_empty())?;
    serde_json::from_str(raw).ok()
}

/// Reads the canonical pair only, without legacy derivation.
///
/// The phase 2 baseline generation and the phase 1 refresh need only the canonical record; the
/// interleaved legacy compatibility stays in the provider.
pub fn load_canonical_credentials(
    credential_store: &dyn McpOAuthCredentialStore,
    key_prefix: &str,
) -> Result<Option<CanonicalCredentialSnapshot>, McpOAuthError> {
    let key = mcp_oauth_credential_key(key_prefix, MCP_OAUTH_CANONICAL_CREDENTIALS_KEY);
    let Some(raw) = credential_store.load(&key)? else {
        return Ok(None);
    };
    let Some(parsed) = parse_json(Some(&raw)).as_ref().and_then(to_canonical) else {
        return Ok(None);
    };
    Ok(Some(CanonicalCredentialSnapshot {
        generation: resolve_credential_generation(parsed.generation.as_deref(), &raw),
        client_information: parsed.client_information,
        expires_at: parsed.expires_at,
        issuer: parsed.issuer,
        obtained_at: parsed.obtained_at,
        raw,
        tokens: parsed.tokens,
    }))
}

/// The input of [`publish_canonical_credentials`].
#[derive(Debug, Clone)]
pub struct PublishCanonicalCredentialsInput {
    pub client_information: OAuthClientInformationMixed,
    pub issuer: Option<String>,
    /// Absent: now.
    pub obtained_at: Option<f64>,
    pub published_by: String,
    pub tokens: OAuthTokens,
}

/// What [`publish_canonical_credentials`] wrote.
#[derive(Debug, Clone)]
pub struct PublishedCanonicalCredentials {
    pub canonical: McpOAuthCanonicalCredentials,
    pub generation: String,
    pub legacy_client_raw: String,
    pub legacy_tokens_raw: String,
    pub raw: String,
}

fn json_number(n: f64) -> Value {
    zc_json::number::canonical(n).map_or(Value::Null, Value::Number)
}

/// `JSON.stringify` of a canonical record, numbers in their JavaScript form.
fn stringify_canonical(canonical: &McpOAuthCanonicalCredentials) -> String {
    let mut object = Map::new();
    object.insert(
        "client_information".into(),
        Value::Object(canonical.client_information.clone()),
    );
    if let Some(expires_at) = canonical.expires_at {
        object.insert("expires_at".into(), json_number(expires_at));
    }
    if let Some(generation) = &canonical.generation {
        object.insert("generation".into(), Value::String(generation.clone()));
    }
    if let Some(issuer) = &canonical.issuer {
        object.insert("issuer".into(), Value::String(issuer.clone()));
    }
    if let Some(obtained_at) = canonical.obtained_at {
        object.insert("obtained_at".into(), json_number(obtained_at));
    }
    object.insert(
        "published_by".into(),
        Value::String(canonical.published_by.clone()),
    );
    object.insert("tokens".into(), Value::Object(canonical.tokens.clone()));
    object.insert("version".into(), Value::from(canonical.version));
    zc_json::stringify::to_string(&Value::Object(object))
}

fn now_ms() -> f64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as f64)
        .unwrap_or_default()
}

/// Publishes the canonical pair and the legacy mirrors atomically.
///
/// The client and the refresh token must come from one authorization, so the three keys are
/// written in one cross-process read-modify-write section of the shared store; separate writes
/// could leave the last client and token from different transactions. The legacy mirrors are
/// kept during the compatibility window so CLIs and desktops not yet upgraded can still read.
pub fn publish_canonical_credentials(
    credential_store: &dyn McpOAuthCredentialStore,
    key_prefix: &str,
    input: PublishCanonicalCredentialsInput,
) -> Result<PublishedCanonicalCredentials, McpOAuthError> {
    let obtained_at = input.obtained_at.unwrap_or_else(now_ms);
    let expires_at = input
        .tokens
        .get("expires_in")
        .and_then(Value::as_f64)
        .filter(|n| n.is_finite())
        .map(|expires_in| obtained_at + expires_in * 1000.0);
    let generation = create_credential_generation();
    let canonical = McpOAuthCanonicalCredentials {
        client_information: input.client_information.clone(),
        expires_at,
        generation: Some(generation.clone()),
        issuer: input.issuer,
        obtained_at: Some(obtained_at),
        published_by: input.published_by,
        tokens: input.tokens.clone(),
        version: MCP_OAUTH_CREDENTIALS_VERSION,
    };
    let raw = stringify_canonical(&canonical);
    let legacy_client_raw = zc_json::stringify::to_string(&Value::Object(input.client_information));
    let legacy_tokens_raw = zc_json::stringify::to_string(&Value::Object(input.tokens));
    credential_store.save_many(&[
        (
            mcp_oauth_credential_key(key_prefix, MCP_OAUTH_CANONICAL_CREDENTIALS_KEY),
            raw.clone(),
        ),
        (
            mcp_oauth_credential_key(key_prefix, MCP_OAUTH_LEGACY_CLIENT_KEY),
            legacy_client_raw.clone(),
        ),
        (
            mcp_oauth_credential_key(key_prefix, MCP_OAUTH_LEGACY_TOKENS_KEY),
            legacy_tokens_raw.clone(),
        ),
    ])?;
    Ok(PublishedCanonicalCredentials {
        canonical,
        generation,
        legacy_client_raw,
        legacy_tokens_raw,
        raw,
    })
}

/// The safety margin of the access token expiry check.
pub const MCP_OAUTH_EXPIRY_SKEW_MS: f64 = 30_000.0;

/// Whether the token must be refreshed before it goes into a request header.
///
/// Without `expires_at` (an old record, or a server that sent no `expires_in`) it always counts
/// as near expiry: `OAuthTokens` carries no time obtained, the real expiry cannot be computed,
/// and one refresh attempt under the lock beats sending a token that may have expired.
pub fn is_canonical_token_near_expiry(expires_at: Option<f64>, now: f64, skew_ms: f64) -> bool {
    match expires_at {
        None => true,
        Some(expires_at) => now >= expires_at - skew_ms,
    }
}

/// [`is_canonical_token_near_expiry`] with the current time and the default skew.
pub fn is_canonical_token_near_expiry_now(expires_at: Option<f64>) -> bool {
    is_canonical_token_near_expiry(expires_at, now_ms(), MCP_OAUTH_EXPIRY_SKEW_MS)
}

/// What a conditional invalidation removes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CanonicalInvalidationScope {
    Tokens,
    All,
}

/// Invalidates on a canonical snapshot.
///
/// Deletes only while the canonical value still equals `expected_raw`, so when another
/// transaction already published a new pair this invalidation is dropped whole and never
/// deletes the winner. `Tokens` keeps the legacy client as the seed of a new authorization;
/// `All` serves `invalid_client`, where client and token are dropped as a pair.
pub fn invalidate_canonical_credentials(
    credential_store: &dyn McpOAuthCredentialStore,
    key_prefix: &str,
    expected_raw: &str,
    scope: CanonicalInvalidationScope,
) -> Result<bool, McpOAuthError> {
    let canonical_key = mcp_oauth_credential_key(key_prefix, MCP_OAUTH_CANONICAL_CREDENTIALS_KEY);
    let mut keys_to_delete = vec![
        canonical_key.clone(),
        mcp_oauth_credential_key(key_prefix, MCP_OAUTH_LEGACY_TOKENS_KEY),
    ];
    if scope == CanonicalInvalidationScope::All {
        keys_to_delete.push(mcp_oauth_credential_key(
            key_prefix,
            MCP_OAUTH_LEGACY_CLIENT_KEY,
        ));
    }
    credential_store.delete_many_if_value(&canonical_key, expected_raw, &keys_to_delete)
}

/// Where a pair came from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum CredentialPairSource {
    Canonical,
    Legacy,
}

/// A usable pair derived from the canonical record and the legacy mirrors.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CredentialPairSnapshot {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub client_information: Option<OAuthClientInformationMixed>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub expires_at: Option<f64>,
    /// The canonical generation when canonical is usable; derived from the content with legacy
    /// only, still enough to observe a new generation.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub generation: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub issuer: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub obtained_at: Option<f64>,
    /// The canonical raw JSON; `None` with legacy only (no canonical CAS possible).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub raw: Option<String>,
    pub source: CredentialPairSource,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tokens: Option<OAuthTokens>,
}

impl CredentialPairSnapshot {
    fn legacy(client: Option<OAuthClientInformationMixed>, tokens: Option<OAuthTokens>) -> Self {
        CredentialPairSnapshot {
            client_information: client,
            expires_at: None,
            generation: None,
            issuer: None,
            obtained_at: None,
            raw: None,
            source: CredentialPairSource::Legacy,
            tokens,
        }
    }
}

/// Reads the canonical record and the legacy mirrors and derives one usable pair.
pub fn load_credential_pair(
    credential_store: &dyn McpOAuthCredentialStore,
    key_prefix: &str,
) -> Result<Option<CredentialPairSnapshot>, McpOAuthError> {
    let canonical_key = mcp_oauth_credential_key(key_prefix, MCP_OAUTH_CANONICAL_CREDENTIALS_KEY);
    let legacy_client_key = mcp_oauth_credential_key(key_prefix, MCP_OAUTH_LEGACY_CLIENT_KEY);
    let legacy_tokens_key = mcp_oauth_credential_key(key_prefix, MCP_OAUTH_LEGACY_TOKENS_KEY);
    let values = credential_store.load_many(&[
        canonical_key.clone(),
        legacy_client_key.clone(),
        legacy_tokens_key.clone(),
    ])?;
    let get = |key: &str| values.get(key).cloned().flatten();
    Ok(derive_credential_pair(
        get(&canonical_key).as_deref(),
        get(&legacy_client_key).as_deref(),
        get(&legacy_tokens_key).as_deref(),
    ))
}

/// The pair derivation of the compatibility window (pure, no I/O).
///
/// A pure function so that callers that already hold the raw snapshot (the provider needs the
/// raw values for compare-and-delete) reuse the same rules instead of reading the credential
/// file again; two copies of these interleaved branches would drift.
///
/// Background: in the window the CLI and the desktop may be different versions; old processes
/// write only the legacy keys, new ones the canonical record plus the mirrors. This decides
/// whether, in the old format without a generation, a legacy change provably belongs to the
/// same authorization.
pub fn derive_credential_pair(
    canonical_raw: Option<&str>,
    legacy_client_raw: Option<&str>,
    legacy_tokens_raw: Option<&str>,
) -> Option<CredentialPairSnapshot> {
    let canonical = parse_json(canonical_raw).as_ref().and_then(to_canonical);
    // A legacy mirror that parses to a non-object is kept as the original keeps any parse
    // result; only objects are usable as records here.
    let legacy_client = parse_json(legacy_client_raw).and_then(|v| v.as_object().cloned());
    let legacy_tokens = parse_json(legacy_tokens_raw).and_then(|v| v.as_object().cloned());

    if let (Some(canonical), Some(raw)) = (canonical, canonical_raw.filter(|r| !r.is_empty())) {
        let canonical_snapshot = CredentialPairSnapshot {
            client_information: Some(canonical.client_information.clone()),
            expires_at: canonical.expires_at,
            generation: Some(resolve_credential_generation(
                canonical.generation.as_deref(),
                raw,
            )),
            issuer: canonical.issuer.clone(),
            obtained_at: canonical.obtained_at,
            raw: Some(raw.to_string()),
            source: CredentialPairSource::Canonical,
            tokens: Some(canonical.tokens.clone()),
        };
        if canonical.version == 1 {
            let can_adopt_legacy_tokens = legacy_tokens.is_some()
                && legacy_client
                    .as_ref()
                    .is_none_or(|client| *client == canonical.client_information);
            if can_adopt_legacy_tokens {
                return Some(CredentialPairSnapshot::legacy(
                    Some(legacy_client.unwrap_or(canonical.client_information)),
                    legacy_tokens,
                ));
            }
            // A v1 publication deletes the legacy mirrors, so no mirror is the normal steady
            // state; the v2 mirror invalidation rule would drop a canonical token that is
            // still valid and force every upgraded user to authorize again.
            return Some(canonical_snapshot);
        }
        let Some(legacy_tokens) = legacy_tokens else {
            // After an old provider invalidated the tokens they stay invalid; the old token is
            // never revived from canonical.
            return Some(CredentialPairSnapshot::legacy(legacy_client, None));
        };
        if legacy_tokens == canonical.tokens {
            return Some(if legacy_client.is_some() {
                canonical_snapshot
            } else {
                CredentialPairSnapshot::legacy(None, Some(legacy_tokens))
            });
        }
        if legacy_client
            .as_ref()
            .is_some_and(|client| *client == canonical.client_information)
        {
            // With the client unchanged the legacy token is provably an old provider's refresh
            // of the same identity.
            return Some(CredentialPairSnapshot::legacy(
                legacy_client,
                Some(legacy_tokens),
            ));
        }
        // Client and token both changed and no generation: no proof they come from one
        // transaction. Keep the client for a new authorization; never splice credentials.
        return Some(CredentialPairSnapshot::legacy(legacy_client, None));
    }

    if legacy_client.is_none() && legacy_tokens.is_none() {
        return None;
    }
    Some(CredentialPairSnapshot::legacy(legacy_client, legacy_tokens))
}

/// An in-memory store for the tests of this directory.
#[cfg(test)]
pub(crate) mod memory_store {
    use std::collections::BTreeMap;
    use std::sync::Mutex;

    use super::McpOAuthCredentialStore;
    use crate::mcp::oauth_errors::McpOAuthError;

    /// Entries in insertion order, as a JavaScript `Map`.
    #[derive(Default)]
    pub(crate) struct MemoryStore {
        pub(crate) data: Mutex<Vec<(String, String)>>,
    }

    impl MemoryStore {
        pub(crate) fn keys(&self) -> Vec<String> {
            self.lock().iter().map(|(k, _)| k.clone()).collect()
        }

        pub(crate) fn set(&self, key: &str, value: &str) {
            let mut data = self.lock();
            match data.iter_mut().find(|(k, _)| k == key) {
                Some(entry) => entry.1 = value.to_string(),
                None => data.push((key.to_string(), value.to_string())),
            }
        }

        pub(crate) fn get(&self, key: &str) -> Option<String> {
            self.lock()
                .iter()
                .find(|(k, _)| k == key)
                .map(|(_, v)| v.clone())
        }

        fn lock(&self) -> std::sync::MutexGuard<'_, Vec<(String, String)>> {
            self.data.lock().unwrap_or_else(|p| p.into_inner())
        }
    }

    impl McpOAuthCredentialStore for MemoryStore {
        fn file_path(&self) -> String {
            "mem".into()
        }
        fn load(&self, key: &str) -> Result<Option<String>, McpOAuthError> {
            Ok(self.get(key))
        }
        fn load_many(
            &self,
            keys: &[String],
        ) -> Result<BTreeMap<String, Option<String>>, McpOAuthError> {
            Ok(keys.iter().map(|k| (k.clone(), self.get(k))).collect())
        }
        fn save_many(&self, entries: &[(String, String)]) -> Result<(), McpOAuthError> {
            for (k, v) in entries {
                self.set(k, v);
            }
            Ok(())
        }
        fn delete(&self, key: &str) -> Result<(), McpOAuthError> {
            self.lock().retain(|(k, _)| k != key);
            Ok(())
        }
        fn delete_many_if_value(
            &self,
            guard_key: &str,
            expected_guard_value: &str,
            keys_to_delete: &[String],
        ) -> Result<bool, McpOAuthError> {
            if self.get(guard_key).as_deref() != Some(expected_guard_value) {
                return Ok(false);
            }
            self.lock().retain(|(k, _)| !keys_to_delete.contains(k));
            Ok(true)
        }
        fn delete_if_values(
            &self,
            expected_values: &[(String, String)],
        ) -> Result<BTreeMap<String, bool>, McpOAuthError> {
            let mut out = BTreeMap::new();
            for (key, expected) in expected_values {
                let matches = self.get(key).as_deref() == Some(expected.as_str());
                if matches {
                    self.lock().retain(|(k, _)| k != key);
                }
                out.insert(key.clone(), matches);
            }
            Ok(out)
        }
    }
}

#[cfg(test)]
pub(crate) mod probe_rows {
    const PROBE: &str = include_str!("../../../../lanes/t22/credentials_probe.out");

    /// The JSON of the row `<kind>\t<name>\t<json>`.
    pub(crate) fn row(kind: &str, name: &str) -> serde_json::Value {
        let prefix = format!("{kind}\t{name}\t");
        let line = PROBE
            .lines()
            .find(|line| line.starts_with(&prefix))
            .unwrap_or_else(|| panic!("probe row {prefix:?} exists"));
        serde_json::from_str(&line[prefix.len()..]).expect("probe rows are JSON")
    }
}

#[cfg(test)]
mod tests {
    use super::memory_store::MemoryStore;
    use super::probe_rows::row;
    use super::*;

    fn obj(v: Value) -> Map<String, Value> {
        v.as_object().cloned().expect("an object")
    }

    fn to_json(v: &impl Serialize) -> Value {
        let mut value = serde_json::to_value(v).expect("plain data serializes");
        normalize(&mut value);
        value
    }

    /// Integer-valued floats in their integer form (the probe prints JavaScript numbers).
    fn normalize(value: &mut Value) {
        match value {
            Value::Number(n) => {
                if let Some(f) = n.as_f64()
                    && let Some(c) = zc_json::number::canonical(f)
                {
                    *n = c;
                }
            }
            Value::Array(items) => items.iter_mut().for_each(normalize),
            Value::Object(map) => map.values_mut().for_each(normalize),
            _ => {}
        }
    }

    #[test]
    fn derive_matches_probe() {
        let client =
            serde_json::json!({"client_id": "cid", "redirect_uris": ["http://127.0.0.1/cb"]});
        let client2 = serde_json::json!({"client_id": "cid2"});
        let tokens = serde_json::json!({"access_token": "at1", "token_type": "Bearer", "refresh_token": "rt1", "expires_in": 3600});
        let tokens2 = serde_json::json!({"access_token": "at2", "token_type": "Bearer"});
        let s = |v: &Value| zc_json::stringify::to_string(v);
        let v2 = |extra: &[(&str, Value)]| {
            let mut m = obj(
                serde_json::json!({"client_information": client, "generation": "g1", "obtained_at": 1000, "expires_at": 3601000, "published_by": "p", "tokens": tokens, "version": 2}),
            );
            for (k, v) in extra {
                if v.is_null() {
                    m.shift_remove(*k);
                } else {
                    m.insert(k.to_string(), v.clone());
                }
            }
            s(&Value::Object(m))
        };
        let v1 = s(
            &serde_json::json!({"client_information": client, "published_by": "p", "tokens": tokens, "version": 1}),
        );
        let reordered_client =
            s(&serde_json::json!({"redirect_uris": ["http://127.0.0.1/cb"], "client_id": "cid"}));
        let reordered_tokens = s(
            &serde_json::json!({"token_type": "Bearer", "access_token": "at1", "expires_in": 3600, "refresh_token": "rt1"}),
        );
        let (c, c2, t, t2) = (s(&client), s(&client2), s(&tokens), s(&tokens2));
        let no_gen = v2(&[
            ("generation", Value::Null),
            ("issuer", "https://127.0.0.1/".into()),
        ]);
        type Case = (&'static str, Option<String>, Option<String>, Option<String>);
        let cases: Vec<Case> = vec![
            ("nothing", None, None, None),
            ("legacy only both", None, Some(c.clone()), Some(t.clone())),
            ("legacy client only", None, Some(c.clone()), None),
            ("legacy tokens only", None, None, Some(t.clone())),
            ("bad json", Some("{".into()), Some("{x".into()), None),
            (
                "v2 mirrors equal",
                Some(v2(&[])),
                Some(c.clone()),
                Some(t.clone()),
            ),
            (
                "v2 mirrors equal reordered",
                Some(v2(&[])),
                Some(reordered_client),
                Some(reordered_tokens),
            ),
            ("v2 no legacy tokens", Some(v2(&[])), Some(c.clone()), None),
            (
                "v2 tokens equal no client",
                Some(v2(&[])),
                None,
                Some(t.clone()),
            ),
            (
                "v2 tokens differ same client",
                Some(v2(&[])),
                Some(c.clone()),
                Some(t2.clone()),
            ),
            (
                "v2 both differ",
                Some(v2(&[])),
                Some(c2.clone()),
                Some(t2.clone()),
            ),
            ("v1 alone", Some(v1.clone()), None, None),
            ("v1 legacy tokens", Some(v1.clone()), None, Some(t2.clone())),
            (
                "v1 legacy tokens other client",
                Some(v1.clone()),
                Some(c2.clone()),
                Some(t2.clone()),
            ),
            (
                "v2 no generation",
                Some(no_gen),
                Some(c.clone()),
                Some(t.clone()),
            ),
            ("v3 unknown", Some(v2(&[("version", 3.into())])), None, None),
            (
                "v2 empty publisher",
                Some(v2(&[("published_by", "".into())])),
                Some(c.clone()),
                None,
            ),
        ];
        for (name, canonical, client, tokens) in &cases {
            let got =
                derive_credential_pair(canonical.as_deref(), client.as_deref(), tokens.as_deref());
            assert_eq!(to_json(&got), row("derive", name), "{name}");
        }
        assert_eq!(
            Value::from(resolve_credential_generation(None, "abc")),
            row("generation", "legacy hash")
        );
        assert_eq!(
            Value::from(resolve_credential_generation(Some(""), "{}")),
            row("generation", "empty string")
        );
        assert_eq!(
            Value::from(is_canonical_token_near_expiry(
                None,
                0.0,
                MCP_OAUTH_EXPIRY_SKEW_MS
            )),
            row("nearExpiry", "none")
        );
        assert_eq!(
            Value::from(is_canonical_token_near_expiry(
                Some(100_000.0),
                69_999.0,
                MCP_OAUTH_EXPIRY_SKEW_MS
            )),
            row("nearExpiry", "before skew")
        );
        assert_eq!(
            Value::from(is_canonical_token_near_expiry(
                Some(100_000.0),
                70_000.0,
                MCP_OAUTH_EXPIRY_SKEW_MS
            )),
            row("nearExpiry", "at skew")
        );
        let canon_rows = [
            "null",
            "[]",
            r#"{"version":2}"#,
            r#"{"version":2,"published_by":"p","client_information":{"client_id":1},"tokens":{"access_token":"at1","token_type":"Bearer","refresh_token":"rt1","expires_in":3600}}"#,
        ];
        for input in canon_rows {
            let value: Value = serde_json::from_str(input).expect("JSON");
            assert_eq!(
                Value::from(is_canonical_credentials(&value)),
                row("isCanonical", input)
            );
        }
        let full: Value = serde_json::from_str(&v2(&[])).expect("JSON");
        assert_eq!(
            Value::from(is_canonical_credentials(&full)),
            row("isCanonical", &v2(&[]))
        );
    }

    #[test]
    fn publish_load_invalidate_match_probe() {
        let store = MemoryStore::default();
        let client =
            obj(serde_json::json!({"client_id": "cid", "redirect_uris": ["http://127.0.0.1/cb"]}));
        let mut tokens = obj(
            serde_json::json!({"access_token": "at1", "token_type": "Bearer", "refresh_token": "rt1"}),
        );
        tokens.insert("expires_in".into(), serde_json::json!(1.5));
        let published = publish_canonical_credentials(
            &store,
            "mcp:s",
            PublishCanonicalCredentialsInput {
                client_information: client,
                issuer: Some("https://127.0.0.1".into()),
                obtained_at: Some(5000.0),
                published_by: "tx".into(),
                tokens,
            },
        )
        .expect("memory store");
        let generation = published.generation.clone();
        let mask = |s: &str| s.replace(&generation, "GEN");
        assert_eq!(to_json(&store.keys()), row("publish", "keys"));
        assert_eq!(Value::from(mask(&published.raw)), row("publish", "raw"));
        assert_eq!(
            to_json(&[&published.legacy_client_raw, &published.legacy_tokens_raw]),
            row("publish", "legacy")
        );
        assert_eq!(Value::from(generation.len()), row("publish", "gen length"));
        let mut snapshot = load_canonical_credentials(&store, "mcp:s")
            .expect("load")
            .expect("canonical");
        snapshot.generation = mask(&snapshot.generation);
        snapshot.raw = mask(&snapshot.raw);
        assert_eq!(to_json(&snapshot), row("load", "canonical"));
        let pair = load_credential_pair(&store, "mcp:s")
            .expect("load")
            .expect("pair");
        assert_eq!(to_json(&pair.source), row("load", "pair source"));
        let wrong = invalidate_canonical_credentials(
            &store,
            "mcp:s",
            "x",
            CanonicalInvalidationScope::Tokens,
        );
        assert_eq!(
            Value::from(wrong.expect("memory")),
            row("invalidate", "wrong raw")
        );
        let done = invalidate_canonical_credentials(
            &store,
            "mcp:s",
            &published.raw,
            CanonicalInvalidationScope::Tokens,
        );
        assert_eq!(
            Value::from(done.expect("memory")),
            row("invalidate", "tokens")
        );
        assert_eq!(to_json(&store.keys()), row("invalidate", "keys left"));
        let second = publish_canonical_credentials(
            &store,
            "mcp:s",
            PublishCanonicalCredentialsInput {
                client_information: obj(serde_json::json!({"client_id": "cid2"})),
                issuer: None,
                obtained_at: Some(7000.0),
                published_by: "tx2".into(),
                tokens: obj(serde_json::json!({"access_token": "at2", "token_type": "Bearer"})),
            },
        )
        .expect("memory store");
        assert_eq!(
            Value::from(second.raw.replace(&second.generation, "GEN")),
            row("publish", "no expires raw")
        );
        let all = invalidate_canonical_credentials(
            &store,
            "mcp:s",
            &second.raw,
            CanonicalInvalidationScope::All,
        );
        assert_eq!(Value::from(all.expect("memory")), row("invalidate", "all"));
        assert_eq!(to_json(&store.keys()), row("invalidate", "all keys left"));
    }
}
