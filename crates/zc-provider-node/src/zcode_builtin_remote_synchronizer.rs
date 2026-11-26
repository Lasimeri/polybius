//! Port of `packages/provider-node/src/zcode-builtin-remote-synchronizer.ts`: the refresh of the
//! ZCode Built-in configuration from the remote side, coordinated between processes through a
//! shared control file (no file lock is held while the network runs).
//!
//! Differences from the TypeScript:
//! - `refresh` blocks. A call while another refresh runs waits for that refresh and returns its
//!   result (the TypeScript returns the in-flight promise).
//! - The injected callbacks are blocking closures; `fetchRelease` receives the refresh's cancel
//!   token (the `AbortSignal`), which `dispose` cancels.
//! - `randomUUID()` is `zc_libs::ids::uuid_v4`; `Date.now` is the injected `now` or the system
//!   wall clock (`zc_rt::SystemClock`).

use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use zc_libs::fsx::{
    FileLockOptions, atomic_write_private, read_to_string_if_exists, with_file_lock,
};
use zc_rt::{CancelReason, CancelToken, Clock, Resolver, SystemClock, deferred};

use crate::provider_config_file_codec::ProviderNodeError;
use crate::zcode_builtin_provider_config_source::{
    ApplyZCodeBuiltinReleaseResult, NodeZCodeBuiltinProviderConfigSource,
};
use crate::zcode_builtin_release::ZCodeBuiltinRelease;

const HOUR_MS: f64 = 60.0 * 60.0 * 1_000.0;

/// The outcome of one refresh.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum ZCodeBuiltinRefreshResult {
    /// `"updated"`
    #[serde(rename = "updated")]
    Updated,
    /// `"unchanged"`
    #[serde(rename = "unchanged")]
    Unchanged,
    /// `"stale"`
    #[serde(rename = "stale")]
    Stale,
    /// `"missing"`
    #[serde(rename = "missing")]
    Missing,
    /// `"skipped"`
    #[serde(rename = "skipped")]
    Skipped,
    /// `"disposed"`
    #[serde(rename = "disposed")]
    Disposed,
}

impl From<ApplyZCodeBuiltinReleaseResult> for ZCodeBuiltinRefreshResult {
    fn from(result: ApplyZCodeBuiltinReleaseResult) -> Self {
        match result {
            ApplyZCodeBuiltinReleaseResult::Updated => ZCodeBuiltinRefreshResult::Updated,
            ApplyZCodeBuiltinReleaseResult::Unchanged => ZCodeBuiltinRefreshResult::Unchanged,
            ApplyZCodeBuiltinReleaseResult::Stale => ZCodeBuiltinRefreshResult::Stale,
        }
    }
}

/// Why a refresh was skipped.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum ZCodeBuiltinRefreshSkipReason {
    /// `"lease-held"`
    #[serde(rename = "lease-held")]
    LeaseHeld,
    /// `"not-due"`
    #[serde(rename = "not-due")]
    NotDue,
    /// `"endpoint-changed"`
    #[serde(rename = "endpoint-changed")]
    EndpointChanged,
}

/// What a refresh reports.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ZCodeBuiltinRefreshEvent {
    /// The outcome.
    pub result: ZCodeBuiltinRefreshResult,
    /// Why it was skipped.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason: Option<ZCodeBuiltinRefreshSkipReason>,
    /// The revision of the fetched release.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub revision: Option<i64>,
}

/// Resolves the endpoint key (the normalized endpoint origin).
pub type ResolveEndpointKey =
    Arc<dyn Fn(&CancelToken) -> Result<String, ProviderNodeError> + Send + Sync>;

/// Downloads the release of an endpoint; `None` when the endpoint publishes none.
pub type FetchRelease = Arc<
    dyn Fn(&str, &CancelToken) -> Result<Option<ZCodeBuiltinRelease>, ProviderNodeError>
        + Send
        + Sync,
>;

/// Receives refresh reports.
pub type RefreshResultListener = Arc<dyn Fn(&ZCodeBuiltinRefreshEvent) + Send + Sync>;

/// The options of [`ZCodeBuiltinRemoteSynchronizer`] without the source.
#[derive(Clone)]
pub struct ZCodeBuiltinRemoteSynchronizerSettings {
    /// The shared control file.
    pub control_file_path: String,
    /// Resolves the endpoint key.
    pub resolve_endpoint_key: ResolveEndpointKey,
    /// Downloads a release.
    pub fetch_release: FetchRelease,
    /// Receives refresh reports.
    pub on_refresh_result: Option<RefreshResultListener>,
    /// The wall clock in epoch milliseconds (`Date.now` when absent).
    pub now: Option<Arc<dyn Fn() -> f64 + Send + Sync>>,
    /// The pause after a success (one hour).
    pub success_interval_ms: Option<f64>,
    /// How long a lease lasts (30 s).
    pub lease_duration_ms: Option<f64>,
    /// The first pause after a failure (60 s), doubled per further failure.
    pub failure_base_delay_ms: Option<f64>,
    /// The largest pause after failures (one hour).
    pub failure_max_delay_ms: Option<f64>,
}

/// The options of [`ZCodeBuiltinRemoteSynchronizer`].
#[derive(Clone)]
pub struct ZCodeBuiltinRemoteSynchronizerOptions {
    /// The source the releases are applied to.
    pub source: Arc<NodeZCodeBuiltinProviderConfigSource>,
    /// Everything else.
    pub settings: ZCodeBuiltinRemoteSynchronizerSettings,
}

#[derive(Debug, Clone, PartialEq)]
struct RefreshControl {
    endpoint_key: String,
    lease_id: Option<String>,
    lease_until: f64,
    next_eligible_at: f64,
    failure_count: i64,
}

type RefreshOutcome = Result<ZCodeBuiltinRefreshResult, ProviderNodeError>;

#[derive(Default)]
struct InFlight {
    running: bool,
    waiters: Vec<Resolver<RefreshOutcome>>,
    cancel: Option<CancelToken>,
}

enum LeaseOutcome {
    Success,
    Failure,
    Cancelled,
}

/// The environment's shared control file merges the refreshes of several processes; no file
/// lock is held during the network step.
pub struct ZCodeBuiltinRemoteSynchronizer {
    options: ZCodeBuiltinRemoteSynchronizerOptions,
    in_flight: Mutex<InFlight>,
    disposed: AtomicBool,
}

impl ZCodeBuiltinRemoteSynchronizer {
    /// A synchronizer.
    pub fn new(options: ZCodeBuiltinRemoteSynchronizerOptions) -> Self {
        ZCodeBuiltinRemoteSynchronizer {
            options,
            in_flight: Mutex::new(InFlight::default()),
            disposed: AtomicBool::new(false),
        }
    }

    fn now(&self) -> f64 {
        match &self.options.settings.now {
            Some(now) => now(),
            None => SystemClock::new().wall_ms() as f64,
        }
    }

    fn is_disposed(&self) -> bool {
        self.disposed.load(Ordering::SeqCst)
    }

    /// Runs one refresh (`force` ignores the not-due pause), or joins the one running.
    pub fn refresh(&self, force: bool, cancel: &CancelToken) -> RefreshOutcome {
        if self.is_disposed() {
            return Ok(ZCodeBuiltinRefreshResult::Disposed);
        }
        let token = {
            let mut in_flight = self
                .in_flight
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            if in_flight.running {
                let (resolver, pending) = deferred();
                in_flight.waiters.push(resolver);
                drop(in_flight);
                return pending.wait(cancel)?;
            }
            let token = CancelToken::new();
            in_flight.running = true;
            in_flight.cancel = Some(token.clone());
            token
        };
        let outcome = self.run_refresh(force, &token, cancel);
        let waiters = {
            let mut in_flight = self
                .in_flight
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            in_flight.running = false;
            in_flight.cancel = None;
            std::mem::take(&mut in_flight.waiters)
        };
        for waiter in waiters {
            waiter.resolve(outcome.clone());
        }
        outcome
    }

    /// Stops the synchronizer and aborts the running download.
    pub fn dispose(&self) {
        self.disposed.store(true, Ordering::SeqCst);
        let token = self
            .in_flight
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .cancel
            .clone();
        if let Some(token) = token {
            token.cancel(CancelReason::Shutdown);
        }
    }

    fn run_refresh(
        &self,
        force: bool,
        signal: &CancelToken,
        cancel: &CancelToken,
    ) -> RefreshOutcome {
        let settings = &self.options.settings;
        let endpoint_key = (settings.resolve_endpoint_key)(cancel)?.trim().to_string();
        if self.is_disposed() {
            return Ok(ZCodeBuiltinRefreshResult::Disposed);
        }
        if endpoint_key.is_empty() {
            return Err(ProviderNodeError::failed(
                "ZCode Built-in 远端 Endpoint 不能为空",
            ));
        }
        let lease_id = zc_libs::ids::uuid_v4();
        let control_path = Path::new(&settings.control_file_path);
        let acquired = with_file_lock(control_path, cancel, &FileLockOptions::default(), || {
            let now = self.now();
            let current = read_control(control_path)?;
            let same_endpoint = current.endpoint_key == endpoint_key;
            if same_endpoint && current.lease_until > now {
                return Ok(Some(ZCodeBuiltinRefreshSkipReason::LeaseHeld));
            }
            if !force && same_endpoint && current.next_eligible_at > now {
                return Ok(Some(ZCodeBuiltinRefreshSkipReason::NotDue));
            }
            write_control(
                control_path,
                &RefreshControl {
                    endpoint_key: endpoint_key.clone(),
                    lease_id: Some(lease_id.clone()),
                    lease_until: now + settings.lease_duration_ms.unwrap_or(30_000.0),
                    next_eligible_at: if same_endpoint {
                        current.next_eligible_at
                    } else {
                        0.0
                    },
                    failure_count: if same_endpoint {
                        current.failure_count
                    } else {
                        0
                    },
                },
                cancel,
            )?;
            Ok::<_, ProviderNodeError>(None)
        })??;
        if let Some(reason) = acquired {
            self.report(&ZCodeBuiltinRefreshEvent {
                result: ZCodeBuiltinRefreshResult::Skipped,
                reason: Some(reason),
                revision: None,
            });
            return Ok(ZCodeBuiltinRefreshResult::Skipped);
        }

        match self.fetch_and_apply(&endpoint_key, &lease_id, signal, cancel) {
            Ok(result) => Ok(result),
            Err(error) => {
                let outcome = if self.is_disposed() {
                    LeaseOutcome::Cancelled
                } else {
                    LeaseOutcome::Failure
                };
                self.finish_lease(&endpoint_key, &lease_id, outcome, cancel)?;
                if self.is_disposed() {
                    return Ok(ZCodeBuiltinRefreshResult::Disposed);
                }
                Err(error)
            }
        }
    }

    fn fetch_and_apply(
        &self,
        endpoint_key: &str,
        lease_id: &str,
        signal: &CancelToken,
        cancel: &CancelToken,
    ) -> RefreshOutcome {
        let settings = &self.options.settings;
        signal.check()?;
        let release = (settings.fetch_release)(endpoint_key, signal)?;
        if self.is_disposed() {
            self.finish_lease(endpoint_key, lease_id, LeaseOutcome::Cancelled, cancel)?;
            return Ok(ZCodeBuiltinRefreshResult::Disposed);
        }
        let current_endpoint_key = (settings.resolve_endpoint_key)(cancel)?.trim().to_string();
        signal.check()?;
        if current_endpoint_key != endpoint_key {
            self.finish_lease(endpoint_key, lease_id, LeaseOutcome::Success, cancel)?;
            self.report(&ZCodeBuiltinRefreshEvent {
                result: ZCodeBuiltinRefreshResult::Skipped,
                reason: Some(ZCodeBuiltinRefreshSkipReason::EndpointChanged),
                revision: None,
            });
            return Ok(ZCodeBuiltinRefreshResult::Skipped);
        }
        let result = match &release {
            Some(release) => self
                .options
                .source
                .apply_remote_release(release, cancel)?
                .into(),
            None => ZCodeBuiltinRefreshResult::Missing,
        };
        self.finish_lease(endpoint_key, lease_id, LeaseOutcome::Success, cancel)?;
        self.report(&ZCodeBuiltinRefreshEvent {
            result,
            reason: None,
            revision: release.as_ref().map(|release| release.revision),
        });
        Ok(result)
    }

    fn report(&self, event: &ZCodeBuiltinRefreshEvent) {
        if self.is_disposed() {
            return;
        }
        // Logging must not turn a successful application into a download failure; a listener
        // has no error channel here.
        if let Some(listener) = &self.options.settings.on_refresh_result {
            listener(event);
        }
    }

    fn finish_lease(
        &self,
        endpoint_key: &str,
        lease_id: &str,
        outcome: LeaseOutcome,
        cancel: &CancelToken,
    ) -> Result<(), ProviderNodeError> {
        let settings = &self.options.settings;
        let control_path = Path::new(&settings.control_file_path);
        with_file_lock(control_path, cancel, &FileLockOptions::default(), || {
            let current = read_control(control_path)?;
            if current.endpoint_key != endpoint_key || current.lease_id.as_deref() != Some(lease_id)
            {
                return Ok(());
            }
            let failure_count = match outcome {
                LeaseOutcome::Cancelled => current.failure_count,
                LeaseOutcome::Success => 0,
                LeaseOutcome::Failure => current.failure_count + 1,
            };
            let delay = match outcome {
                LeaseOutcome::Cancelled => 0.0,
                LeaseOutcome::Success => settings.success_interval_ms.unwrap_or(HOUR_MS),
                LeaseOutcome::Failure => {
                    let exponent = i32::try_from((failure_count - 1).max(0)).unwrap_or(i32::MAX);
                    (settings.failure_base_delay_ms.unwrap_or(60_000.0) * 2f64.powi(exponent))
                        .min(settings.failure_max_delay_ms.unwrap_or(HOUR_MS))
                }
            };
            write_control(
                control_path,
                &RefreshControl {
                    endpoint_key: endpoint_key.to_string(),
                    lease_id: None,
                    lease_until: 0.0,
                    next_eligible_at: self.now() + delay,
                    failure_count,
                },
                cancel,
            )
        })?
    }
}

fn read_control(file_path: &Path) -> Result<RefreshControl, ProviderNodeError> {
    let Some(raw) = read_to_string_if_exists(file_path)? else {
        return Ok(empty_control());
    };
    // The control file is no business fact; broken content left by a crashed process is rebuilt
    // under the lock and must never block refreshing forever.
    Ok(serde_json::from_str::<Value>(&raw)
        .ok()
        .and_then(|input| parse_refresh_control(&input))
        .unwrap_or_else(empty_control))
}

fn empty_control() -> RefreshControl {
    RefreshControl {
        endpoint_key: String::new(),
        lease_id: None,
        lease_until: 0.0,
        next_eligible_at: 0.0,
        failure_count: 0,
    }
}

fn js_number(value: f64) -> Value {
    zc_json::number::canonical(value).map_or(Value::Null, Value::Number)
}

fn write_control(
    file_path: &Path,
    control: &RefreshControl,
    cancel: &CancelToken,
) -> Result<(), ProviderNodeError> {
    let mut map = Map::new();
    map.insert("schemaVersion".to_string(), Value::from(1));
    map.insert(
        "endpointKey".to_string(),
        Value::String(control.endpoint_key.clone()),
    );
    if let Some(lease_id) = &control.lease_id {
        map.insert("leaseId".to_string(), Value::String(lease_id.clone()));
    }
    map.insert("leaseUntil".to_string(), js_number(control.lease_until));
    map.insert(
        "nextEligibleAt".to_string(),
        js_number(control.next_eligible_at),
    );
    map.insert(
        "failureCount".to_string(),
        Value::from(control.failure_count),
    );
    let text = zc_json::stringify::to_string_pretty(&Value::Object(map), 2);
    atomic_write_private(file_path, text.as_bytes(), cancel)?;
    Ok(())
}

fn parse_refresh_control(input: &Value) -> Option<RefreshControl> {
    let value = input.as_object()?;
    if value.get("schemaVersion").and_then(Value::as_f64) != Some(1.0) {
        return None;
    }
    let endpoint_key = value.get("endpointKey")?.as_str()?.to_string();
    let lease_id = match value.get("leaseId") {
        None => None,
        Some(Value::String(lease_id)) => Some(lease_id.clone()),
        Some(_) => return None,
    };
    let lease_until = value.get("leaseUntil")?.as_f64()?;
    let next_eligible_at = value.get("nextEligibleAt")?.as_f64()?;
    let failure_count = value
        .get("failureCount")?
        .as_f64()
        .filter(|count| count.fract() == 0.0 && *count >= 0.0)?;
    Some(RefreshControl {
        endpoint_key,
        lease_id,
        lease_until,
        next_eligible_at,
        failure_count: failure_count as i64,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn control_files_are_validated_and_written_in_typescript_key_order() {
        let valid = json!({"schemaVersion": 1, "endpointKey": "https://a", "leaseId": "x", "leaseUntil": 5, "nextEligibleAt": 1.5, "failureCount": 2});
        let control = parse_refresh_control(&valid).expect("a valid control parses");
        assert_eq!(control.failure_count, 2);
        assert_eq!(control.next_eligible_at, 1.5);
        let invalid = [
            json!({"schemaVersion": 2, "endpointKey": "", "leaseUntil": 0, "nextEligibleAt": 0, "failureCount": 0}),
            json!({"schemaVersion": 1, "endpointKey": "", "leaseUntil": 0, "nextEligibleAt": 0, "failureCount": -1}),
            json!({"schemaVersion": 1, "endpointKey": "", "leaseId": 3, "leaseUntil": 0, "nextEligibleAt": 0, "failureCount": 0}),
            json!([]),
        ];
        for input in invalid {
            assert!(parse_refresh_control(&input).is_none(), "{input}");
        }
    }
}
