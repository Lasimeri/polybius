//! Port of `apps/zcode-cli/packages/adapters/src/mcp/oauth-shared.ts` (83 lines): the cached
//! OAuth discovery record of an MCP server.
//!
//! Differences:
//! - The SDK's `OAuthDiscoveryState` is a JSON object ([`OAuthDiscoveryState`]), stored as the
//!   original stores it.
//! - `Number(values[fetchedAtKey])` is JavaScript `Number`: an absent key (`null`) and an empty
//!   string are 0, surrounding whitespace is allowed (probed: such a record is fresh when `now`
//!   is under the TTL).

use serde_json::{Map, Value};

use super::oauth_credentials::{McpOAuthCredentialStore, mcp_oauth_credential_key};
use super::oauth_errors::McpOAuthError;

pub const MCP_OAUTH_DISCOVERY_STATE_KEY: &str = "discovery_state";
pub const MCP_OAUTH_DISCOVERY_FETCHED_AT_KEY: &str = "discovery_state_fetched_at";

/// The lifetime of cached discovery metadata. After it the server is discovered again, so old
/// AS metadata of a server that changed endpoints is not used for long.
pub const MCP_OAUTH_DISCOVERY_TTL_MS: f64 = 24.0 * 60.0 * 60.0 * 1000.0;

/// The SDK's `OAuthDiscoveryState` (`authorizationServerUrl`, `resourceMetadata`,
/// `authorizationServerMetadata`, ...).
pub type OAuthDiscoveryState = Map<String, Value>;

/// The context of an authorization URL handed to the user.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct McpOAuthAuthorizationContext {
    pub authorization_url: String,
    pub redirect_url: String,
    pub server_name: String,
}

/// The timestamp of a discovery record lives in its own key and does not wrap
/// `discovery_state`.
///
/// The value of `discovery_state` must stay a bare `OAuthDiscoveryState`: CLI and desktop
/// upgrade independently and share one credential file; a `{fetched_at, state}` wrapper would
/// give a reader not yet upgraded an object without `authorizationServerUrl` and silently lose
/// the discovery cache. An added optional key is the backward compatible way.
pub fn save_discovery_record(
    credential_store: &dyn McpOAuthCredentialStore,
    key_prefix: &str,
    state: &OAuthDiscoveryState,
    now: f64,
) -> Result<(), McpOAuthError> {
    credential_store.save_many(&[
        (
            mcp_oauth_credential_key(key_prefix, MCP_OAUTH_DISCOVERY_STATE_KEY),
            zc_json::stringify::to_string(&Value::Object(state.clone())),
        ),
        (
            mcp_oauth_credential_key(key_prefix, MCP_OAUTH_DISCOVERY_FETCHED_AT_KEY),
            zc_json::number::to_js_string(now),
        ),
    ])
}

/// The options of [`load_discovery_record`].
#[derive(Debug, Clone, Default)]
pub struct LoadDiscoveryRecordOptions {
    pub expected_issuer: Option<String>,
    /// Absent: now.
    pub now: Option<f64>,
    /// Absent: [`MCP_OAUTH_DISCOVERY_TTL_MS`].
    pub ttl_ms: Option<f64>,
}

/// Reads a discovery record that has not expired.
///
/// A record without a timestamp (written by an old version) or expired gives `None`, so the
/// caller discovers again; the next save adds the timestamp and heals it.
pub fn load_discovery_record(
    credential_store: &dyn McpOAuthCredentialStore,
    key_prefix: &str,
    options: &LoadDiscoveryRecordOptions,
) -> Result<Option<OAuthDiscoveryState>, McpOAuthError> {
    let now = options.now.unwrap_or_else(|| {
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_millis() as f64)
            .unwrap_or_default()
    });
    let ttl_ms = options.ttl_ms.unwrap_or(MCP_OAUTH_DISCOVERY_TTL_MS);
    let state_key = mcp_oauth_credential_key(key_prefix, MCP_OAUTH_DISCOVERY_STATE_KEY);
    let fetched_at_key = mcp_oauth_credential_key(key_prefix, MCP_OAUTH_DISCOVERY_FETCHED_AT_KEY);
    let values = credential_store.load_many(&[state_key.clone(), fetched_at_key.clone()])?;
    let Some(raw) = values
        .get(&state_key)
        .cloned()
        .flatten()
        .filter(|raw| !raw.is_empty())
    else {
        return Ok(None);
    };

    let fetched_at = match values.get(&fetched_at_key).cloned().flatten() {
        Some(text) => zc_json::number::parse_js_number(&text),
        None => 0.0,
    };
    if !fetched_at.is_finite() || now - fetched_at >= ttl_ms {
        return Ok(None);
    }

    let Ok(parsed) = serde_json::from_str::<Value>(&raw) else {
        return Ok(None);
    };
    let Some(state) = parsed.as_object() else {
        return Ok(None);
    };
    if !state
        .get("authorizationServerUrl")
        .is_some_and(Value::is_string)
    {
        return Ok(None);
    }
    if let Some(expected) = options.expected_issuer.as_deref().filter(|e| !e.is_empty())
        && !issuers_match(state, expected)
    {
        // The issuer of the canonical record differs from the cache: the authorization server
        // changed, and the cache is void.
        return Ok(None);
    }
    Ok(Some(state.clone()))
}

fn issuers_match(state: &OAuthDiscoveryState, expected_issuer: &str) -> bool {
    let metadata_issuer = state
        .get("authorizationServerMetadata")
        .and_then(|m| m.get("issuer"))
        .filter(|v| !v.is_null());
    let cached = match metadata_issuer {
        Some(issuer) => issuer.as_str(),
        None => state.get("authorizationServerUrl").and_then(Value::as_str),
    };
    let Some(cached) = cached.filter(|c| !c.is_empty()) else {
        return false;
    };
    normalize_issuer(cached) == normalize_issuer(expected_issuer)
}

fn normalize_issuer(value: &str) -> &str {
    value.strip_suffix('/').unwrap_or(value)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mcp::oauth_credentials::memory_store::MemoryStore;
    use crate::mcp::oauth_credentials::probe_rows::row;

    #[test]
    fn discovery_matches_probe() {
        let store = MemoryStore::default();
        let state: Value = serde_json::json!({"authorizationServerUrl": "https://127.0.0.1/as/", "authorizationServerMetadata": {"issuer": "https://127.0.0.1/as/"}});
        let state = state.as_object().cloned().expect("object");
        save_discovery_record(&store, "mcp:d", &state, 1000.0).expect("memory");
        let entries: Vec<(String, String)> = store
            .keys()
            .into_iter()
            .filter(|k| k.starts_with("mcp:d"))
            .map(|k| (k.clone(), store.get(&k).unwrap_or_default()))
            .collect();
        assert_eq!(
            serde_json::to_value(&entries).expect("json"),
            row("discovery", "keys")
        );
        let load = |now: f64, issuer: Option<&str>, ttl: Option<f64>, prefix: &str| {
            let got = load_discovery_record(
                &store,
                prefix,
                &LoadDiscoveryRecordOptions {
                    expected_issuer: issuer.map(str::to_string),
                    now: Some(now),
                    ttl_ms: ttl,
                },
            )
            .expect("memory");
            got.map_or(Value::Null, Value::Object)
        };
        assert_eq!(load(2000.0, None, None, "mcp:d"), row("discovery", "fresh"));
        assert_eq!(
            load(1000.0 + 86_400_000.0, None, None, "mcp:d"),
            row("discovery", "expired")
        );
        assert_eq!(
            load(1000.0 + 86_399_999.0, None, None, "mcp:d"),
            row("discovery", "just before")
        );
        assert_eq!(
            load(2000.0, Some("https://127.0.0.1/as"), None, "mcp:d"),
            row("discovery", "issuer match no slash")
        );
        assert_eq!(
            load(2000.0, Some("https://127.0.0.1/other"), None, "mcp:d"),
            row("discovery", "issuer mismatch")
        );
        assert_eq!(
            load(2000.0, None, Some(1000.0), "mcp:d"),
            row("discovery", "ttl")
        );
        store.set(
            "mcp:e:discovery_state",
            r#"{"authorizationServerUrl":"https://127.0.0.1/x"}"#,
        );
        assert_eq!(
            load(2000.0, None, None, "mcp:e"),
            row("discovery", "no timestamp")
        );
        store.set("mcp:e:discovery_state_fetched_at", " 1500 ");
        assert_eq!(
            load(2000.0, Some("https://127.0.0.1/x/"), None, "mcp:e"),
            row("discovery", "spaced timestamp")
        );
        store.set("mcp:e:discovery_state_fetched_at", "");
        assert_eq!(
            load(2000.0, None, None, "mcp:e"),
            row("discovery", "empty timestamp")
        );
        store.set("mcp:e:discovery_state", r#"{"authorizationServerUrl":5}"#);
        assert_eq!(
            load(2000.0, None, None, "mcp:e"),
            row("discovery", "bad url type")
        );
    }
}
