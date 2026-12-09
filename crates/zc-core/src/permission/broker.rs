//! Port of `apps/zcode-cli/packages/core/src/permission/broker.ts`: the broker without a
//! permission client (`DenyPermissionBroker`: denies, or refuses in guarded mode) and the manual
//! broker (`ManualPermissionBroker`: holds each request until a client resolves or rejects it,
//! or until it is cancelled or times out).
//!
//! Differences from the original:
//! - Threads, not promises: `request_permission` registers the request, calls `onRequest` and
//!   blocks the calling thread until `resolve_permission` / `reject_permission` (another
//!   thread), the request's cancel token or its timeout settles it. The first settlement wins,
//!   as with the original's `settled` flag: a settlement removes the record from the pending
//!   map and fills the waiter's slot under the map's lock, and only the one that removed it
//!   fills it.
//! - A thrown `CoreError` is `PortError::Failed` with the error's `type` as `name`
//!   (`configuration_error`, `invalid_state_transition`, `permission_timeout`; every CoreError is
//!   of class `Error`, the type is what tells them apart) and the same message; its `context`
//!   is not carried (`PortError` has no field for it). A cancellation is
//!   `PortError::Cancelled(reason)` (the original's `tool_cancelled` error "Permission request
//!   cancelled").
//! - `onRequest` returns a `Result`; an `Err` fails the request as the original's rejected
//!   promise does (the original's synchronous throw, which leaves its record pending, has no
//!   separate form).
//! - [`ManualPermissionBrokerOptions`] carries the clock of the timeout (`setTimeout`); the
//!   system clock when absent. `onRegistered` of the request options is called once the record
//!   is registered (the original registers synchronously inside the call).
//! - The pending map keeps JavaScript's `Map` order (`listPendingRequests`, the lookup by tool
//!   call id).
//!
//! Every expected value in the tests is pinned by the original's
//! `tests/permission-broker.test.ts` and by `lanes/t8/step4_probe.ts`.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;

use zc_contracts::errors::index::CoreErrorType;
use zc_contracts::events::session_events::PermissionDecision;
use zc_contracts::interfaces::permission_port::{
    PermissionBrokerOptionalMethod, PermissionBrokerPort, PermissionBrokerRequest,
    PermissionBrokerRequestOptions, PermissionBrokerResult,
};
use zc_contracts::interfaces::session_port::{CollaborationMode, PortError};
use zc_rt::{Clock, Latch, SystemClock};

/// `ManualPermissionBrokerOptions["onRequest"]`: told of every registered request.
pub type ManualPermissionBrokerRequestListener =
    Arc<dyn Fn(&PermissionBrokerRequest) -> Result<(), PortError> + Send + Sync>;

/// `ManualPermissionBrokerOptions`.
#[derive(Clone, Default)]
pub struct ManualPermissionBrokerOptions {
    /// `onRequest`
    pub on_request: Option<ManualPermissionBrokerRequestListener>,
    /// The clock of the request timeouts (the system clock when absent).
    pub clock: Option<Arc<dyn Clock>>,
}

/// What settles a request.
type BrokerOutcome = Result<PermissionBrokerResult, PortError>;

/// `PendingBrokerRecord`: the request and the slot its waiter reads (the original's `resolve`
/// and `reject`).
struct PendingBrokerRecord {
    request: PermissionBrokerRequest,
    slot: Arc<SettleSlot>,
}

/// The outcome of one request and the latch its waiter blocks on.
#[derive(Default)]
struct SettleSlot {
    outcome: Mutex<Option<BrokerOutcome>>,
    settled: Latch,
}

impl SettleSlot {
    fn fill(&self, outcome: BrokerOutcome) {
        *self
            .outcome
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner()) = Some(outcome);
        self.settled.set();
    }

    fn take(&self) -> Option<BrokerOutcome> {
        self.outcome
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .take()
    }
}

/// A `CoreError` of `type_` as the port's error.
fn core_error_failure(type_: CoreErrorType, message: String) -> PortError {
    PortError::Failed {
        name: type_.as_str().to_string(),
        message,
    }
}

/// `DenyPermissionBroker`.
#[derive(Debug, Clone, Copy, Default)]
pub struct DenyPermissionBroker;

impl PermissionBrokerPort for DenyPermissionBroker {
    fn request_permission(
        &self,
        request: &PermissionBrokerRequest,
        _options: &PermissionBrokerRequestOptions,
    ) -> BrokerOutcome {
        if request.mode == CollaborationMode::Guarded {
            return Err(core_error_failure(
                CoreErrorType::ConfigurationError,
                format!("No permission client configured for {}", request.tool_name),
            ));
        }
        Ok(PermissionBrokerResult {
            decision: PermissionDecision::Deny,
            reason: Some(format!(
                "No permission client configured for {}",
                request.tool_name
            )),
            preserve_reason_formatting: None,
            reason_source: None,
            modified_input: None,
            permission_updates: None,
            session_permission_updates: None,
            input_adjustments: None,
            resolved_at: Some(SystemClock::new().wall_ms()),
        })
    }
}

/// The pending requests by request id, in registration order.
#[derive(Default)]
struct PendingBrokerRecords {
    order: Vec<String>,
    records: HashMap<String, PendingBrokerRecord>,
}

impl PendingBrokerRecords {
    fn has(&self, key: &str) -> bool {
        self.records.contains_key(key)
    }

    fn set(&mut self, key: String, record: PendingBrokerRecord) {
        if self.records.insert(key.clone(), record).is_none() {
            self.order.push(key);
        }
    }

    fn delete(&mut self, key: &str) -> Option<PendingBrokerRecord> {
        let record = self.records.remove(key)?;
        self.order.retain(|candidate| candidate != key);
        Some(record)
    }

    fn values(&self) -> impl Iterator<Item = &PendingBrokerRecord> {
        self.order.iter().filter_map(|key| self.records.get(key))
    }

    /// `findPendingRecord(requestIdOrToolCallId)`: by request id, else the first by tool call id.
    fn find_pending_record(
        &self,
        request_id_or_tool_call_id: &str,
    ) -> Option<&PendingBrokerRecord> {
        if let Some(direct) = self.records.get(request_id_or_tool_call_id) {
            return Some(direct);
        }
        self.values()
            .find(|record| record.request.tool_call_id == request_id_or_tool_call_id)
    }
}

/// `ManualPermissionBroker`.
pub struct ManualPermissionBroker {
    pending: Mutex<PendingBrokerRecords>,
    options: ManualPermissionBrokerOptions,
    clock: Arc<dyn Clock>,
}

impl ManualPermissionBroker {
    /// `new ManualPermissionBroker(options)`.
    pub fn new(options: ManualPermissionBrokerOptions) -> Self {
        let clock = options
            .clock
            .clone()
            .unwrap_or_else(|| Arc::new(SystemClock::new()));
        ManualPermissionBroker {
            pending: Mutex::new(PendingBrokerRecords::default()),
            options,
            clock,
        }
    }

    fn pending(&self) -> MutexGuard<'_, PendingBrokerRecords> {
        self.pending
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    /// `settle(result)` / `fail(error)`: a result gets `resolvedAt` when it has none.
    fn stamp(&self, outcome: BrokerOutcome) -> BrokerOutcome {
        outcome.map(|mut result| {
            result
                .resolved_at
                .get_or_insert_with(|| self.clock.wall_ms());
            result
        })
    }

    /// Settles the pending record found by `request_id_or_tool_call_id`; false when none is.
    fn settle_found(&self, request_id_or_tool_call_id: &str, outcome: BrokerOutcome) -> bool {
        let outcome = self.stamp(outcome);
        let mut pending = self.pending();
        let Some(key) = pending
            .find_pending_record(request_id_or_tool_call_id)
            .map(|record| record.request.request_id.clone())
        else {
            return false;
        };
        match pending.delete(&key) {
            Some(record) => {
                record.slot.fill(outcome);
                true
            }
            None => false,
        }
    }

    /// Settles the record registered under `key` with `slot`, unless something settled it first.
    fn settle_own(&self, key: &str, slot: &Arc<SettleSlot>, outcome: BrokerOutcome) {
        let outcome = self.stamp(outcome);
        let mut pending = self.pending();
        let owned = pending
            .records
            .get(key)
            .is_some_and(|record| Arc::ptr_eq(&record.slot, slot));
        if owned && pending.delete(key).is_some() {
            slot.fill(outcome);
        }
    }

    /// `rejectPermission(requestIdOrToolCallId, error)`.
    pub fn reject_permission(&self, request_id_or_tool_call_id: &str, error: PortError) -> bool {
        self.settle_found(request_id_or_tool_call_id, Err(error))
    }

    /// `getPendingRequest(requestIdOrToolCallId)`.
    pub fn get_pending_request(
        &self,
        request_id_or_tool_call_id: &str,
    ) -> Option<PermissionBrokerRequest> {
        self.pending()
            .find_pending_record(request_id_or_tool_call_id)
            .map(|record| record.request.clone())
    }
}

impl PermissionBrokerPort for ManualPermissionBroker {
    fn implements(&self, method: PermissionBrokerOptionalMethod) -> bool {
        matches!(
            method,
            PermissionBrokerOptionalMethod::ResolvePermission
                | PermissionBrokerOptionalMethod::ListPendingRequests
        )
    }

    fn request_permission(
        &self,
        request: &PermissionBrokerRequest,
        options: &PermissionBrokerRequestOptions,
    ) -> BrokerOutcome {
        let key = request.request_id.clone();
        if self.pending().has(&key) {
            return Err(core_error_failure(
                CoreErrorType::InvalidStateTransition,
                format!("Permission request already pending: {key}"),
            ));
        }

        let signal = options.cancel.clone().unwrap_or_default();
        if let Some(reason) = signal.reason() {
            return Err(PortError::Cancelled(reason));
        }

        // The timer lives as long as this call waits (dropping it cancels it).
        let (waiter, _timer) = match options.timeout_ms {
            Some(timeout_ms) => {
                let after = Duration::from_millis(u64::try_from(timeout_ms).unwrap_or(0));
                let (waiter, timer) = signal.with_deadline(&*self.clock, after);
                (waiter, Some(timer))
            }
            None => (signal.child(), None),
        };

        let slot = Arc::new(SettleSlot::default());
        self.pending().set(
            key.clone(),
            PendingBrokerRecord {
                request: request.clone(),
                slot: Arc::clone(&slot),
            },
        );
        if let Some(on_registered) = &options.on_registered {
            on_registered();
        }

        if let Some(on_request) = &self.options.on_request
            && let Err(error) = on_request(request)
        {
            self.settle_own(&key, &slot, Err(error));
        }

        if slot.settled.wait(&waiter).is_err() {
            let error = match signal.reason() {
                Some(reason) => PortError::Cancelled(reason),
                None => core_error_failure(
                    CoreErrorType::PermissionTimeout,
                    format!(
                        "Permission request timed out after {}ms",
                        options.timeout_ms.unwrap_or(0)
                    ),
                ),
            };
            self.settle_own(&key, &slot, Err(error));
        }

        slot.take().expect(
            "invariant: a request is settled, under the pending lock, before its waiter reads it",
        )
    }

    fn resolve_permission(
        &self,
        request_id_or_tool_call_id: &str,
        result: &PermissionBrokerResult,
    ) -> bool {
        self.settle_found(request_id_or_tool_call_id, Ok(result.clone()))
    }

    fn list_pending_requests(&self) -> Vec<PermissionBrokerRequest> {
        self.pending()
            .values()
            .map(|record| record.request.clone())
            .collect()
    }
}

/// `createDenyPermissionBroker()`.
pub fn create_deny_permission_broker() -> Arc<dyn PermissionBrokerPort> {
    Arc::new(DenyPermissionBroker)
}

/// `createManualPermissionBroker(options?)`.
pub fn create_manual_permission_broker(
    options: Option<ManualPermissionBrokerOptions>,
) -> Arc<ManualPermissionBroker> {
    Arc::new(ManualPermissionBroker::new(options.unwrap_or_default()))
}

#[cfg(test)]
mod tests {
    use std::sync::mpsc;

    use serde_json::json;
    use zc_contracts::interfaces::session_port::RiskLevel;
    use zc_rt::{CancelReason, CancelToken};

    use super::*;

    fn request(
        request_id: &str,
        tool_call_id: &str,
        mode: CollaborationMode,
    ) -> PermissionBrokerRequest {
        PermissionBrokerRequest {
            approval_mode: None,
            request_id: request_id.to_string(),
            session_id: "s".to_string(),
            turn_id: None,
            trace_id: "t".to_string(),
            tool_call_id: tool_call_id.to_string(),
            tool_name: "Bash".to_string(),
            input: json!({ "command": "touch demo.txt" }),
            mode,
            rule_id: "mode.build.sideEffect".to_string(),
            reason: "Tool has side effects and requires approval".to_string(),
            risk_level: RiskLevel::Medium,
            side_effect_scope: None,
            suggested_permission_updates: None,
            options_policy: None,
            requested_at: 0,
            origin: None,
        }
    }

    fn allow(reason: Option<&str>, resolved_at: Option<i64>) -> PermissionBrokerResult {
        PermissionBrokerResult {
            decision: PermissionDecision::Allow,
            reason: reason.map(str::to_string),
            preserve_reason_formatting: None,
            reason_source: None,
            modified_input: None,
            permission_updates: None,
            session_permission_updates: None,
            input_adjustments: None,
            resolved_at,
        }
    }

    /// A broker whose `onRequest` reports each registered request id on a channel.
    fn reporting_broker() -> (Arc<ManualPermissionBroker>, mpsc::Receiver<String>) {
        let (sender, receiver) = mpsc::channel::<String>();
        let sender = Mutex::new(sender);
        let broker = create_manual_permission_broker(Some(ManualPermissionBrokerOptions {
            on_request: Some(Arc::new(move |pending: &PermissionBrokerRequest| {
                // The receiver outlives every request of a test.
                let _ = sender
                    .lock()
                    .unwrap_or_else(|poisoned| poisoned.into_inner())
                    .send(pending.request_id.clone());
                Ok(())
            })),
            clock: None,
        }));
        (broker, receiver)
    }

    fn registered(receiver: &mpsc::Receiver<String>) -> String {
        receiver
            .recv_timeout(Duration::from_secs(5))
            .expect("the request registers within 5 s")
    }

    fn ask(
        broker: &Arc<ManualPermissionBroker>,
        request: PermissionBrokerRequest,
        options: PermissionBrokerRequestOptions,
    ) -> zc_rt::registry::Handle<BrokerOutcome> {
        let broker = Arc::clone(broker);
        zc_rt::registry::spawn("permission-broker-test", move || {
            broker.request_permission(&request, &options)
        })
    }

    /// tests/permission-broker.test.ts "publishes a pending request and waits for client
    /// resolution".
    #[test]
    fn publishes_a_pending_request_and_waits_for_client_resolution() {
        let (broker, receiver) = reporting_broker();
        let pending = request("perm_test", "call_broker", CollaborationMode::Build);
        let waiting = ask(
            &broker,
            pending.clone(),
            PermissionBrokerRequestOptions::default(),
        );
        assert_eq!(registered(&receiver), "perm_test");
        assert_eq!(broker.list_pending_requests(), vec![pending.clone()]);

        let resolved = broker.resolve_permission("perm_test", &allow(Some("approved"), None));

        let result = waiting.join().expect("the waiter ends").expect("allowed");
        assert_eq!(result.decision, PermissionDecision::Allow);
        assert_eq!(result.reason.as_deref(), Some("approved"));
        assert!(result.resolved_at.is_some());
        assert!(resolved);
        assert_eq!(broker.list_pending_requests(), Vec::new());
    }

    /// tests/permission-broker.test.ts "cleans up pending requests on timeout" and
    /// lanes/t8/step4_probe.ts `timeout`.
    #[test]
    fn cleans_up_pending_requests_on_timeout() {
        let broker = create_manual_permission_broker(None);
        let outcome = broker.request_permission(
            &request("perm_test", "call_broker", CollaborationMode::Build),
            &PermissionBrokerRequestOptions {
                timeout_ms: Some(1),
                ..PermissionBrokerRequestOptions::default()
            },
        );
        assert_eq!(
            outcome,
            Err(PortError::Failed {
                name: "permission_timeout".to_string(),
                message: "Permission request timed out after 1ms".to_string(),
            })
        );
        assert_eq!(broker.list_pending_requests(), Vec::new());
    }

    /// tests/permission-broker.test.ts "cleans up pending requests on cancellation".
    #[test]
    fn cleans_up_pending_requests_on_cancellation() {
        let (broker, receiver) = reporting_broker();
        let cancel = CancelToken::new();
        let waiting = ask(
            &broker,
            request("perm_test", "call_broker", CollaborationMode::Build),
            PermissionBrokerRequestOptions {
                cancel: Some(cancel.clone()),
                ..PermissionBrokerRequestOptions::default()
            },
        );
        registered(&receiver);

        cancel.cancel(CancelReason::User);

        assert_eq!(
            waiting.join().expect("the waiter ends"),
            Err(PortError::Cancelled(CancelReason::User))
        );
        assert_eq!(broker.list_pending_requests(), Vec::new());
    }

    /// lanes/t8/step4_probe.ts `deny`, `deny_guarded`.
    #[test]
    fn the_deny_broker_denies_as_the_original_does() {
        let broker = create_deny_permission_broker();
        let options = PermissionBrokerRequestOptions::default();
        let denied = broker
            .request_permission(&request("p1", "c1", CollaborationMode::Build), &options)
            .expect("a denial");
        assert_eq!(denied.decision, PermissionDecision::Deny);
        assert_eq!(
            denied.reason.as_deref(),
            Some("No permission client configured for Bash")
        );
        assert!(denied.resolved_at.is_some());
        assert_eq!(
            broker.request_permission(&request("p1", "c1", CollaborationMode::Guarded), &options),
            Err(PortError::Failed {
                name: "configuration_error".to_string(),
                message: "No permission client configured for Bash".to_string(),
            })
        );
        assert!(!broker.implements(PermissionBrokerOptionalMethod::ResolvePermission));
    }

    /// lanes/t8/step4_probe.ts `duplicate` to `list_end`.
    #[test]
    fn pending_requests_are_found_resolved_and_rejected_as_the_original_does() {
        let (broker, receiver) = reporting_broker();
        let options = PermissionBrokerRequestOptions::default();
        let first = ask(
            &broker,
            request("p1", "c1", CollaborationMode::Build),
            options.clone(),
        );
        assert_eq!(registered(&receiver), "p1");
        let second = ask(
            &broker,
            request("p2", "c2", CollaborationMode::Build),
            options.clone(),
        );
        assert_eq!(registered(&receiver), "p2");

        assert_eq!(
            broker.request_permission(&request("p1", "c9", CollaborationMode::Build), &options),
            Err(PortError::Failed {
                name: "invalid_state_transition".to_string(),
                message: "Permission request already pending: p1".to_string(),
            })
        );
        let ids: Vec<String> = broker
            .list_pending_requests()
            .into_iter()
            .map(|pending| pending.request_id)
            .collect();
        assert_eq!(ids, ["p1", "p2"]);
        assert_eq!(
            broker
                .get_pending_request("c2")
                .map(|pending| pending.request_id),
            Some("p2".to_string())
        );
        assert!(broker.resolve_permission("c2", &allow(None, Some(5))));
        let resolved = second.join().expect("the waiter ends").expect("allowed");
        assert_eq!(resolved.decision, PermissionDecision::Allow);
        assert_eq!(resolved.resolved_at, Some(5));
        assert!(!broker.resolve_permission("nope", &allow(None, None)));
        assert!(broker.reject_permission("p1", PortError::failed("client gone")));
        assert_eq!(
            first.join().expect("the waiter ends"),
            Err(PortError::failed("client gone"))
        );
        assert_eq!(broker.list_pending_requests(), Vec::new());
        assert!(broker.implements(PermissionBrokerOptionalMethod::ListPendingRequests));
    }
}
