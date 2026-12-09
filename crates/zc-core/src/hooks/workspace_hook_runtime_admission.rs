//! Port of `apps/zcode-cli/packages/core/src/hooks/workspace-hook-runtime-admission.ts` (330
//! lines): the runtime admission of workspace hooks (which declarations of the current bundle
//! snapshot may run).
//!
//! Differences (docs/PORTING.md section 5; lanes/t5/STATUS.md section 2):
//! - The mutable fields live in one mutex; every stretch of a method between two awaits is one
//!   critical section. The logger and `onAdmissionStateChanged` are called after the lock is
//!   released, in the order the TypeScript calls them (each critical section collects them as
//!   effects). The coordinator is called inside the critical section (it is synchronous in the
//!   TypeScript and never calls back into the admission).
//! - `ready: Promise<void>` is [`WorkspaceHookAdmissionReady`], a blocking wait for the trust
//!   store bootstrap that returns `Err` with the rejection, and returns promptly once the given
//!   token fires. `signal?: AbortSignal` stays an `Option<&CancelToken>` because
//!   `waitForWorkspaceHookAdmission` tests for its absence.
//! - `activate` rejects only with the abort reason (`signal.reason ?? error`; a Rust token always
//!   has a reason), so its error is the [`CancelReason`].
//! - `evaluateDispatch` and `replaceSnapshot` can throw in the TypeScript (the coordinator's
//!   schema parse; the cross-identity invariant), so they return `Result<_, ContractsError>`.
//! - `getCurrentSnapshot` returns a clone of the snapshot.
//! - The union `WorkspaceHookDispatchDecision` is an enum.

use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex, MutexGuard};

use serde::Serialize;
use zc_contracts::errors::index::ContractsError;
use zc_contracts::hooks::workspace_hook_trust::{
    WorkspaceHookAdmissionClass, WorkspaceHookBundleSnapshot, WorkspaceHookReasonCode,
    WorkspaceHookSecurityRevision,
};
use zc_contracts::logging::logger::Logger;
use zc_rt::{CancelReason, CancelToken};

use super::workspace_hook_telemetry::{
    WorkspaceHookTelemetryEvent, WorkspaceHookTelemetryFields, emit_workspace_hook_telemetry,
};
use super::workspace_hook_trust_coordinator::WorkspaceHookTrustCoordinator;
use super::workspace_hook_trust_types::WorkspaceHookSnapshotEvaluation;

/// `WorkspaceHookActivationSource`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum WorkspaceHookActivationSource {
    /// `startup`
    Startup,
    /// `resume`
    Resume,
    /// `clear`
    Clear,
    /// `compact`
    Compact,
}

impl WorkspaceHookActivationSource {
    /// The wire value.
    pub const fn as_str(self) -> &'static str {
        match self {
            WorkspaceHookActivationSource::Startup => "startup",
            WorkspaceHookActivationSource::Resume => "resume",
            WorkspaceHookActivationSource::Clear => "clear",
            WorkspaceHookActivationSource::Compact => "compact",
        }
    }
}

/// `WorkspaceHookDispatchInput`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WorkspaceHookDispatchInput {
    /// Compatibility assertion for callers that hold a bundle target. Runtime registrations omit
    /// it.
    pub bundle_digest: Option<String>,
    /// The declaration digest.
    pub hook_declaration_digest: String,
    /// The review item.
    pub review_item_id: String,
}

/// `WorkspaceHookDispatchDecision`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum WorkspaceHookDispatchDecision {
    /// `{ allowed: true }`
    Allowed,
    /// `{ allowed: false, reasonCode, skipLifecycle? }`
    Denied {
        /// Why.
        reason_code: WorkspaceHookReasonCode,
        /// The declaration is configured off: no lifecycle events at all.
        skip_lifecycle: Option<bool>,
    },
}

/// `WorkspaceHookAdmissionState`: the soft gate reports the pending state through this after
/// the admission evaluated. `pending_count` = declarations with `configuredEnabled` and
/// `admissionClass === "pending"`; 0 is reported too (the projection clears its banner).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkspaceHookAdmissionState {
    /// The pending declarations.
    pub pending_count: usize,
    /// The bundle digest of the current snapshot.
    pub bundle_digest: String,
    /// The workspace.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub workspace_identity: Option<String>,
}

/// `WorkspaceHookAdmissionStateCallback`.
pub type WorkspaceHookAdmissionStateCallback =
    Arc<dyn Fn(&WorkspaceHookAdmissionState) + Send + Sync>;

/// `ready: Promise<void>`: blocks until the trust store bootstrap settles; `Err` carries the
/// rejection's message. It must return promptly (with any `Err`) once the token fires.
pub type WorkspaceHookAdmissionReady =
    Arc<dyn Fn(&CancelToken) -> Result<(), String> + Send + Sync>;

/// `WorkspaceHookRuntimeAdmissionPort`.
pub trait WorkspaceHookRuntimeAdmissionPort: Send + Sync {
    /// `activate(source, signal?)`.
    fn activate(
        &self,
        source: WorkspaceHookActivationSource,
        signal: Option<&CancelToken>,
    ) -> Result<(), CancelReason>;
    /// `evaluateDispatch(input)`.
    fn evaluate_dispatch(
        &self,
        input: &WorkspaceHookDispatchInput,
    ) -> Result<WorkspaceHookDispatchDecision, ContractsError>;
    /// `getCurrentSnapshot()`.
    fn get_current_snapshot(&self) -> WorkspaceHookBundleSnapshot;
    /// `replaceSnapshot(snapshot)`.
    fn replace_snapshot(&self, snapshot: WorkspaceHookBundleSnapshot)
    -> Result<(), ContractsError>;
    /// `invalidate(reasonCode)`.
    fn invalidate(&self, reason_code: WorkspaceHookReasonCode);
}

/// `WorkspaceHookRuntimeAdmissionOptions`.
#[derive(Clone)]
pub struct WorkspaceHookRuntimeAdmissionOptions {
    /// The trust coordinator.
    pub coordinator: Arc<WorkspaceHookTrustCoordinator>,
    /// Whether workspace hooks are enabled (default true).
    pub enabled: Option<bool>,
    /// The logger of the telemetry records.
    pub logger: Option<Arc<dyn Logger>>,
    /// The trust store bootstrap.
    pub ready: WorkspaceHookAdmissionReady,
    /// Soft gate: called after `activate()` evaluated, with the pending state.
    pub on_admission_state_changed: Option<WorkspaceHookAdmissionStateCallback>,
    /// The bundle snapshot.
    pub snapshot: WorkspaceHookBundleSnapshot,
}

struct AdmissionState {
    snapshot: WorkspaceHookBundleSnapshot,
    entries_by_review_item_id: HashMap<String, String>,
    evaluation: Option<WorkspaceHookSnapshotEvaluation>,
    validated_revision: Option<WorkspaceHookSecurityRevision>,
    invalidated_reason: Option<WorkspaceHookReasonCode>,
    emitted_telemetry: HashSet<String>,
    activated: bool,
    bootstrap_failed: bool,
}

/// A call the TypeScript makes inside a method, run after the lock is released.
enum Effect {
    Telemetry(WorkspaceHookTelemetryEvent, WorkspaceHookTelemetryFields),
    AdmissionState(WorkspaceHookAdmissionState),
}

/// `WorkspaceHookRuntimeAdmission`.
pub struct WorkspaceHookRuntimeAdmission {
    coordinator: Arc<WorkspaceHookTrustCoordinator>,
    enabled: bool,
    logger: Option<Arc<dyn Logger>>,
    ready: WorkspaceHookAdmissionReady,
    on_admission_state_changed: Option<WorkspaceHookAdmissionStateCallback>,
    state: Mutex<AdmissionState>,
}

impl WorkspaceHookRuntimeAdmission {
    /// `new WorkspaceHookRuntimeAdmission(options)`.
    pub fn new(options: WorkspaceHookRuntimeAdmissionOptions) -> Self {
        let mut state = AdmissionState {
            snapshot: options.snapshot,
            entries_by_review_item_id: HashMap::new(),
            evaluation: None,
            validated_revision: None,
            invalidated_reason: None,
            emitted_telemetry: HashSet::new(),
            activated: false,
            bootstrap_failed: false,
        };
        let snapshot = state.snapshot.clone();
        state.index_snapshot(&snapshot);
        WorkspaceHookRuntimeAdmission {
            coordinator: options.coordinator,
            enabled: options.enabled.unwrap_or(true),
            logger: options.logger,
            ready: options.ready,
            on_admission_state_changed: options.on_admission_state_changed,
            state: Mutex::new(state),
        }
    }

    fn lock(&self) -> MutexGuard<'_, AdmissionState> {
        self.state
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    fn run_effects(&self, effects: Vec<Effect>) {
        for effect in effects {
            match effect {
                Effect::Telemetry(event, fields) => {
                    emit_workspace_hook_telemetry(self.logger.as_deref(), event, Some(&fields));
                }
                Effect::AdmissionState(state) => {
                    if let Some(callback) = &self.on_admission_state_changed {
                        callback(&state);
                    }
                }
            }
        }
    }

    /// Soft gate: reports the pending state. `pendingCount` = `configuredEnabled &&
    /// admissionClass === "pending"`.
    fn emit_admission_state(&self, state: &AdmissionState, effects: &mut Vec<Effect>) {
        if self.on_admission_state_changed.is_none() {
            return;
        }
        let pending_count = state.evaluation.as_ref().map_or(0, |evaluation| {
            evaluation
                .items
                .iter()
                .filter(|item| {
                    item.configured_enabled
                        && item.admission_class == WorkspaceHookAdmissionClass::Pending
                })
                .count()
        });
        let workspace_identity = &state.snapshot.workspace_identity;
        effects.push(Effect::AdmissionState(WorkspaceHookAdmissionState {
            pending_count,
            bundle_digest: state.snapshot.bundle_digest.clone(),
            workspace_identity: (!workspace_identity.is_empty())
                .then(|| workspace_identity.clone()),
        }));
    }

    fn refresh_evaluation(&self, state: &mut AdmissionState) -> Result<(), ContractsError> {
        if !self.enabled || state.bootstrap_failed || state.invalidated_reason.is_some() {
            return Ok(());
        }
        let evaluation = self.coordinator.evaluate_snapshot(&state.snapshot)?;
        state.validated_revision = Some(evaluation.security_revision.clone());
        state.evaluation = Some(evaluation);
        Ok(())
    }

    /// `refreshEvaluation` calls `coordinator.evaluateSnapshot`, which throws when the persistent
    /// state is malformed (a zod parse failure). That error must not bubble out of activate into
    /// runSessionStartHooks and the whole turn, failing user and plugin hooks as well and
    /// retrying every turn ("the main task and hooks of other sources can go on").
    ///
    /// The evaluateDispatch path is already guarded by resolveHookRunAdmission's try/catch;
    /// activate needs the same guard: on a failure `bootstrapFailed` is set (fail closed), so
    /// evaluateDispatch answers `workspace_hooks_trust_store_corrupt` and refreshEvaluation is
    /// short-circuited from then on. The turn goes on; non-workspace hooks are not affected.
    fn safe_refresh_evaluation(&self, state: &mut AdmissionState) {
        if !self.enabled || state.bootstrap_failed || state.invalidated_reason.is_some() {
            return;
        }
        if self.refresh_evaluation(state).is_err() {
            state.bootstrap_failed = true;
            state.evaluation = None;
            state.validated_revision = None;
        }
    }
}

impl AdmissionState {
    fn index_snapshot(&mut self, snapshot: &WorkspaceHookBundleSnapshot) {
        for entry in &snapshot.hooks {
            self.entries_by_review_item_id.insert(
                entry.review_item_id.clone(),
                entry.hook_declaration_digest.clone(),
            );
        }
    }

    fn matches_snapshot(&self, input: &WorkspaceHookDispatchInput) -> bool {
        input
            .bundle_digest
            .as_ref()
            .is_none_or(|bundle_digest| *bundle_digest == self.snapshot.bundle_digest)
            && self.entries_by_review_item_id.get(&input.review_item_id)
                == Some(&input.hook_declaration_digest)
    }

    fn emit_telemetry_once(
        &mut self,
        event: WorkspaceHookTelemetryEvent,
        fields: WorkspaceHookTelemetryFields,
        effects: &mut Vec<Effect>,
    ) {
        let key = [
            event.as_str().to_string(),
            fields
                .reason_code
                .map(|code| code.as_str().to_string())
                .unwrap_or_default(),
            fields.bundle_digest.clone().unwrap_or_default(),
            fields.declaration_digest.clone().unwrap_or_default(),
            fields.source.clone().unwrap_or_default(),
        ]
        .join(":");
        if self.emitted_telemetry.contains(&key) {
            return;
        }
        self.emitted_telemetry.insert(key);
        effects.push(Effect::Telemetry(event, fields));
    }
}

impl WorkspaceHookRuntimeAdmissionPort for WorkspaceHookRuntimeAdmission {
    fn activate(
        &self,
        source: WorkspaceHookActivationSource,
        signal: Option<&CancelToken>,
    ) -> Result<(), CancelReason> {
        if let Some(reason) = signal.and_then(CancelToken::reason) {
            return Err(reason);
        }
        if !self.enabled {
            let mut effects = Vec::new();
            {
                let mut state = self.lock();
                if !state.activated {
                    state.activated = true;
                    let workspace_identity = state.snapshot.workspace_identity.clone();
                    state.emit_telemetry_once(
                        WorkspaceHookTelemetryEvent::FeatureDisabled,
                        WorkspaceHookTelemetryFields {
                            workspace_identity: Some(workspace_identity),
                            reason_code: Some(WorkspaceHookReasonCode::FeatureDisabled),
                            source: Some(source.as_str().to_string()),
                            ..WorkspaceHookTelemetryFields::default()
                        },
                        &mut effects,
                    );
                    // With the feature off pendingCount is 0: report the cleared state.
                    self.emit_admission_state(&state, &mut effects);
                }
            }
            self.run_effects(effects);
            return Ok(());
        }
        let activated = self.lock().activated;
        if !activated {
            let waited = wait_for_workspace_hook_admission(&self.ready, signal);
            let mut state = self.lock();
            if waited.is_err() {
                if let Some(reason) = signal.and_then(CancelToken::reason) {
                    return Err(reason);
                }
                // A failed trust store bootstrap must not widen what runs; the main task and
                // hooks of other sources can go on.
                state.bootstrap_failed = true;
            }
            state.activated = true;
        }
        let mut effects = Vec::new();
        {
            let mut state = self.lock();
            self.safe_refresh_evaluation(&mut state);
            // Soft gate: no wait for the review; report the pending state for the projection.
            self.emit_admission_state(&state, &mut effects);
        }
        self.run_effects(effects);
        Ok(())
    }

    fn evaluate_dispatch(
        &self,
        input: &WorkspaceHookDispatchInput,
    ) -> Result<WorkspaceHookDispatchDecision, ContractsError> {
        let mut effects = Vec::new();
        let decision = self.evaluate_dispatch_locked(input, &mut effects);
        self.run_effects(effects);
        decision
    }

    fn get_current_snapshot(&self) -> WorkspaceHookBundleSnapshot {
        self.lock().snapshot.clone()
    }

    fn replace_snapshot(
        &self,
        snapshot: WorkspaceHookBundleSnapshot,
    ) -> Result<(), ContractsError> {
        let mut effects = Vec::new();
        let result = {
            let mut state = self.lock();
            if snapshot.workspace_identity != state.snapshot.workspace_identity {
                // Invariant: a caller may replace the current snapshot only with one of the same
                // workspace identity. Replacing across identities means the caller confused
                // workspace boundaries: a programming error, not a runtime condition, so it
                // fails loudly instead of a silent no-op or a soft result. The caller must
                // (1) commit its own writes before the call (this runtime does not roll back
                // external writes) and (2) catch this error, which must not bubble to the turn.
                // The only caller today: the toggle path of workspace-hook-review-controller.ts,
                // whose writeCommitted logic meets both. A new caller must handle this error at
                // its call site.
                return Err(ContractsError::Failed(
                    "Cannot replace a Workspace Hook snapshot across workspace identities"
                        .to_string(),
                ));
            }
            state.snapshot = snapshot.clone();
            state.entries_by_review_item_id.clear();
            state.index_snapshot(&snapshot);
            state.evaluation = None;
            state.validated_revision = None;
            state.invalidated_reason = None;
            if state.activated {
                let refreshed = self.refresh_evaluation(&mut state);
                if refreshed.is_ok() {
                    self.emit_admission_state(&state, &mut effects);
                }
                refreshed
            } else {
                Ok(())
            }
        };
        self.run_effects(effects);
        result
    }

    fn invalidate(&self, reason_code: WorkspaceHookReasonCode) {
        let mut state = self.lock();
        state.invalidated_reason = Some(reason_code);
        state.evaluation = None;
        state.validated_revision = None;
    }
}

impl WorkspaceHookRuntimeAdmission {
    fn evaluate_dispatch_locked(
        &self,
        input: &WorkspaceHookDispatchInput,
        effects: &mut Vec<Effect>,
    ) -> Result<WorkspaceHookDispatchDecision, ContractsError> {
        let mut state = self.lock();
        let denied = |reason_code| WorkspaceHookDispatchDecision::Denied {
            reason_code,
            skip_lifecycle: None,
        };
        if !state.matches_snapshot(input) {
            let workspace_identity = state.snapshot.workspace_identity.clone();
            state.emit_telemetry_once(
                WorkspaceHookTelemetryEvent::SnapshotMismatch,
                WorkspaceHookTelemetryFields {
                    workspace_identity: Some(workspace_identity),
                    reason_code: Some(WorkspaceHookReasonCode::SnapshotMismatch),
                    bundle_digest: input.bundle_digest.clone(),
                    declaration_digest: Some(input.hook_declaration_digest.clone()),
                    ..WorkspaceHookTelemetryFields::default()
                },
                effects,
            );
            return Ok(denied(WorkspaceHookReasonCode::SnapshotMismatch));
        }
        if let Some(reason_code) = state.invalidated_reason {
            return Ok(denied(reason_code));
        }
        if !state.activated {
            return Ok(denied(WorkspaceHookReasonCode::PendingTrust));
        }
        if !self.enabled {
            return Ok(denied(WorkspaceHookReasonCode::FeatureDisabled));
        }
        if state.bootstrap_failed {
            let workspace_identity = state.snapshot.workspace_identity.clone();
            state.emit_telemetry_once(
                WorkspaceHookTelemetryEvent::TrustStoreFailure,
                WorkspaceHookTelemetryFields {
                    workspace_identity: Some(workspace_identity),
                    reason_code: Some(WorkspaceHookReasonCode::TrustStoreCorrupt),
                    ..WorkspaceHookTelemetryFields::default()
                },
                effects,
            );
            return Ok(denied(WorkspaceHookReasonCode::TrustStoreCorrupt));
        }
        let revision_valid = state.validated_revision.as_ref().is_some_and(|revision| {
            self.coordinator
                .validate_security_revision(&state.snapshot.workspace_identity, revision)
        });
        if !revision_valid {
            // The lazy refresh once updated only the evaluation and forgot the admission state:
            // after an external trust store write (a Settings pretrust) bumped the revision, the
            // banner's pendingCount kept its old value until the next activate. After a refresh
            // it must be sent again (0 too, to clear the banner).
            self.refresh_evaluation(&mut state)?;
            self.emit_admission_state(&state, effects);
        }
        let item = state.evaluation.as_ref().and_then(|evaluation| {
            evaluation
                .items
                .iter()
                .find(|candidate| candidate.review_item_id == input.review_item_id)
                .cloned()
        });
        let item = match item {
            Some(item)
                if item.hook_declaration_digest.as_deref()
                    == Some(input.hook_declaration_digest.as_str()) =>
            {
                item
            }
            _ => {
                let workspace_identity = state.snapshot.workspace_identity.clone();
                let bundle_digest = state.snapshot.bundle_digest.clone();
                state.emit_telemetry_once(
                    WorkspaceHookTelemetryEvent::SnapshotMismatch,
                    WorkspaceHookTelemetryFields {
                        workspace_identity: Some(workspace_identity),
                        bundle_digest: Some(bundle_digest),
                        declaration_digest: Some(input.hook_declaration_digest.clone()),
                        reason_code: Some(WorkspaceHookReasonCode::SnapshotMismatch),
                        ..WorkspaceHookTelemetryFields::default()
                    },
                    effects,
                );
                return Ok(denied(WorkspaceHookReasonCode::SnapshotMismatch));
            }
        };
        if item.effective_runnable {
            return Ok(WorkspaceHookDispatchDecision::Allowed);
        }
        let reason_code = item
            .reason_code
            .unwrap_or(WorkspaceHookReasonCode::BlockedUntrusted);
        if reason_code == WorkspaceHookReasonCode::BlockedByPolicy {
            let workspace_identity = state.snapshot.workspace_identity.clone();
            let bundle_digest = state.snapshot.bundle_digest.clone();
            state.emit_telemetry_once(
                WorkspaceHookTelemetryEvent::PolicyBlocked,
                WorkspaceHookTelemetryFields {
                    workspace_identity: Some(workspace_identity),
                    bundle_digest: Some(bundle_digest),
                    declaration_digest: item.hook_declaration_digest.clone(),
                    reason_code: Some(reason_code),
                    ..WorkspaceHookTelemetryFields::default()
                },
                effects,
            );
        }
        Ok(WorkspaceHookDispatchDecision::Denied {
            reason_code,
            skip_lifecycle: (!item.configured_enabled).then_some(true),
        })
    }
}

/// Why `waitForWorkspaceHookAdmission` rejected.
enum AdmissionWaitError {
    /// The signal fired first (`signal.reason`).
    Aborted,
    /// The promise rejected.
    Rejected,
}

fn wait_for_workspace_hook_admission(
    promise: &WorkspaceHookAdmissionReady,
    signal: Option<&CancelToken>,
) -> Result<(), AdmissionWaitError> {
    let Some(signal) = signal else {
        return promise(&CancelToken::new()).map_err(|_| AdmissionWaitError::Rejected);
    };
    if signal.is_cancelled() {
        return Err(AdmissionWaitError::Aborted);
    }
    match promise(signal) {
        Ok(()) => Ok(()),
        Err(_) if signal.is_cancelled() => Err(AdmissionWaitError::Aborted),
        Err(_) => Err(AdmissionWaitError::Rejected),
    }
}

/// `createWorkspaceHookRuntimeAdmission`.
pub fn create_workspace_hook_runtime_admission(
    options: WorkspaceHookRuntimeAdmissionOptions,
) -> WorkspaceHookRuntimeAdmission {
    WorkspaceHookRuntimeAdmission::new(options)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use zc_contracts::hooks::workspace_hook_trust::create_workspace_hook_bundle_snapshot;

    use super::super::workspace_hook_trust_coordinator::WorkspaceHookTrustCoordinatorOptions;
    use super::super::workspace_hook_trust_records::{
        CreateWorkspaceHookTrustRecordsInput, create_workspace_hook_trust_records,
    };
    use super::super::workspace_hook_trust_types::{
        WorkspaceHookTrustStoreState, WorkspaceHookTrustStoreStatus,
    };

    use zc_contracts::events::session_events::{SessionEvent, SessionEventType};
    use zc_contracts::hooks::HookInput;
    use zc_contracts::interfaces::execution_port::{
        ExecutionCommand, ExecutionPort, ExecutionRequest, ExecutionResult, ExecutionRunOptions,
    };
    use zc_contracts::interfaces::session_port::PortError;

    use super::super::configured_runner::create_configured_hook_runner;
    use super::super::types::{
        ConfiguredHookRunnerOptions, HookEmitEvent, HookRunOptions, HookRunner,
    };
    use crate::runtime::types::RuntimeError;

    // Ported from tests/workspace-hook-runtime-admission.test.ts: the cases that drive the
    // admission itself, and the two configured-runner cases whose project hook is blocked
    // before its callback. The configured-runner cases that run a hook ("only the exact
    // persistent digest runs", "revoke and policy hot deny", "mixed-source lifecycle order",
    // "toggle rebuild", "initially disabled declaration", "rewritten declaration", the
    // SessionStart guard cases) are not ported: the configured callback writes its stdin
    // transcript under the system temporary directory, which tests here must not touch.
    // "evaluateSnapshot throws during activate" mocks the coordinator with vi.spyOn, which has
    // no seam here.

    const WORKSPACE: &str = "local:/workspace";
    const DIGEST_A: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";

    fn bundle() -> String {
        "c".repeat(64)
    }

    fn snapshot(bundle_digest: Option<String>) -> WorkspaceHookBundleSnapshot {
        create_workspace_hook_bundle_snapshot(&json!({
            "schemaVersion": 1,
            "workspaceIdentity": WORKSPACE,
            "discoveredAt": "2026-08-06T00:00:00.000Z",
            "sourceFiles": [{
                "canonicalPath": "/workspace/.zcode/config.json",
                "baseDir": "/workspace",
                "discoveryOrder": 0,
                "configFileKind": ".zcode/config.json",
                "explicitProjectConfig": false,
                "editable": true,
                "hooksRoot": {"enabled": true}
            }],
            "hooks": [{
                "reviewItemId": "item-0",
                "event": "SessionStart",
                "matcherIndex": 0,
                "hookIndex": 0,
                "sourceFileIndex": 0,
                "sourceRelativePath": ".zcode/config.json",
                "matcher": "startup",
                "type": "command",
                "command": "echo project",
                "resolvedTimeoutMs": 60000,
                "resolvedMaxOutputBytes": 32768,
                "sourceRootEnabled": true,
                "declarationEnabled": true,
                "runtimeHooksEnabled": true,
                "configuredEnabled": true,
                "editable": true,
                "declarationDigestAlgorithm": "sha256",
                "hookDeclarationDigest": DIGEST_A
            }],
            "digestAlgorithm": "sha256",
            "bundleDigest": bundle_digest.unwrap_or_else(bundle)
        }))
        .expect("the fixture snapshot parses")
    }

    fn create_coordinator(trusted: bool) -> Arc<WorkspaceHookTrustCoordinator> {
        let coordinator =
            WorkspaceHookTrustCoordinator::new(WorkspaceHookTrustCoordinatorOptions {
                coordinator_epoch: "epoch-runtime".to_string(),
                policy_provider: None,
            })
            .expect("the coordinator starts");
        if trusted {
            let fixture = snapshot(None);
            let ids = ["item-0".to_string()];
            let records =
                create_workspace_hook_trust_records(CreateWorkspaceHookTrustRecordsInput {
                    snapshot: &fixture,
                    review_item_ids: &ids,
                    granted_at: "2026-08-06T00:00:00.000Z",
                    app_version: None,
                })
                .expect("the records build");
            coordinator
                .replace_persistent_trust_records(
                    &records,
                    &WorkspaceHookTrustStoreState {
                        status: WorkspaceHookTrustStoreStatus::Ok,
                        recovered_corrupt_path: None,
                    },
                )
                .expect("the records are stored");
        } else {
            coordinator
                .replace_persistent_trust_records(
                    &[],
                    &WorkspaceHookTrustStoreState {
                        status: WorkspaceHookTrustStoreStatus::Missing,
                        recovered_corrupt_path: None,
                    },
                )
                .expect("the state is stored");
        }
        Arc::new(coordinator)
    }

    fn resolved() -> WorkspaceHookAdmissionReady {
        Arc::new(|_cancel: &CancelToken| Ok(()))
    }

    fn admission(
        coordinator: Arc<WorkspaceHookTrustCoordinator>,
        enabled: Option<bool>,
        ready: WorkspaceHookAdmissionReady,
        on_admission_state_changed: Option<WorkspaceHookAdmissionStateCallback>,
    ) -> WorkspaceHookRuntimeAdmission {
        create_workspace_hook_runtime_admission(WorkspaceHookRuntimeAdmissionOptions {
            coordinator,
            enabled,
            logger: None,
            ready,
            on_admission_state_changed,
            snapshot: snapshot(None),
        })
    }

    fn recorder() -> (
        Arc<Mutex<Vec<WorkspaceHookAdmissionState>>>,
        WorkspaceHookAdmissionStateCallback,
    ) {
        let states: Arc<Mutex<Vec<WorkspaceHookAdmissionState>>> = Arc::default();
        let sink = states.clone();
        let callback: WorkspaceHookAdmissionStateCallback = Arc::new(move |state| {
            sink.lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner())
                .push(state.clone());
        });
        (states, callback)
    }

    fn recorded(
        states: &Mutex<Vec<WorkspaceHookAdmissionState>>,
    ) -> Vec<WorkspaceHookAdmissionState> {
        states
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .clone()
    }

    fn dispatch(bundle_digest: Option<String>, digest: &str) -> WorkspaceHookDispatchInput {
        WorkspaceHookDispatchInput {
            bundle_digest,
            hook_declaration_digest: digest.to_string(),
            review_item_id: "item-0".to_string(),
        }
    }

    fn denied(reason_code: WorkspaceHookReasonCode) -> WorkspaceHookDispatchDecision {
        WorkspaceHookDispatchDecision::Denied {
            reason_code,
            skip_lifecycle: None,
        }
    }

    /// `completedExecutionPort(onRun)`: records the command of every run. The cases ported
    /// here never reach it; the cases that do run a hook are not ported, because the
    /// configured callback writes its stdin transcript under the system temporary directory.
    #[derive(Default)]
    struct RecordingExecution {
        commands: Mutex<Vec<String>>,
    }

    impl ExecutionPort for RecordingExecution {
        fn run(
            &self,
            request: &ExecutionRequest,
            _options: &ExecutionRunOptions,
            _cancel: &CancelToken,
        ) -> Result<ExecutionResult, PortError> {
            let command = match &request.command {
                ExecutionCommand::Shell { command, .. } => command.clone(),
                ExecutionCommand::Argv { file, .. } => file.clone(),
            };
            self.commands
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner())
                .push(command);
            Err(PortError::failed("a blocked hook never runs"))
        }
    }

    /// The admission, the runner, the recorded events and the execution port of
    /// [`configured_runner`].
    type ConfiguredRunnerFixture = (
        Arc<WorkspaceHookRuntimeAdmission>,
        Arc<dyn HookRunner>,
        Arc<Mutex<Vec<SessionEvent>>>,
        Arc<RecordingExecution>,
    );

    /// `configuredRunner({ coordinator, hookSnapshot, events, commands })`.
    fn configured_runner(
        coordinator: Arc<WorkspaceHookTrustCoordinator>,
        hook_snapshot: WorkspaceHookBundleSnapshot,
    ) -> ConfiguredRunnerFixture {
        let admission = Arc::new(create_workspace_hook_runtime_admission(
            WorkspaceHookRuntimeAdmissionOptions {
                coordinator,
                enabled: None,
                logger: None,
                ready: resolved(),
                on_admission_state_changed: None,
                snapshot: hook_snapshot.clone(),
            },
        ));
        let events: Arc<Mutex<Vec<SessionEvent>>> = Arc::default();
        let sink = events.clone();
        let emit: HookEmitEvent = Arc::new(move |event| {
            sink.lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner())
                .push(event);
            Ok(())
        });
        let execution = Arc::new(RecordingExecution::default());
        let runner = create_configured_hook_runner(&ConfiguredHookRunnerOptions {
            config: serde_json::from_value(json!({
                "enabled": true, "events": {}, "maxOutputBytes": 32768, "timeoutMs": 60000
            }))
            .expect("the configuration parses"),
            emit_event: Some(emit),
            execution_port: execution.clone(),
            get_working_directory: Arc::new(|| "/workspace".to_string()),
            logger: None,
            workspace_hook_admission: Some(admission.clone()),
            workspace_hook_snapshot: Some(hook_snapshot),
        })
        .expect("expected configured runner");
        (admission, runner, events, execution)
    }

    fn session_start_input() -> HookInput {
        serde_json::from_value(json!({
            "cwd": "/workspace", "hookEventName": "SessionStart", "mode": "build",
            "sessionId": "session-1", "source": "startup",
            "timestamp": "2026-08-06T00:00:00.000Z", "traceId": "trace-1"
        }))
        .expect("the input parses")
    }

    fn run_startup(
        admission: &WorkspaceHookRuntimeAdmission,
        runner: &Arc<dyn HookRunner>,
    ) -> Result<(), RuntimeError> {
        admission
            .activate(WorkspaceHookActivationSource::Startup, None)
            .map_err(RuntimeError::Cancelled)?;
        runner
            .run(
                &session_start_input(),
                Some(HookRunOptions {
                    match_value: Some("startup".to_string()),
                    ..HookRunOptions::default()
                }),
            )
            .map(|_| ())
    }

    #[test]
    fn an_untrusted_startup_project_hook_is_blocked_before_hook_run_started_and_the_port() {
        let (admission, runner, events, execution) =
            configured_runner(create_coordinator(false), snapshot(None));
        run_startup(&admission, &runner).expect("the run succeeds");
        assert!(
            execution
                .commands
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner())
                .is_empty()
        );
        let events = events
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        let types: Vec<SessionEventType> = events.iter().map(|event| event.type_).collect();
        assert_eq!(types, vec![SessionEventType::HookRunBlocked]);
        let payload = &events[0].payload;
        assert_eq!(payload["descriptor"]["sourceKind"], json!("project"));
        assert_eq!(payload["descriptor"]["clientVisible"], json!(true));
        assert_eq!(payload["errorCode"], json!("workspace_hooks_pending_trust"));
        assert_eq!(payload["outcome"], json!("blocked"));
    }

    #[test]
    fn a_blocked_async_project_hook_starts_no_callback() {
        let mut hook_snapshot = snapshot(None);
        hook_snapshot.hooks[0].async_ = Some(true);
        let (admission, runner, events, execution) =
            configured_runner(create_coordinator(false), hook_snapshot);
        run_startup(&admission, &runner).expect("the run succeeds");
        assert!(
            execution
                .commands
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner())
                .is_empty()
        );
        let types: Vec<SessionEventType> = events
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .iter()
            .map(|event| event.type_)
            .collect();
        assert_eq!(types, vec![SessionEventType::HookRunBlocked]);
    }

    #[test]
    fn a_disabled_feature_reads_no_trust_store_reports_zero_and_stays_blocked() {
        // The disabled rollout must not wait for this bootstrap.
        let ready_calls = Arc::new(AtomicUsize::new(0));
        let counter = ready_calls.clone();
        let ready: WorkspaceHookAdmissionReady = Arc::new(move |_cancel: &CancelToken| {
            counter.fetch_add(1, Ordering::SeqCst);
            Err("never settles".to_string())
        });
        let (states, callback) = recorder();
        let admission = admission(create_coordinator(true), Some(false), ready, Some(callback));

        admission
            .activate(WorkspaceHookActivationSource::Startup, None)
            .expect("activate resolves");

        let states = recorded(&states);
        assert_eq!(states.len(), 1);
        assert_eq!(states[0].pending_count, 0);
        assert_eq!(ready_calls.load(Ordering::SeqCst), 0);
        assert_eq!(
            admission.evaluate_dispatch(&dispatch(None, DIGEST_A)),
            Ok(denied(WorkspaceHookReasonCode::FeatureDisabled))
        );
    }

    #[test]
    fn snapshot_bundle_and_item_mismatches_fail_closed() {
        let admission = admission(create_coordinator(true), None, resolved(), None);
        admission
            .activate(WorkspaceHookActivationSource::Startup, None)
            .expect("activate resolves");
        assert_eq!(
            admission.evaluate_dispatch(&dispatch(Some("d".repeat(64)), DIGEST_A)),
            Ok(denied(WorkspaceHookReasonCode::SnapshotMismatch))
        );
        assert_eq!(
            admission.evaluate_dispatch(&dispatch(Some(bundle()), &"e".repeat(64))),
            Ok(denied(WorkspaceHookReasonCode::SnapshotMismatch))
        );
        assert_eq!(
            admission.evaluate_dispatch(&dispatch(None, DIGEST_A)),
            Ok(WorkspaceHookDispatchDecision::Allowed)
        );
    }

    #[test]
    fn replacing_across_workspace_identities_fails_loudly() {
        let admission = admission(create_coordinator(true), None, resolved(), None);
        let cross_identity = create_workspace_hook_bundle_snapshot(&json!({
            "schemaVersion": 1,
            "workspaceIdentity": "local:/other-workspace",
            "discoveredAt": "2026-08-06T00:00:00.000Z",
            "sourceFiles": [],
            "hooks": [],
            "digestAlgorithm": "sha256",
            "bundleDigest": "f".repeat(64)
        }))
        .expect("the fixture snapshot parses");
        let error = admission
            .replace_snapshot(cross_identity)
            .expect_err("the replacement is refused");
        assert!(error.to_string().contains("across workspace identities"));
        assert_eq!(
            admission.get_current_snapshot().workspace_identity,
            WORKSPACE
        );
        assert_eq!(admission.get_current_snapshot().bundle_digest, bundle());
    }

    #[test]
    fn replacing_within_the_same_workspace_identity_succeeds() {
        let admission = admission(create_coordinator(true), None, resolved(), None);
        let new_bundle = "d".repeat(64);
        admission
            .replace_snapshot(snapshot(Some(new_bundle.clone())))
            .expect("the replacement succeeds");
        assert_eq!(admission.get_current_snapshot().bundle_digest, new_bundle);
    }

    #[test]
    fn the_soft_gate_reports_pending_declarations_of_an_untrusted_bundle() {
        let (states, callback) = recorder();
        let admission = admission(create_coordinator(false), None, resolved(), Some(callback));
        admission
            .activate(WorkspaceHookActivationSource::Startup, None)
            .expect("activate resolves");
        let states = recorded(&states);
        assert_eq!(states.len(), 1);
        assert_eq!(states[0].pending_count, 1);
        assert_eq!(states[0].bundle_digest, bundle());
    }

    #[test]
    fn the_soft_gate_reports_zero_for_a_trusted_bundle() {
        let (states, callback) = recorder();
        let admission = admission(create_coordinator(true), None, resolved(), Some(callback));
        admission
            .activate(WorkspaceHookActivationSource::Startup, None)
            .expect("activate resolves");
        let states = recorded(&states);
        assert_eq!(states.len(), 1);
        assert_eq!(states[0].pending_count, 0);
    }
}
