//! Port of `apps/zcode-cli/packages/bootstrap/src/app/workspace-hook-review-telemetry.ts` (123 lines):
//! what a review of the workspace's hooks writes into the log.
//!
//! Every method writes one line. The admission is asked for its snapshot anew at each call, also
//! when there is no logger, as in the original.
//!
//! The rows are lanes/t23/hook_review_telemetry_probe.out, recorded under node v26.15.0 (24.14.0,
//! which the original's package names, is not measured).

use std::sync::Arc;

use zc_contracts::hooks::workspace_hook_trust::WorkspaceHookReasonCode;
use zc_contracts::logging::logger::Logger;
use zc_core::hooks::workspace_hook_review_flow::WorkspaceHookReviewTarget;
use zc_core::hooks::workspace_hook_runtime_admission::WorkspaceHookRuntimeAdmissionPort;
use zc_core::hooks::workspace_hook_telemetry::{
    WorkspaceHookTelemetryEvent, WorkspaceHookTelemetryFields, emit_workspace_hook_telemetry,
};
use zc_shared::zcode_protocol_v4::workspace_hook_review::{
    WorkspaceHookReviewAction, WorkspaceHookReviewDecision, WorkspaceHookReviewRequestPayload,
};

/// The parameter `counts` of [`WorkspaceHookReviewTelemetry::decision_accepted`].
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct WorkspaceHookDecisionCounts {
    /// How many trust records were written.
    pub granted_record_count: Option<i64>,
    /// How many hooks of the request were switched on.
    pub request_enabled_count: Option<i64>,
}

/// `WorkspaceHookReviewTelemetry`.
pub struct WorkspaceHookReviewTelemetry {
    admission: Arc<dyn WorkspaceHookRuntimeAdmissionPort>,
    logger: Option<Arc<dyn Logger>>,
}

impl WorkspaceHookReviewTelemetry {
    /// The telemetry of the reviews that `admission` waits for.
    pub fn new(
        admission: Arc<dyn WorkspaceHookRuntimeAdmissionPort>,
        logger: Option<Arc<dyn Logger>>,
    ) -> Self {
        Self { admission, logger }
    }

    /// `requestCreated(request)`. The two counts diagnose how many trust records reach the disk:
    /// beside the number that was granted they show a silent loss.
    pub fn request_created(&self, request: &WorkspaceHookReviewRequestPayload) {
        let enabled = request.items.iter().filter(|item| item.configured_enabled);
        self.emit(
            WorkspaceHookTelemetryEvent::ReviewRequestCreated,
            WorkspaceHookTelemetryFields {
                bundle_digest: Some(request.bundle_digest.clone()),
                generation: Some(logged_generation(request.generation)),
                request_item_count: Some(request.items.len() as i64),
                request_enabled_count: Some(enabled.count() as i64),
                ..Default::default()
            },
        );
    }

    /// `timeout(request)`.
    pub fn timeout(&self, request: &WorkspaceHookReviewRequestPayload) {
        self.emit(
            WorkspaceHookTelemetryEvent::ReviewTimeout,
            WorkspaceHookTelemetryFields {
                bundle_digest: Some(request.bundle_digest.clone()),
                generation: Some(logged_generation(request.generation)),
                reason_code: Some(WorkspaceHookReasonCode::InteractionTimeout),
                ..Default::default()
            },
        );
    }

    /// `responseRejected(target, reasonCode)`.
    pub fn response_rejected(
        &self,
        target: &WorkspaceHookReviewTarget,
        reason_code: WorkspaceHookReasonCode,
    ) {
        let event = match reason_code {
            WorkspaceHookReasonCode::ReviewSuperseded => WorkspaceHookTelemetryEvent::StaleResponse,
            _ => WorkspaceHookTelemetryEvent::SnapshotMismatch,
        };
        self.emit(
            event,
            WorkspaceHookTelemetryFields {
                bundle_digest: Some(target.bundle_digest.clone()),
                reason_code: Some(reason_code),
                ..Default::default()
            },
        );
    }

    /// `decisionAccepted(target, decision, counts?)`. It is written only after the decision was
    /// applied, so no other field shows "accepted, but fewer written": a granted number that does
    /// not agree with the number switched on is that silent loss.
    pub fn decision_accepted(
        &self,
        target: &WorkspaceHookReviewTarget,
        decision: &WorkspaceHookReviewDecision,
        counts: Option<WorkspaceHookDecisionCounts>,
    ) {
        let action = match decision.action {
            WorkspaceHookReviewAction::TrustSelected => "trust_selected",
        };
        let counts = counts.unwrap_or_default();
        self.emit(
            WorkspaceHookTelemetryEvent::TrustSelected,
            WorkspaceHookTelemetryFields {
                action: Some(action.to_string()),
                bundle_digest: Some(target.bundle_digest.clone()),
                generation: Some(logged_generation(target.generation)),
                granted_record_count: counts.granted_record_count,
                request_enabled_count: counts.request_enabled_count,
                ..Default::default()
            },
        );
    }

    /// `revoked(bundleDigest, revokedCount)`: whether a revoke succeeded and how many it took back
    /// must both be visible, or a fault cannot be traced.
    pub fn revoked(&self, bundle_digest: &str, revoked_count: i64) {
        self.emit(
            WorkspaceHookTelemetryEvent::Revoked,
            WorkspaceHookTelemetryFields {
                bundle_digest: Some(bundle_digest.to_string()),
                reason_code: Some(WorkspaceHookReasonCode::Revoked),
                revoked_count: Some(revoked_count),
                ..Default::default()
            },
        );
    }

    /// `trustStoreFailure(bundleDigest, errorMessage?)`. Applying a decision also fails for reasons
    /// that are not the store's (an unknown review item, an error inside the coordinator). All of
    /// them have the reason code of the store, since a new one needs a review of the contracts;
    /// the message leads back to the real cause. An empty message is left out.
    pub fn trust_store_failure(&self, bundle_digest: &str, error_message: Option<&str>) {
        self.emit(
            WorkspaceHookTelemetryEvent::TrustStoreFailure,
            WorkspaceHookTelemetryFields {
                bundle_digest: Some(bundle_digest.to_string()),
                reason_code: Some(WorkspaceHookReasonCode::TrustStoreCorrupt),
                error_message: error_message.map(str::to_string),
                ..Default::default()
            },
        );
    }

    /// `toggleFailure(bundleDigest, reasonCode, errorMessage?)`. The reason code is that of the
    /// mutation's error. A mismatch has an event of its own and so has a failed rebuild; every
    /// other failure is a `toggle_failure`, so that a failure before the write is not blamed on
    /// the rebuild. An empty message is left out.
    pub fn toggle_failure(
        &self,
        bundle_digest: &str,
        reason_code: WorkspaceHookReasonCode,
        error_message: Option<&str>,
    ) {
        let event = match reason_code {
            WorkspaceHookReasonCode::SnapshotMismatch => {
                WorkspaceHookTelemetryEvent::SnapshotMismatch
            }
            WorkspaceHookReasonCode::ConfigRebuildFailed => {
                WorkspaceHookTelemetryEvent::ConfigRebuildFailure
            }
            _ => WorkspaceHookTelemetryEvent::ToggleFailure,
        };
        self.emit(
            event,
            WorkspaceHookTelemetryFields {
                bundle_digest: Some(bundle_digest.to_string()),
                reason_code: Some(reason_code),
                error_message: error_message.map(str::to_string),
                ..Default::default()
            },
        );
    }

    /// `superseded(request)`.
    pub fn superseded(&self, request: &WorkspaceHookReviewRequestPayload) {
        self.emit(
            WorkspaceHookTelemetryEvent::ReviewSuperseded,
            WorkspaceHookTelemetryFields {
                bundle_digest: Some(request.bundle_digest.clone()),
                generation: Some(logged_generation(request.generation)),
                reason_code: Some(WorkspaceHookReasonCode::ReviewSuperseded),
                ..Default::default()
            },
        );
    }

    /// `emit(event, fields)`: adds the workspace of the admission's present snapshot.
    fn emit(&self, event: WorkspaceHookTelemetryEvent, fields: WorkspaceHookTelemetryFields) {
        let fields = WorkspaceHookTelemetryFields {
            workspace_identity: Some(self.admission.get_current_snapshot().workspace_identity),
            ..fields
        };
        emit_workspace_hook_telemetry(self.logger.as_deref(), event, Some(&fields));
    }
}

/// The generation as the log's fields hold it. A value above `i64::MAX` is written as `i64::MAX`:
/// it neither panics nor wraps into a negative number. The original has one floating point number
/// in both places, which there stands for the nearest number it can hold and stays positive. No
/// review comes near it: generations count up from 1, and the protocol takes safe integers only.
fn logged_generation(generation: u64) -> i64 {
    i64::try_from(generation).unwrap_or(i64::MAX)
}

#[cfg(test)]
mod tests {
    use std::sync::Mutex;

    use serde_json::{Value, json};
    use zc_contracts::errors::index::ContractsError;
    use zc_contracts::hooks::workspace_hook_trust::WorkspaceHookBundleSnapshot;
    use zc_core::hooks::workspace_hook_runtime_admission::{
        WorkspaceHookActivationSource, WorkspaceHookDispatchDecision, WorkspaceHookDispatchInput,
    };
    use zc_json::stringify::to_string;
    use zc_rt::{CancelReason, CancelToken};

    use super::*;
    use crate::startup_logging::tests::Recorder;

    /// The admission of the probe: its n-th snapshot is of the workspace `local:/w<n>`.
    #[derive(Default)]
    struct Admission(Mutex<u64>);

    impl WorkspaceHookRuntimeAdmissionPort for Admission {
        fn activate(
            &self,
            _: WorkspaceHookActivationSource,
            _: Option<&CancelToken>,
        ) -> Result<(), CancelReason> {
            unreachable!("the telemetry activates nothing")
        }
        fn evaluate_dispatch(
            &self,
            _: &WorkspaceHookDispatchInput,
        ) -> Result<WorkspaceHookDispatchDecision, ContractsError> {
            unreachable!("the telemetry dispatches nothing")
        }
        fn get_current_snapshot(&self) -> WorkspaceHookBundleSnapshot {
            let mut calls = self.0.lock().expect("the calls");
            *calls += 1;
            read(&json!({
                "schemaVersion": 1, "workspaceIdentity": format!("local:/w{calls}"),
                "discoveredAt": "2026-08-06T00:00:00.000Z", "sourceFiles": [], "hooks": [],
                "digestAlgorithm": "sha256", "bundleDigest": "b".repeat(64),
            }))
        }
        fn replace_snapshot(&self, _: WorkspaceHookBundleSnapshot) -> Result<(), ContractsError> {
            unreachable!("the telemetry replaces nothing")
        }
        fn invalidate(&self, _: WorkspaceHookReasonCode) {
            unreachable!("the telemetry invalidates nothing")
        }
    }

    fn read<T: serde::de::DeserializeOwned>(value: &Value) -> T {
        serde_json::from_value(value.clone()).expect("the type")
    }

    fn call(telemetry: &WorkspaceHookReviewTelemetry, method: &str, args: &Value) {
        let text = |index: usize| args[index].as_str();
        let digest = text(0).unwrap_or_default();
        match method {
            "requestCreated" => telemetry.request_created(&read(&args[0])),
            "timeout" => telemetry.timeout(&read(&args[0])),
            "superseded" => telemetry.superseded(&read(&args[0])),
            "responseRejected" => telemetry.response_rejected(&read(&args[0]), read(&args[1])),
            "decisionAccepted" => {
                let count = |member: &str| args[2][member].as_i64();
                let counts = args[2].is_object().then(|| WorkspaceHookDecisionCounts {
                    granted_record_count: count("grantedRecordCount"),
                    request_enabled_count: count("requestEnabledCount"),
                });
                telemetry.decision_accepted(&read(&args[0]), &read(&args[1]), counts);
            }
            "revoked" => telemetry.revoked(digest, read(&args[1])),
            "trustStoreFailure" => telemetry.trust_store_failure(digest, text(1)),
            "toggleFailure" => telemetry.toggle_failure(digest, read(&args[1]), text(2)),
            _ => unreachable!("the telemetry has no {method}"),
        }
    }

    /// lanes/t23/hook_review_telemetry_probe.out: the 8 methods of the original in 37 cases, the
    /// order of the members of a line included.
    #[test]
    fn the_lines_are_those_of_the_original() {
        let record = include_str!("../../../../lanes/t23/hook_review_telemetry_probe.out");
        let (mut asked, mut wrong) = (0, Vec::new());
        for line in record.lines() {
            let row: Value = serde_json::from_str(line).expect("a row");
            let admission = Arc::new(Admission::default());
            let recorder = Arc::new(Recorder::default());
            let logger = (row["logger"] == true).then(|| recorder.clone() as Arc<dyn Logger>);
            let telemetry = WorkspaceHookReviewTelemetry::new(admission.clone(), logger);
            for made in row["calls"].as_array().expect("the calls") {
                let method = made["method"].as_str().expect("a method");
                call(&telemetry, method, &made["args"]);
            }
            let expected = row["lines"].as_array().expect("the lines").iter();
            let expected =
                expected.map(|line| json!([line["level"], line["message"], line["context"]]));
            let got = Value::Array(recorder.0.lock().expect("the lines").clone());
            asked += 1;
            if to_string(&got) != to_string(&Value::Array(expected.collect())) {
                wrong.push(format!("{}: lines", row["case"]));
            }
            if row["snapshotCalls"] != *admission.0.lock().expect("the calls") {
                wrong.push(format!("{}: snapshotCalls", row["case"]));
            }
        }
        let first = &wrong[..wrong.len().min(5)];
        assert!(wrong.is_empty(), "{} in {asked}: {first:?}", wrong.len());
        assert_eq!(asked, 37);
    }

    /// The port's own: the largest number of the request's type is written, not wrapped.
    #[test]
    fn a_generation_beyond_the_field_stays_positive() {
        assert_eq!(logged_generation(3), 3);
        assert_eq!(logged_generation(u64::MAX), i64::MAX);
    }
}
