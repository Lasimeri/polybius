//! Port of `packages/shared/src/project-access-token.ts`: the in-memory cache of project access
//! tokens (PAT) of the account authentication owner.
//!
//! Differences from the TypeScript:
//! - `resolve` is blocking. The pending promise every concurrent caller shares is a slot with a
//!   condition variable: the first caller registers it, runs `issue` on its own thread and
//!   publishes the result; callers arriving meanwhile wait for that result. The identity checks
//!   of the TypeScript (`entries.get(key) !== current`) compare `Arc` pointers. Locks are never
//!   held while `issue` or the deferral callback runs.
//! - The issue function returns `Result<Value, ProjectAccessTokenFailure>`; its error cases are
//!   [`ProjectAccessTokenTransientError`] (an I/O adapter confirmed a transient failure) and any
//!   other error ([`ProjectAccessTokenFailure::Issue`]).
//! - `projectTokenSuccessCodeSchema` comes from `project_access_token_response` (another lane;
//!   coded against the name docs/PORTING.md section 3 predicts).

use std::collections::HashMap;
use std::fmt;
use std::sync::{Arc, Condvar, Mutex};

use serde::{Deserialize, Serialize};
use serde_json::Value;
use zc_schema::{Schema, discriminated_union, literal, number, object, preprocess, string};

use super::api_key_usage_scene::ApiKeyCreationUsageScene;
use super::errors::SharedError;
use super::project_access_token_response::project_token_success_code_schema;

const SECOND_MS: f64 = 1_000.0;
const REFRESH_LEAD_MS: f64 = 120.0 * SECOND_MS;
const REFRESH_JITTER_MS: f64 = 60.0 * SECOND_MS;
const REFRESH_RETRY_BACKOFF_MS: f64 = 5.0 * SECOND_MS;

fn response_schema() -> Schema {
    preprocess(
        |raw| {
            if let Some(object) = raw.as_object()
                && let Some(data) = object.get("data").and_then(Value::as_object)
                && !data.contains_key("enable")
            {
                let mut data = data.clone();
                data.insert("enable".to_owned(), Value::Bool(true));
                let mut object = object.clone();
                object.insert("data".to_owned(), Value::Object(data));
                return Value::Object(object);
            }
            raw.clone()
        },
        object([
            ("code", project_token_success_code_schema()),
            (
                "data",
                discriminated_union(
                    "enable",
                    vec![
                        object([("enable", literal(false))]),
                        object([
                            ("enable", literal(true)),
                            ("accessToken", string().trim().min(1)),
                            ("tokenType", literal("Bearer")),
                            ("expiresIn", number().finite().positive()),
                            ("expiresAt", number().finite().positive()),
                        ]),
                    ],
                ),
            ),
        ]),
    )
}

/// The family of a project access token scope.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ProjectAccessTokenFamily {
    /// `"bigmodel"`
    Bigmodel,
    /// `"zai"`
    Zai,
}

/// Everything a project access token is bound to.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProjectAccessTokenScope {
    /// The API origin.
    pub origin: String,
    /// The family.
    pub family: ProjectAccessTokenFamily,
    /// The account.
    pub account_id: String,
    /// The organization.
    pub organization_id: String,
    /// The project.
    pub project_id: String,
    /// The API key.
    pub api_key_id: String,
    /// The usage scene of the key.
    pub usage_scene: ApiKeyCreationUsageScene,
    /// The login lifecycle id; never the token text or a hash of a short-lived token.
    pub login_generation: String,
}

/// The result of resolving a token: explicitly disabled, or a token with its expiry.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(
    try_from = "ProjectAccessTokenResultWire",
    into = "ProjectAccessTokenResultWire"
)]
pub enum ProjectAccessTokenResult {
    /// `{ enabled: false }`
    Disabled,
    /// `{ enabled: true, token, expiresAt }`
    Enabled {
        /// The token.
        token: String,
        /// When it expires (ms since the epoch).
        expires_at: f64,
    },
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct ProjectAccessTokenResultWire {
    enabled: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    token: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    expires_at: Option<f64>,
}

impl TryFrom<ProjectAccessTokenResultWire> for ProjectAccessTokenResult {
    type Error = String;

    fn try_from(wire: ProjectAccessTokenResultWire) -> Result<Self, Self::Error> {
        match (wire.enabled, wire.token, wire.expires_at) {
            (false, _, _) => Ok(ProjectAccessTokenResult::Disabled),
            (true, Some(token), Some(expires_at)) => {
                Ok(ProjectAccessTokenResult::Enabled { token, expires_at })
            }
            (true, _, _) => Err("an enabled result needs a token and an expiry".to_owned()),
        }
    }
}

impl From<ProjectAccessTokenResult> for ProjectAccessTokenResultWire {
    fn from(result: ProjectAccessTokenResult) -> Self {
        match result {
            ProjectAccessTokenResult::Disabled => ProjectAccessTokenResultWire {
                enabled: false,
                token: None,
                expires_at: None,
            },
            ProjectAccessTokenResult::Enabled { token, expires_at } => {
                ProjectAccessTokenResultWire {
                    enabled: true,
                    token: Some(token),
                    expires_at: Some(expires_at),
                }
            }
        }
    }
}

/// The codes of [`ProjectAccessTokenError`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ProjectAccessTokenErrorCode {
    /// `"project_token_invalid_response"`
    ProjectTokenInvalidResponse,
    /// `"project_token_scope_invalidated"`
    ProjectTokenScopeInvalidated,
}

impl ProjectAccessTokenErrorCode {
    /// The code text (also the error message).
    pub fn as_str(self) -> &'static str {
        match self {
            ProjectAccessTokenErrorCode::ProjectTokenInvalidResponse => {
                "project_token_invalid_response"
            }
            ProjectAccessTokenErrorCode::ProjectTokenScopeInvalidated => {
                "project_token_scope_invalidated"
            }
        }
    }
}

/// An invalid response or an invalidated scope. The response carries credentials, so no zod
/// issues, raw response or token ever go into the error or the log: the message is the code.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ProjectAccessTokenError {
    /// The code.
    pub code: ProjectAccessTokenErrorCode,
}

impl ProjectAccessTokenError {
    /// The class name of the TypeScript error.
    pub const NAME: &'static str = "ProjectAccessTokenError";

    /// An error with this code.
    pub fn new(code: ProjectAccessTokenErrorCode) -> Self {
        ProjectAccessTokenError { code }
    }
}

impl fmt::Display for ProjectAccessTokenError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.code.as_str())
    }
}

impl std::error::Error for ProjectAccessTokenError {}

/// A transient failure the I/O adapter confirmed; it carries no raw response, URL, token or
/// cause.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct ProjectAccessTokenTransientError;

impl ProjectAccessTokenTransientError {
    /// The class name of the TypeScript error.
    pub const NAME: &'static str = "ProjectAccessTokenTransientError";
}

impl fmt::Display for ProjectAccessTokenTransientError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("project_token_transient_failure")
    }
}

impl std::error::Error for ProjectAccessTokenTransientError {}

/// Every way resolving a token can fail.
#[derive(Debug, Clone, PartialEq)]
pub enum ProjectAccessTokenFailure {
    /// An invalid response or an invalidated scope.
    Token(ProjectAccessTokenError),
    /// A transient failure of issuing.
    Transient(ProjectAccessTokenTransientError),
    /// Any other failure of the issue function.
    Issue(SharedError),
}

impl fmt::Display for ProjectAccessTokenFailure {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            ProjectAccessTokenFailure::Token(error) => error.fmt(f),
            ProjectAccessTokenFailure::Transient(error) => error.fmt(f),
            ProjectAccessTokenFailure::Issue(error) => error.fmt(f),
        }
    }
}

impl std::error::Error for ProjectAccessTokenFailure {}

impl From<ProjectAccessTokenError> for ProjectAccessTokenFailure {
    fn from(error: ProjectAccessTokenError) -> Self {
        ProjectAccessTokenFailure::Token(error)
    }
}

impl From<ProjectAccessTokenTransientError> for ProjectAccessTokenFailure {
    fn from(error: ProjectAccessTokenTransientError) -> Self {
        ProjectAccessTokenFailure::Transient(error)
    }
}

impl From<SharedError> for ProjectAccessTokenFailure {
    fn from(error: SharedError) -> Self {
        ProjectAccessTokenFailure::Issue(error)
    }
}

type ResolveOutcome = Result<ProjectAccessTokenResult, ProjectAccessTokenFailure>;

#[derive(Debug, Default)]
struct Pending {
    outcome: Mutex<Option<ResolveOutcome>>,
    ready: Condvar,
}

impl Pending {
    fn publish(&self, outcome: ResolveOutcome) {
        *self
            .outcome
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner()) = Some(outcome);
        self.ready.notify_all();
    }

    fn wait(&self) -> ResolveOutcome {
        let mut outcome = self
            .outcome
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        loop {
            if let Some(outcome) = outcome.as_ref() {
                return outcome.clone();
            }
            outcome = self
                .ready
                .wait(outcome)
                .unwrap_or_else(|poisoned| poisoned.into_inner());
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
struct EnabledValue {
    token: String,
    expires_at: f64,
}

impl EnabledValue {
    fn result(&self) -> ProjectAccessTokenResult {
        ProjectAccessTokenResult::Enabled {
            token: self.token.clone(),
            expires_at: self.expires_at,
        }
    }
}

#[derive(Debug, Default)]
struct EntryState {
    fingerprint: Option<String>,
    value: Option<EnabledValue>,
    refresh_at: Option<f64>,
    pending: Option<Arc<Pending>>,
}

#[derive(Debug, Default)]
struct CacheEntry {
    state: Mutex<EntryState>,
}

impl CacheEntry {
    fn lock(&self) -> std::sync::MutexGuard<'_, EntryState> {
        self.state
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }
}

/// The options of [`ProjectAccessTokenCache::new`].
#[derive(Default)]
pub struct ProjectAccessTokenCacheOptions {
    /// The clock (`Date.now` by default).
    pub now: Option<Box<dyn Fn() -> f64 + Send + Sync>>,
    /// The random source (`Math.random` by default).
    pub random: Option<Box<dyn Fn() -> f64 + Send + Sync>>,
    /// Called when a refresh is deferred after a transient failure.
    pub on_refresh_deferred: Option<Box<dyn Fn() + Send + Sync>>,
}

/// The pure in-memory state of the account authentication owner: no network, storage, timers or
/// global singleton. The host and standalone each hold an instance; issuing is injected by their
/// existing I/O adapter.
pub struct ProjectAccessTokenCache {
    entries: Mutex<HashMap<String, Arc<CacheEntry>>>,
    now: Box<dyn Fn() -> f64 + Send + Sync>,
    random: Box<dyn Fn() -> f64 + Send + Sync>,
    on_refresh_deferred: Option<Box<dyn Fn() + Send + Sync>>,
}

impl fmt::Debug for ProjectAccessTokenCache {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ProjectAccessTokenCache")
            .finish_non_exhaustive()
    }
}

fn wall_now() -> f64 {
    use zc_rt::Clock;
    zc_rt::SystemClock::new().wall_ms() as f64
}

fn math_random() -> f64 {
    (zc_libs::ids::random_u64() >> 11) as f64 / (1u64 << 53) as f64
}

impl ProjectAccessTokenCache {
    /// A cache with the given clock, random source and deferral callback.
    pub fn new(options: ProjectAccessTokenCacheOptions) -> Self {
        ProjectAccessTokenCache {
            entries: Mutex::new(HashMap::new()),
            now: options.now.unwrap_or_else(|| Box::new(wall_now)),
            random: options.random.unwrap_or_else(|| Box::new(math_random)),
            on_refresh_deferred: options.on_refresh_deferred,
        }
    }

    fn entries(&self) -> std::sync::MutexGuard<'_, HashMap<String, Arc<CacheEntry>>> {
        self.entries
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    fn is_current(&self, key: &str, current: &Arc<CacheEntry>) -> bool {
        self.entries()
            .get(key)
            .is_some_and(|entry| Arc::ptr_eq(entry, current))
    }

    /// The token of the scope: the cached one before its refresh time, otherwise a new one from
    /// `issue`. Concurrent calls share one issue. `rejected_fingerprint` names a token the
    /// server rejected (401); only that generation is dropped.
    pub fn resolve(
        &self,
        scope: &ProjectAccessTokenScope,
        issue: &dyn Fn() -> Result<Value, ProjectAccessTokenFailure>,
        rejected_fingerprint: Option<&str>,
    ) -> ResolveOutcome {
        let key = scope_key(scope);
        let (current, pending) = {
            let mut entries = self.entries();
            let current = entries.entry(key.clone()).or_default().clone();
            let mut state = current.lock();
            // Only the rejected PAT generation is dropped; a late 401 must not discard a new
            // credential or interrupt a renewal in flight.
            if rejected_fingerprint.is_some()
                && state.fingerprint.as_deref() == rejected_fingerprint
            {
                state.value = None;
                state.refresh_at = None;
            }
            if let Some(pending) = state.pending.clone() {
                drop(state);
                drop(entries);
                return pending.wait();
            }
            if let Some(value) = &state.value {
                let refresh_at = state.refresh_at.unwrap_or(f64::NAN);
                if (self.now)() < refresh_at.min(value.expires_at) {
                    return Ok(value.result());
                }
            }
            let pending = Arc::new(Pending::default());
            state.pending = Some(pending.clone());
            drop(state);
            (current, pending)
        };
        let started_at = (self.now)();
        let outcome = self
            .issue_and_store(&key, &current, started_at, issue)
            .or_else(|error| self.recover(&key, &current, error));
        {
            let mut state = current.lock();
            if state
                .pending
                .as_ref()
                .is_some_and(|registered| Arc::ptr_eq(registered, &pending))
            {
                state.pending = None;
            }
        }
        pending.publish(outcome.clone());
        outcome
    }

    fn issue_and_store(
        &self,
        key: &str,
        current: &Arc<CacheEntry>,
        started_at: f64,
        issue: &dyn Fn() -> Result<Value, ProjectAccessTokenFailure>,
    ) -> ResolveOutcome {
        let invalidated = || {
            ProjectAccessTokenFailure::Token(ProjectAccessTokenError::new(
                ProjectAccessTokenErrorCode::ProjectTokenScopeInvalidated,
            ))
        };
        let invalid_response = || {
            ProjectAccessTokenFailure::Token(ProjectAccessTokenError::new(
                ProjectAccessTokenErrorCode::ProjectTokenInvalidResponse,
            ))
        };
        // Signing out may happen before the issue runs; then not even a network request of the
        // old login state may go out.
        if !self.is_current(key, current) {
            return Err(invalidated());
        }
        let raw = issue()?;
        if !self.is_current(key, current) {
            return Err(invalidated());
        }
        let response = response_schema()
            .safe_parse(&raw)
            .data
            .ok_or_else(invalid_response)?;
        let data = &response["data"];
        if data["enable"] != Value::Bool(true) {
            self.entries().remove(key);
            return Ok(ProjectAccessTokenResult::Disabled);
        }
        let number = |name: &str| data[name].as_f64().unwrap_or(f64::NAN);
        // expiresIn counts conservatively from when the issue request left; network time must not
        // become extra validity.
        let expires_at =
            (number("expiresAt") * SECOND_MS).min(started_at + number("expiresIn") * SECOND_MS);
        if !expires_at.is_finite() || expires_at <= (self.now)() {
            return Err(invalid_response());
        }
        let jitter = (self.random)().clamp(0.0, 1.0) * REFRESH_JITTER_MS;
        let token = data["accessToken"].as_str().unwrap_or_default().to_owned();
        let fingerprint = project_access_token_fingerprint(&token);
        if !self.is_current(key, current) {
            return Err(invalidated());
        }
        let value = EnabledValue { token, expires_at };
        let mut state = current.lock();
        state.fingerprint = Some(fingerprint);
        state.value = Some(value.clone());
        state.refresh_at = Some(expires_at - REFRESH_LEAD_MS - jitter);
        Ok(value.result())
    }

    fn recover(
        &self,
        key: &str,
        current: &Arc<CacheEntry>,
        error: ProjectAccessTokenFailure,
    ) -> ResolveOutcome {
        if !self.is_current(key, current) {
            return Err(ProjectAccessTokenFailure::Token(
                ProjectAccessTokenError::new(
                    ProjectAccessTokenErrorCode::ProjectTokenScopeInvalidated,
                ),
            ));
        }
        // Only a PAT that is still valid and not cleared by a 401 fingerprint is kept;
        // authentication rejections and format errors must fail. The degradation belongs to the
        // same pending, so every concurrent caller gets the same result, and the original
        // validity is never extended.
        if matches!(error, ProjectAccessTokenFailure::Transient(_)) {
            let now = (self.now)();
            let kept = {
                let mut state = current.lock();
                match state.value.clone() {
                    Some(value) if now < value.expires_at => {
                        state.refresh_at =
                            Some((now + REFRESH_RETRY_BACKOFF_MS).min(value.expires_at));
                        Some(value)
                    }
                    _ => None,
                }
            };
            if let Some(value) = kept {
                if let Some(callback) = &self.on_refresh_deferred {
                    callback();
                }
                return Ok(value.result());
            }
        }
        self.entries().remove(key);
        Err(error)
    }

    /// Drops the cached token of the scope.
    pub fn invalidate(&self, scope: &ProjectAccessTokenScope) {
        self.entries().remove(&scope_key(scope));
    }

    /// Drops every cached token.
    pub fn clear(&self) {
        self.entries().clear();
    }
}

/// The SHA-256 hex of a token. Only for rejecting one PAT generation; never an account identity
/// and never sent upstream to models.
pub fn project_access_token_fingerprint(token: &str) -> String {
    let digest = ring::digest::digest(&ring::digest::SHA256, token.as_bytes());
    zc_libs::codec::hex_encode(digest.as_ref())
}

fn scope_key(scope: &ProjectAccessTokenScope) -> String {
    let family = match scope.family {
        ProjectAccessTokenFamily::Bigmodel => "bigmodel",
        ProjectAccessTokenFamily::Zai => "zai",
    };
    let fields = vec![
        Value::from(scope.origin.clone()),
        Value::from(family),
        Value::from(scope.account_id.clone()),
        Value::from(scope.organization_id.clone()),
        Value::from(scope.project_id.clone()),
        Value::from(scope.api_key_id.clone()),
        Value::from(scope.usage_scene.as_i64()),
        Value::from(scope.login_generation.clone()),
    ];
    zc_json::stringify::to_string(&Value::Array(fields))
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::mpsc;

    use serde_json::json;

    use super::*;

    const START: f64 = 1_800_000_000_000.0;

    fn scope() -> ProjectAccessTokenScope {
        ProjectAccessTokenScope {
            origin: "https://example.invalid".to_owned(),
            family: ProjectAccessTokenFamily::Bigmodel,
            account_id: "account".to_owned(),
            organization_id: "org".to_owned(),
            project_id: "project".to_owned(),
            api_key_id: "key".to_owned(),
            usage_scene: ApiKeyCreationUsageScene::CodingPlan,
            login_generation: "session-1".to_owned(),
        }
    }

    fn token(value: &str, expires_in: f64, issued_at: f64) -> Value {
        json!({
            "code": 200,
            "data": {
                "enable": true,
                "accessToken": value,
                "tokenType": "Bearer",
                "expiresIn": expires_in,
                "expiresAt": issued_at / 1000.0 + expires_in
            }
        })
    }

    fn clock(now: &Arc<Mutex<f64>>) -> Box<dyn Fn() -> f64 + Send + Sync> {
        let now = now.clone();
        Box::new(move || *now.lock().expect("clock lock"))
    }

    fn cache_at(now: &Arc<Mutex<f64>>, random: f64) -> ProjectAccessTokenCache {
        ProjectAccessTokenCache::new(ProjectAccessTokenCacheOptions {
            now: Some(clock(now)),
            random: Some(Box::new(move || random)),
            on_refresh_deferred: None,
        })
    }

    fn set(now: &Arc<Mutex<f64>>, value: f64) {
        *now.lock().expect("clock lock") = value;
    }

    fn enabled_token(result: &ResolveOutcome) -> Option<&str> {
        match result {
            Ok(ProjectAccessTokenResult::Enabled { token, .. }) => Some(token),
            _ => None,
        }
    }

    fn token_code(result: &ResolveOutcome) -> Option<ProjectAccessTokenErrorCode> {
        match result {
            Err(ProjectAccessTokenFailure::Token(error)) => Some(error.code),
            _ => None,
        }
    }

    // From test/projectAccessTokenCache.test.ts.
    #[test]
    fn accepts_every_success_code() {
        for code in [json!(0), json!(200), json!("0"), json!("200")] {
            let now = Arc::new(Mutex::new(START));
            let cache = cache_at(&now, 0.5);
            let mut response = token("token", 600.0, START);
            response["code"] = code;
            let result = cache.resolve(&scope(), &|| Ok(response.clone()), None);
            assert_eq!(enabled_token(&result), Some("token"));
        }
    }

    #[test]
    fn transient_refresh_failures_keep_the_valid_pat_without_extending_it() {
        let now = Arc::new(Mutex::new(START));
        let cache = cache_at(&now, 0.0);
        cache
            .resolve(&scope(), &|| Ok(token("old", 600.0, START)), None)
            .expect("first token");
        set(&now, START + 480_000.0);
        let calls = AtomicUsize::new(0);
        let failing = || -> Result<Value, ProjectAccessTokenFailure> {
            calls.fetch_add(1, Ordering::SeqCst);
            Err(ProjectAccessTokenTransientError.into())
        };
        let expected = Ok(ProjectAccessTokenResult::Enabled {
            token: "old".to_owned(),
            expires_at: START + 600_000.0,
        });
        assert_eq!(cache.resolve(&scope(), &failing, None), expected);
        assert_eq!(cache.resolve(&scope(), &failing, None), expected);
        set(&now, START + 480_000.0 + 4_999.0);
        assert_eq!(
            enabled_token(&cache.resolve(&scope(), &failing, None)),
            Some("old")
        );
        assert_eq!(calls.load(Ordering::SeqCst), 1);
        set(&now, START + 485_000.0);
        assert_eq!(
            enabled_token(&cache.resolve(&scope(), &failing, None)),
            Some("old")
        );
        assert_eq!(calls.load(Ordering::SeqCst), 2);
        set(&now, START + 600_000.0);
        let result = cache.resolve(&scope(), &failing, None);
        assert_eq!(
            result.expect_err("expired").to_string(),
            "project_token_transient_failure"
        );
        let current = START + 600_000.0;
        let result = cache.resolve(&scope(), &|| Ok(token("new", 600.0, current)), None);
        assert_eq!(enabled_token(&result), Some("new"));
    }

    #[test]
    fn rejected_fingerprints_drop_only_their_generation() {
        let now = Arc::new(Mutex::new(START));
        let cache = cache_at(&now, 0.5);
        cache
            .resolve(&scope(), &|| Ok(token("old-pat", 600.0, START)), None)
            .expect("first token");
        let fingerprint = project_access_token_fingerprint("old-pat");
        let calls = AtomicUsize::new(0);
        let issue = || -> Result<Value, ProjectAccessTokenFailure> {
            calls.fetch_add(1, Ordering::SeqCst);
            Ok(token("new-pat", 600.0, START))
        };
        for _ in 0..3 {
            let result = cache.resolve(&scope(), &issue, Some(&fingerprint));
            assert_eq!(enabled_token(&result), Some("new-pat"));
        }
        assert_eq!(calls.load(Ordering::SeqCst), 1);
        assert_eq!(
            project_access_token_fingerprint("abc"),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
    }

    #[test]
    fn concurrent_resolves_share_one_issue() {
        let now = Arc::new(Mutex::new(START));
        let cache = Arc::new(cache_at(&now, 0.0));
        let calls = Arc::new(AtomicUsize::new(0));
        let (entered_tx, entered_rx) = mpsc::channel::<()>();
        let (go_tx, go_rx) = mpsc::channel::<()>();
        let go_rx = Arc::new(Mutex::new(go_rx));
        let first = {
            let cache = cache.clone();
            let calls = calls.clone();
            let go_rx = go_rx.clone();
            std::thread::spawn(move || {
                cache.resolve(
                    &scope(),
                    &|| {
                        calls.fetch_add(1, Ordering::SeqCst);
                        entered_tx.send(()).expect("main waits");
                        go_rx
                            .lock()
                            .expect("go lock")
                            .recv()
                            .expect("main releases");
                        Ok(token("token", 600.0, START))
                    },
                    None,
                )
            })
        };
        entered_rx.recv().expect("the first issue runs");
        let second = {
            let cache = cache.clone();
            let calls = calls.clone();
            std::thread::spawn(move || {
                cache.resolve(
                    &scope(),
                    &|| {
                        calls.fetch_add(1, Ordering::SeqCst);
                        Ok(token("other", 600.0, START))
                    },
                    None,
                )
            })
        };
        go_tx.send(()).expect("the first issue waits");
        let first = first.join().expect("first thread");
        let second = second.join().expect("second thread");
        assert_eq!(first, second);
        assert_eq!(enabled_token(&first), Some("token"));
        set(&now, START + 479_999.0);
        let third = cache.resolve(&scope(), &|| Ok(token("x", 600.0, START)), None);
        assert_eq!(third, first);
        assert_eq!(calls.load(Ordering::SeqCst), 1);
    }

    #[test]
    fn signing_out_during_an_issue_invalidates_the_late_result() {
        let now = Arc::new(Mutex::new(START));
        let cache = Arc::new(cache_at(&now, 0.5));
        let (entered_tx, entered_rx) = mpsc::channel::<()>();
        let (go_tx, go_rx) = mpsc::channel::<()>();
        let old = {
            let cache = cache.clone();
            std::thread::spawn(move || {
                cache.resolve(
                    &scope(),
                    &|| {
                        entered_tx.send(()).expect("main waits");
                        go_rx.recv().expect("main releases");
                        Ok(token("old-token", 600.0, START))
                    },
                    None,
                )
            })
        };
        entered_rx.recv().expect("the issue runs");
        cache.clear();
        let fresh = cache.resolve(&scope(), &|| Ok(token("new-token", 600.0, START)), None);
        assert_eq!(enabled_token(&fresh), Some("new-token"));
        go_tx.send(()).expect("the old issue waits");
        let old = old.join().expect("old thread");
        assert_eq!(
            token_code(&old),
            Some(ProjectAccessTokenErrorCode::ProjectTokenScopeInvalidated)
        );
        let again = cache.resolve(&scope(), &|| Ok(token("third", 600.0, START)), None);
        assert_eq!(enabled_token(&again), Some("new-token"));
    }

    #[test]
    fn jitter_only_refreshes_early() {
        let now = Arc::new(Mutex::new(START));
        let cache = cache_at(&now, 1.0);
        let calls = AtomicUsize::new(0);
        let issue = || -> Result<Value, ProjectAccessTokenFailure> {
            calls.fetch_add(1, Ordering::SeqCst);
            let current = *now.lock().expect("clock lock");
            Ok(token(&current.to_string(), 600.0, current))
        };
        cache.resolve(&scope(), &issue, None).expect("first");
        set(&now, START + 419_999.0);
        cache.resolve(&scope(), &issue, None).expect("cached");
        assert_eq!(calls.load(Ordering::SeqCst), 1);
        set(&now, START + 420_000.0);
        cache.resolve(&scope(), &issue, None).expect("refreshed");
        assert_eq!(calls.load(Ordering::SeqCst), 2);
        set(&now, START + 1_120_000.0);
        cache
            .resolve(&scope(), &issue, None)
            .expect("refreshed again");
        assert_eq!(calls.load(Ordering::SeqCst), 3);
    }

    #[test]
    fn caches_are_isolated_per_scope_field() {
        let variants: Vec<ProjectAccessTokenScope> = vec![
            ProjectAccessTokenScope {
                origin: "o2".to_owned(),
                ..scope()
            },
            ProjectAccessTokenScope {
                family: ProjectAccessTokenFamily::Zai,
                ..scope()
            },
            ProjectAccessTokenScope {
                account_id: "a2".to_owned(),
                ..scope()
            },
            ProjectAccessTokenScope {
                organization_id: "g2".to_owned(),
                ..scope()
            },
            ProjectAccessTokenScope {
                project_id: "p2".to_owned(),
                ..scope()
            },
            ProjectAccessTokenScope {
                api_key_id: "k2".to_owned(),
                ..scope()
            },
            ProjectAccessTokenScope {
                usage_scene: ApiKeyCreationUsageScene::Standard,
                ..scope()
            },
            ProjectAccessTokenScope {
                login_generation: "s2".to_owned(),
                ..scope()
            },
        ];
        for other in variants {
            let now = Arc::new(Mutex::new(START));
            let cache = cache_at(&now, 0.5);
            let calls = AtomicUsize::new(0);
            let issue = || -> Result<Value, ProjectAccessTokenFailure> {
                calls.fetch_add(1, Ordering::SeqCst);
                Ok(token("token", 600.0, START))
            };
            cache.resolve(&scope(), &issue, None).expect("first");
            cache.resolve(&other, &issue, None).expect("other scope");
            assert_eq!(calls.load(Ordering::SeqCst), 2);
        }
    }

    #[test]
    fn invalidation_failures_and_disabled_results() {
        let now = Arc::new(Mutex::new(START));
        let cache = cache_at(&now, 0.5);
        let other = ProjectAccessTokenScope {
            account_id: "other".to_owned(),
            ..scope()
        };
        let calls = AtomicUsize::new(0);
        let issue = || -> Result<Value, ProjectAccessTokenFailure> {
            calls.fetch_add(1, Ordering::SeqCst);
            Ok(token("token", 600.0, START))
        };
        cache.resolve(&scope(), &issue, None).expect("first");
        cache.resolve(&other, &issue, None).expect("other");
        cache.invalidate(&scope());
        cache.resolve(&other, &issue, None).expect("other cached");
        assert_eq!(calls.load(Ordering::SeqCst), 2);
        let failed = cache.resolve(
            &scope(),
            &|| Err(SharedError::message("network failure").into()),
            None,
        );
        assert!(
            failed
                .expect_err("fails")
                .to_string()
                .contains("network failure")
        );
        cache.resolve(&scope(), &issue, None).expect("recovered");
        assert_eq!(calls.load(Ordering::SeqCst), 3);
        let fresh = cache_at(&now, 0.5);
        let disabled = fresh.resolve(
            &scope(),
            &|| Ok(json!({"code": 200, "data": {"enable": false}})),
            None,
        );
        assert_eq!(disabled, Ok(ProjectAccessTokenResult::Disabled));
        let enabled = fresh.resolve(&scope(), &issue, None);
        assert_eq!(enabled_token(&enabled), Some("token"));
    }

    #[test]
    fn rejects_malformed_and_expired_responses() {
        let mut empty_token = token("t", 600.0, START);
        empty_token["data"]["accessToken"] = json!("");
        let mut basic = token("t", 600.0, START);
        basic["data"]["tokenType"] = json!("Basic");
        let mut negative = token("t", 600.0, START);
        negative["data"]["expiresIn"] = json!(-1);
        let mut expired = token("t", 600.0, START);
        expired["data"]["expiresAt"] = json!(START / 1000.0);
        let responses = [
            json!({}),
            json!({"code": 401, "data": {"enable": false}}),
            json!({"code": 200, "data": {}}),
            empty_token,
            basic,
            negative,
            expired,
        ];
        for response in responses {
            let now = Arc::new(Mutex::new(START));
            let cache = cache_at(&now, 0.5);
            let result = cache.resolve(&scope(), &|| Ok(response.clone()), None);
            assert_eq!(
                token_code(&result),
                Some(ProjectAccessTokenErrorCode::ProjectTokenInvalidResponse),
                "{response}"
            );
        }
        let now = Arc::new(Mutex::new(START));
        let cache = cache_at(&now, 0.5);
        let slow = cache.resolve(
            &scope(),
            &|| {
                set(&now, START + 700_000.0);
                Ok(token("t", 600.0, START))
            },
            None,
        );
        assert_eq!(
            token_code(&slow),
            Some(ProjectAccessTokenErrorCode::ProjectTokenInvalidResponse)
        );
    }

    #[test]
    fn unclassified_failures_never_reuse_the_old_pat() {
        for failure in ["network", "503", "invalid", "disabled"] {
            let now = Arc::new(Mutex::new(START));
            let cache = cache_at(&now, 0.0);
            cache
                .resolve(&scope(), &|| Ok(token("old", 600.0, START)), None)
                .expect("first");
            set(&now, START + 480_000.0);
            let refresh = cache.resolve(
                &scope(),
                &|| match failure {
                    "network" => Err(SharedError::message("fetch failed").into()),
                    "disabled" => Ok(json!({"code": 200, "data": {"enable": false}})),
                    "invalid" => Ok(json!({})),
                    _ => Ok(json!({"code": 503})),
                },
                None,
            );
            if failure == "disabled" {
                assert_eq!(refresh, Ok(ProjectAccessTokenResult::Disabled));
            } else {
                assert!(refresh.is_err(), "{failure}");
            }
            let current = START + 480_000.0;
            let calls = AtomicUsize::new(0);
            let issue = || -> Result<Value, ProjectAccessTokenFailure> {
                calls.fetch_add(1, Ordering::SeqCst);
                Ok(token("new", 600.0, current))
            };
            assert_eq!(
                enabled_token(&cache.resolve(&scope(), &issue, None)),
                Some("new")
            );
            assert_eq!(calls.load(Ordering::SeqCst), 1, "{failure}");
        }
    }

    #[test]
    fn results_cross_json_flat() {
        let enabled = ProjectAccessTokenResult::Enabled {
            token: "t".to_owned(),
            expires_at: 5.0,
        };
        assert_eq!(
            serde_json::to_value(&enabled).expect("serializes"),
            json!({"enabled": true, "token": "t", "expiresAt": 5.0})
        );
        assert_eq!(
            serde_json::to_value(ProjectAccessTokenResult::Disabled).expect("serializes"),
            json!({"enabled": false})
        );
    }
}
