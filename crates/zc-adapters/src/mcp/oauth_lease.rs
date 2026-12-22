//! Port of `apps/zcode-cli/packages/adapters/src/mcp/oauth-lease.ts` (175 lines): the
//! cross-process lease of an interactive MCP OAuth authorization and its pending record.
//!
//! Differences:
//! - `acquireFileLock` is `zc_libs::fsx::FileLock::acquire_with` (the same protocol the shared
//!   `acquire_file_lock` wraps), used directly so that a timeout stays a typed
//!   `FsxError::LockTimeout` (the original compares the error code
//!   `ZCODE_FILE_LOCK_TIMEOUT`). Waiting takes a cancel token.
//! - The store is [`McpOAuthCredentialStore`] (see `oauth_credentials.rs`); `deleteIfValue` is
//!   its `delete_many_if_value` with the guarded key as the only key.

use std::path::Path;

use serde_json::{Map, Value};
use zc_libs::fsx::{FileLock, FileLockOptions, FsxError};
use zc_rt::CancelToken;

use super::oauth_credentials::{
    McpOAuthCredentialStore, create_credential_generation, mcp_oauth_credential_key,
};
use super::oauth_errors::McpOAuthError;

pub const MCP_OAUTH_PENDING_AUTHORIZATION_KEY: &str = "pending_authorization";

/// The contention budget of the authorization lease.
///
/// Not 0: on contention the lock checks `elapsed >= maxWaitMs` before it tries to reclaim an
/// abandoned lock. A zero wait times out at once and never runs the owner-dead check; after
/// the holder crashed, authorization would be unusable for good. A short budget guarantees at
/// least one owner-dead reclaim before failing and keeps the follower's extra delay
/// unnoticeable in a human authorization flow.
const AUTHORIZATION_LEASE_MAX_WAIT_MS: u64 = 250;
const AUTHORIZATION_LEASE_RETRY_DELAYS_MS: [u64; 1] = [25];
const AUTHORIZATION_LEASE_OWNERLESS_GRACE_MS: u64 = 100;

/// A held authorization lease.
#[derive(Debug)]
pub struct McpOAuthAuthorizationLease {
    pub attempt_id: String,
    lock: FileLock,
}

impl McpOAuthAuthorizationLease {
    pub fn release(self) {
        self.lock.release();
    }
}

/// The lease file path.
///
/// The basename holds only the hash and hyphens: the key prefix looks like
/// `mcp:oauth:<hash>`, and a colon is illegal in Windows file names.
pub fn resolve_authorization_lease_path(credentials_file_path: &str, key_prefix: &str) -> String {
    sibling_path(
        credentials_file_path,
        &format!("{}.authz", sanitize_key_prefix(key_prefix)),
    )
}

/// `join(dirname(file), name)`.
pub(crate) fn sibling_path(file_path: &str, name: &str) -> String {
    let dir = Path::new(file_path)
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    dir.join(name).to_string_lossy().into_owned()
}

pub fn sanitize_key_prefix(key_prefix: &str) -> String {
    // The JavaScript regex replaces per UTF-16 unit: a character outside the BMP gives two.
    key_prefix
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '-' {
                c.to_string()
            } else {
                "-".repeat(c.len_utf16())
            }
        })
        .collect()
}

/// Tries to become the authorization leader. `None` when another holds it (the caller turns
/// follower); never waits beyond the short budget.
///
/// Contention inside one process is excluded by the same `mkdir`: the second caller gets
/// EEXIST, reads an owner pid that is this live process and does not reclaim, so it correctly
/// becomes a follower. No in-process registry is needed.
pub fn try_acquire_authorization_lease(
    credentials_file_path: &str,
    key_prefix: &str,
    cancel: &CancelToken,
) -> Result<Option<McpOAuthAuthorizationLease>, McpOAuthError> {
    let lease_path = resolve_authorization_lease_path(credentials_file_path, key_prefix);
    let options = FileLockOptions {
        retry_delays_ms: AUTHORIZATION_LEASE_RETRY_DELAYS_MS.to_vec(),
        ownerless_grace_ms: AUTHORIZATION_LEASE_OWNERLESS_GRACE_MS,
        max_wait_ms: AUTHORIZATION_LEASE_MAX_WAIT_MS,
    };
    match FileLock::acquire_with(Path::new(&lease_path), cancel, &options) {
        Ok(lock) => Ok(Some(McpOAuthAuthorizationLease {
            attempt_id: create_credential_generation(),
            lock,
        })),
        Err(FsxError::LockTimeout { .. }) => Ok(None),
        Err(FsxError::Cancelled(reason)) => Err(McpOAuthError::Cancelled(reason)),
        // EACCES/EPERM and the like mean the credential directory is not writable; interactive
        // authorization cannot succeed anyway, so this is reported, never silently degraded.
        Err(other) => Err(McpOAuthError::other(other.to_string())),
    }
}

/// A published pending authorization.
#[derive(Debug, Clone, PartialEq)]
pub struct PendingAuthorizationRecord {
    pub attempt_id: String,
    pub authorization_url: String,
    pub baseline_generation: Option<String>,
    pub expires_at: f64,
    pub state: String,
}

fn pending_key(key_prefix: &str) -> String {
    mcp_oauth_credential_key(key_prefix, MCP_OAUTH_PENDING_AUTHORIZATION_KEY)
}

pub fn publish_pending_authorization(
    credential_store: &dyn McpOAuthCredentialStore,
    key_prefix: &str,
    record: &PendingAuthorizationRecord,
) -> Result<(), McpOAuthError> {
    let mut stored = Map::new();
    stored.insert("attempt_id".into(), record.attempt_id.clone().into());
    stored.insert(
        "authorization_url".into(),
        record.authorization_url.clone().into(),
    );
    if let Some(baseline) = &record.baseline_generation {
        stored.insert("baseline_generation".into(), baseline.clone().into());
    }
    stored.insert(
        "expires_at".into(),
        zc_json::number::canonical(record.expires_at).map_or(Value::Null, Value::Number),
    );
    stored.insert("state".into(), record.state.clone().into());
    credential_store.save_many(&[(
        pending_key(key_prefix),
        zc_json::stringify::to_string(&Value::Object(stored)),
    )])
}

/// Reads the pending record; an expired one counts as absent (the TTL serves display only and
/// carries no lock ownership).
pub fn load_pending_authorization(
    credential_store: &dyn McpOAuthCredentialStore,
    key_prefix: &str,
    now: f64,
) -> Result<Option<PendingAuthorizationRecord>, McpOAuthError> {
    let Some(raw) = credential_store
        .load(&pending_key(key_prefix))?
        .filter(|raw| !raw.is_empty())
    else {
        return Ok(None);
    };
    let Ok(parsed) = serde_json::from_str::<Value>(&raw) else {
        return Ok(None);
    };
    let Some(object) = parsed.as_object() else {
        return Ok(None);
    };
    let string = |key: &str| object.get(key).and_then(Value::as_str).map(str::to_string);
    let (Some(attempt_id), Some(authorization_url), Some(state), Some(expires_at)) = (
        string("attempt_id"),
        string("authorization_url"),
        string("state"),
        object.get("expires_at").and_then(Value::as_f64),
    ) else {
        return Ok(None);
    };
    if expires_at <= now {
        return Ok(None);
    }
    Ok(Some(PendingAuthorizationRecord {
        attempt_id,
        authorization_url,
        baseline_generation: string("baseline_generation"),
        expires_at,
        state,
    }))
}

/// Deletes the pending record only when this attempt published it.
///
/// The delete is a CAS on the attempt: an unconditional delete in an old leader's `finally`
/// would wipe the record a new leader just published, and followers would lose the
/// authorization URL. The current value is read to check ownership, then compared and deleted
/// by its raw value.
pub fn delete_pending_authorization_if_owned(
    credential_store: &dyn McpOAuthCredentialStore,
    key_prefix: &str,
    attempt_id: &str,
) -> Result<bool, McpOAuthError> {
    let key = pending_key(key_prefix);
    let Some(raw) = credential_store.load(&key)?.filter(|raw| !raw.is_empty()) else {
        return Ok(false);
    };
    match serde_json::from_str::<Value>(&raw) {
        // A leftover that does not parse is removed only while it is still the current value.
        Err(_) => credential_store.delete_many_if_value(&key, &raw, std::slice::from_ref(&key)),
        Ok(parsed) => {
            let owned = parsed
                .as_object()
                .and_then(|o| o.get("attempt_id"))
                .and_then(Value::as_str)
                == Some(attempt_id);
            if !owned {
                return Ok(false);
            }
            credential_store.delete_many_if_value(&key, &raw, std::slice::from_ref(&key))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mcp::oauth_credentials::memory_store::MemoryStore;
    use crate::mcp::oauth_credentials::probe_rows::row;

    fn scratch(name: &str) -> std::path::PathBuf {
        let dir = std::env::current_exe()
            .expect("the test executable path")
            .with_file_name(format!("t22-lease-{name}-{}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("scratch directory");
        dir
    }

    #[test]
    fn paths_and_pending_match_probe() {
        assert_eq!(
            Value::from(resolve_authorization_lease_path(
                "/a/b/credentials.json",
                "mcp:oauth:ab_c"
            )),
            row("lease", "path")
        );
        assert_eq!(
            Value::from(sanitize_key_prefix("mcp:o.\u{e9}-x")),
            row("lease", "sanitize")
        );
        let store = MemoryStore::default();
        let record = PendingAuthorizationRecord {
            attempt_id: "a1".into(),
            authorization_url: "http://127.0.0.1/authorize?x=1".into(),
            baseline_generation: None,
            expires_at: 5000.0,
            state: "st".into(),
        };
        publish_pending_authorization(&store, "mcp:p", &record).expect("memory");
        assert_eq!(
            Value::from(store.get("mcp:p:pending_authorization").unwrap_or_default()),
            row("lease", "stored")
        );
        let loaded = load_pending_authorization(&store, "mcp:p", 4999.0).expect("memory");
        assert_eq!(loaded.is_some(), row("lease", "load fresh") != Value::Null);
        let expired = load_pending_authorization(&store, "mcp:p", 5000.0).expect("memory");
        assert_eq!(
            expired.is_none(),
            row("lease", "load expired") == Value::Null
        );
        let other = delete_pending_authorization_if_owned(&store, "mcp:p", "b2").expect("memory");
        assert_eq!(Value::from(other), row("lease", "delete other"));
        let mine = delete_pending_authorization_if_owned(&store, "mcp:p", "a1").expect("memory");
        assert_eq!(Value::from(mine), row("lease", "delete mine"));
        store.set("mcp:p:pending_authorization", "{bad");
        let bad = delete_pending_authorization_if_owned(&store, "mcp:p", "zz").expect("memory");
        assert_eq!(Value::from(bad), row("lease", "delete unparsable"));
    }

    #[test]
    fn second_acquirer_is_a_follower_until_release() {
        let dir = scratch("acquire");
        let file = dir.join("credentials.json").to_string_lossy().into_owned();
        let cancel = CancelToken::new();
        let first = try_acquire_authorization_lease(&file, "mcp:oauth:x", &cancel)
            .expect("writable")
            .expect("leader");
        assert_eq!(first.attempt_id.len(), 32);
        let second =
            try_acquire_authorization_lease(&file, "mcp:oauth:x", &cancel).expect("writable");
        assert!(second.is_none());
        first.release();
        let third = try_acquire_authorization_lease(&file, "mcp:oauth:x", &cancel)
            .expect("writable")
            .expect("leader again");
        third.release();
        std::fs::remove_dir_all(&dir).expect("scratch removed");
    }
}
