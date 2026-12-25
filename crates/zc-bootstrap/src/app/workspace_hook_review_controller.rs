//! Port of `apps/zcode-cli/packages/bootstrap/src/app/workspace-hook-review-controller.ts` (607 lines):
//! the reviews of the workspace's hooks in one session, from the request to the decision, and the
//! commands that change the trust or a hook's switch.
//!
//! WHOLE: every command of the original stands. Besides its rows, tests show a call from inside an
//! emit, the limit of the join, `dispose`, and 400 runs of several callers at once.
//!
//! THE ORIGINAL HAS ONE THREAD; here every caller has its own, and two turns take its place.
//! Each is first come, first served, and no data stands under it:
//! - The QUEUE is the original's `mutationQueue`: respond, toggle, revoke and revoke_current run one
//!   after the other, each whole. A request of a review is not in it, as in the original.
//! - The GATE is held over each stretch that runs in the original without an `await`, together
//!   with the host's emits of a flow that changed, so that the events leave in the order in which
//!   the flows changed. It is never held while the store or the mutation works.
//!
//! NAMED EXCEPTION to docs/PORTING.md section 5 ("never hold a lock while calling a callback"): the
//! gate is held over the host's `emit`. That rule guards against a data lock over foreign code;
//! this is no data lock but the order in which events leave, which is the behaviour to keep, and an
//! emit's error must go up to the caller as in the original, which a publishing thread would
//! lose. During an emit ONLY the turns are held: not the mutex of this controller's state, not the
//! registry's lock, not the lock inside a turn.
//!
//! NAMED DIFFERENCES:
//! - Cancel tokens. A caller's token ends a wait before anything was done (for the queue, the gate
//!   or the store) with `Err(Cancelled)`, never as a corrupt store. Once the store or the mutation
//!   has worked, the call runs to its end whatever the token says.
//! - `dispose`, which `Drop` calls too: the original leaves its promises to the collector, here the
//!   supervisors are threads. After it every call answers one named error.
//! - From inside an emit, on the thread that emits, a request of a review runs nested as in the
//!   original. The four queued commands answer a named error at once: the original would put
//!   them behind the command that is running, which a call that blocks cannot do. An emit that
//!   calls the controller from ANOTHER thread and waits for it waits for itself.
//! - The wait for the supervisors (see [`WorkspaceHookReviewController::enter_gate`]) has a limit
//!   on the clock that was handed in, so that an emit that never returns cannot hold the gate for
//!   ever; the call then answers a named error. A toggle that has written by then leaves the
//!   admission invalid, so that no hook of the old bundle runs; the original has no such end.
//! - Between a revoke and the refresh of the flow another thread may ask for a review; its flow is
//!   superseded at once. The original has no moment there that a command could use.
//! - The limit of a review may fire in the middle of a command. One that fires before another
//!   review has taken its place leaves no review pending, and the refresh goes the original's way
//!   for that (`supersede` of the registry answers `None`).
//! - A review that took another's place and whose whole limit passes while Superseded is told is
//!   told as timed out before it is told as begun: as the original, which awaits the emit of
//!   Superseded (line 458) before that of Requested (line 466). READ, NOT PROBED.
//! - No other timeout of such a review is told before its Superseded or its Requested: the
//!   supervisor waits for the end of the [`Announcement`]. So a timeout that comes during one of
//!   these two emits is told after that emit has returned, and AN EMIT THAT ITSELF WAITS FOR THE
//!   EVENT OF THAT TIMEOUT WAITS FOR ITSELF; the supervisor's wait ends with `dispose`.
//!
//! The rows are lanes/t23/hook_review_controller_probe.out, recorded under node v26.15.0 (24.14.0,
//! which the original's package names, is not measured).

use std::collections::VecDeque;
use std::sync::{Arc, Mutex, MutexGuard, OnceLock};
use std::thread::ThreadId;
use std::time::Duration;

use zc_contracts::errors::index::ContractsError;
use zc_contracts::events::session_events::{
    WorkspaceHookAdmissionUpdatedPayload, WorkspaceHookReviewSettledPayload,
    WorkspaceHookReviewSettledState, WorkspaceHookReviewSupersededPayload,
};
use zc_contracts::hooks::workspace_hook_trust::{
    WorkspaceHookAdmissionClass, WorkspaceHookBundleSnapshot, WorkspaceHookReasonCode,
    WorkspaceHookReviewFlowStatus, WorkspaceHookTrustState,
};
use zc_contracts::hooks::workspace_hook_trust_store::WorkspaceHookTrustRecord;
use zc_core::hooks::workspace_hook_review_flow::{
    WorkspaceHookReviewFlow, WorkspaceHookReviewFlowRegistry, WorkspaceHookReviewResolveResult,
    WorkspaceHookReviewTarget,
};
use zc_core::hooks::workspace_hook_trust_records::{
    CreateWorkspaceHookTrustRecordsInput, create_workspace_hook_trust_records,
};
use zc_core::hooks::workspace_hook_trust_types::{
    WorkspaceHookSnapshotEvaluation, WorkspaceHookTrustStoreState, WorkspaceHookTrustStoreStatus,
};
use zc_core::runtime::types::RuntimeError;
use zc_rt::registry::{self, Handle};
use zc_rt::{CancelGuard, CancelReason, CancelToken, Latch};
use zc_shared::workspace_hook_mutation::WorkspaceHookMutationError;
use zc_shared::zcode_protocol_v4::workspace_hook_review::{
    WorkspaceHookReviewAction, WorkspaceHookReviewDecision, WorkspaceHookReviewRequestPayload,
    WorkspaceHookTrustRevokeTarget,
};

use super::workspace_hook_review_request::{
    BuildWorkspaceHookReviewRequestInput, build_workspace_hook_review_request,
    resolve_workspace_hook_review_digests, to_workspace_hook_review_target,
};
use super::workspace_hook_review_revoke::{
    ApplyWorkspaceHookRevokeInput, apply_workspace_hook_revoke,
};
use super::workspace_hook_review_supervisor::{
    SuperviseWorkspaceHookReviewFlowInput, supervise_workspace_hook_review_flow,
};
use super::workspace_hook_review_telemetry::{
    WorkspaceHookDecisionCounts, WorkspaceHookReviewTelemetry,
};
use super::workspace_hook_review_types::{
    WorkspaceHookReviewCommandResult, WorkspaceHookReviewControllerOptions,
    WorkspaceHookReviewLifecycleEvent, WorkspaceHookReviewToggleInput,
};

/// How long the gate waits for supervisors whose reviews are over. Each has at most one emit left.
const SUPERVISOR_LIMIT: Duration = Duration::from_secs(30);

const DISPOSED: &str = "The Workspace Hook review controller is disposed";
const INSIDE_AN_EMIT: &str =
    "A Workspace Hook review command cannot run inside an emit of the review's own host";
const SUPERVISOR_STUCK: &str = "A Workspace Hook review supervisor did not end in time";

/// A turn: one holder at a time, first come, first served. The mutation port waits in one too.
#[derive(Default)]
pub(super) struct Turn {
    state: Mutex<TurnState>,
}

#[derive(Default)]
struct TurnState {
    /// Held, or handed over to a waiter that has not woken yet.
    taken: bool,
    holder: Option<ThreadId>,
    waiting: VecDeque<Arc<Latch>>,
}

/// Holds a [`Turn`] until it is dropped.
pub(super) struct TurnGuard<'a>(&'a Turn);

impl Drop for TurnGuard<'_> {
    fn drop(&mut self) {
        self.0.leave();
    }
}

impl Turn {
    fn lock(&self) -> MutexGuard<'_, TurnState> {
        self.state
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    fn is_mine(&self) -> bool {
        self.lock().holder == Some(std::thread::current().id())
    }

    /// Waits for the turn. `None` when `cancel` fires first.
    pub(super) fn enter(&self, cancel: &CancelToken) -> Option<TurnGuard<'_>> {
        let mine = {
            let mut state = self.lock();
            if state.taken {
                let mine = Arc::new(Latch::new());
                state.waiting.push_back(mine.clone());
                Some(mine)
            } else {
                state.taken = true;
                state.holder = Some(std::thread::current().id());
                None
            }
        };
        let Some(mine) = mine else {
            return Some(TurnGuard(self));
        };
        if mine.wait(cancel).is_ok() {
            self.lock().holder = Some(std::thread::current().id());
            return Some(TurnGuard(self));
        }
        let mut state = self.lock();
        let place = state
            .waiting
            .iter()
            .position(|other| Arc::ptr_eq(other, &mine));
        if let Some(place) = place {
            state.waiting.remove(place);
        } else {
            // The turn was handed over in the moment in which the token fired.
            drop(state);
            self.leave();
        }
        None
    }

    fn leave(&self) {
        let mut state = self.lock();
        state.holder = None;
        match state.waiting.pop_front() {
            Some(next) => next.set(),
            None => state.taken = false,
        }
    }
}

/// The thread that watches one flow (`supervisedFlows` of the original).
struct Supervisor {
    flow: WorkspaceHookReviewFlow,
    /// Set when the supervision is over.
    ended: Arc<Latch>,
    /// The thread, once it runs.
    thread: Arc<OnceLock<ThreadId>>,
    handle: Handle<()>,
}

/// Sets the latch of a supervisor however its thread ends.
struct SetAtEnd(Arc<Latch>);

impl Drop for SetAtEnd {
    fn drop(&mut self) {
        self.0.set();
    }
}

/// The review that takes another's place while it is announced: from before the registry's
/// `supersede`, which starts its timer, to the end of the emits that tell of it. A supervisor waits
/// here before it tells a timeout. The original needs nothing of the kind: it has one thread.
#[derive(Default)]
struct Announcement(Mutex<Option<Arc<Latch>>>);

impl Announcement {
    fn lock(&self) -> MutexGuard<'_, Option<Arc<Latch>>> {
        self.0
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    fn begin(&self) -> Announcing<'_> {
        *self.lock() = Some(Arc::new(Latch::new()));
        Announcing(self)
    }

    /// Lets the supervisors go on. Without an announcement it does nothing.
    fn end(&self) {
        let latch = self.lock().take();
        if let Some(latch) = latch {
            latch.set();
        }
    }

    fn wait(&self, cancel: &CancelToken) -> Result<(), RuntimeError> {
        let latch = self.lock().clone();
        match latch {
            Some(latch) if latch.wait(cancel).is_err() => Err(RuntimeError::Cancelled(
                cancel.reason().unwrap_or(CancelReason::Shutdown),
            )),
            _ => Ok(()),
        }
    }
}

/// Ends the announcement however its stretch ends.
struct Announcing<'a>(&'a Announcement);

impl Drop for Announcing<'_> {
    fn drop(&mut self) {
        self.0.end();
    }
}

/// What the controller keeps between calls beside the registry. Changed only by the holder of the
/// gate, and by `dispose`, which empties the list.
#[derive(Default)]
struct ControllerState {
    review_flow_id: Option<String>,
    generation: u64,
    supervisors: Vec<Supervisor>,
}

/// The answer of [`WorkspaceHookReviewController::toggle`]: that of every command, and the request
/// of the review that follows.
#[derive(Debug, Clone, PartialEq)]
pub struct WorkspaceHookReviewToggleResult {
    /// The members of `WorkspaceHookReviewCommandResult`.
    pub result: WorkspaceHookReviewCommandResult,
    /// `request`.
    pub request: Option<WorkspaceHookReviewRequestPayload>,
}

impl From<WorkspaceHookReviewCommandResult> for WorkspaceHookReviewToggleResult {
    fn from(result: WorkspaceHookReviewCommandResult) -> Self {
        Self {
            result,
            request: None,
        }
    }
}

/// `WorkspaceHookReviewController`.
pub struct WorkspaceHookReviewController {
    options: WorkspaceHookReviewControllerOptions,
    telemetry: Arc<WorkspaceHookReviewTelemetry>,
    registry: Arc<WorkspaceHookReviewFlowRegistry>,
    state: Mutex<ControllerState>,
    queue: Turn,
    gate: Turn,
    announcement: Arc<Announcement>,
    /// Fires with `dispose`.
    disposed: CancelToken,
}

impl Drop for WorkspaceHookReviewController {
    fn drop(&mut self) {
        self.dispose();
    }
}

impl WorkspaceHookReviewController {
    /// `new WorkspaceHookReviewController(options)`.
    pub fn new(options: WorkspaceHookReviewControllerOptions) -> Self {
        let telemetry =
            WorkspaceHookReviewTelemetry::new(options.admission.clone(), options.logger.clone());
        let registry = WorkspaceHookReviewFlowRegistry::new(options.clock.clone());
        Self {
            options,
            telemetry: Arc::new(telemetry),
            registry: Arc::new(registry),
            state: Mutex::default(),
            queue: Turn::default(),
            gate: Turn::default(),
            announcement: Arc::default(),
            disposed: CancelToken::new(),
        }
    }

    /// Ends the supervisors and waits for their threads, at most [`SUPERVISOR_LIMIT`] for one that
    /// is stuck in the host's emit. A second call does nothing.
    pub fn dispose(&self) {
        self.disposed.cancel(CancelReason::Shutdown);
        let supervisors = std::mem::take(&mut self.lock().supervisors);
        let limit = CancelToken::new();
        let target = limit.clone();
        let _timer = self.options.clock.schedule(
            SUPERVISOR_LIMIT,
            Box::new(move || {
                target.cancel(CancelReason::Timeout);
            }),
        );
        for supervisor in supervisors {
            let own = supervisor.thread.get() == Some(&std::thread::current().id());
            if !own && supervisor.ended.wait(&limit).is_ok() {
                // A supervisor that panicked has ended too.
                let _ = supervisor.handle.join();
            }
        }
    }

    /// `requestReview(target)`: opens a review on demand (the user asked for it). Without a hook
    /// that waits for trust it does nothing and is accepted; a review that is open is used again.
    ///
    /// A hook that is switched off counts too: switch and trust are independent, so it can be
    /// trusted beforehand, and it does not run for that.
    pub fn request_review(
        &self,
        workspace_identity: &str,
        bundle_digest: &str,
        cancel: &CancelToken,
    ) -> Result<WorkspaceHookReviewCommandResult, RuntimeError> {
        let _gate = self.enter_gate(cancel)?;
        let snapshot = self.options.admission.get_current_snapshot();
        if workspace_identity != snapshot.workspace_identity
            || bundle_digest != snapshot.bundle_digest
        {
            return Ok(refused(WorkspaceHookReasonCode::SnapshotMismatch));
        }
        let evaluation = self.evaluate(&snapshot)?;
        if !has_pending(&evaluation) {
            let by_policy = |state| state == WorkspaceHookTrustState::BlockedPolicy;
            if evaluation
                .items
                .iter()
                .any(|item| by_policy(item.trust_state))
            {
                return Ok(refused(WorkspaceHookReasonCode::BlockedByPolicy));
            }
            if evaluation.store_status == WorkspaceHookTrustStoreStatus::Corrupt {
                return Ok(refused(WorkspaceHookReasonCode::TrustStoreCorrupt));
            }
            return Ok(accepted(Vec::new()));
        }
        let flow = self.open_or_reuse_flow(&snapshot, &evaluation)?;
        self.supervise_flow(flow)?;
        Ok(accepted(Vec::new()))
    }

    /// `respond(target, decision)`: the user trusts hooks of the review that `target` names. The
    /// store has the records before the coordinator takes them, and both before the review is
    /// resolved.
    pub fn respond(
        &self,
        target: &WorkspaceHookReviewTarget,
        decision: &WorkspaceHookReviewDecision,
        cancel: &CancelToken,
    ) -> Result<WorkspaceHookReviewCommandResult, RuntimeError> {
        let _turn = self.enter_queue(cancel)?;
        let (snapshot, enabled, review_item_ids, records) = {
            let _gate = self.enter_gate(cancel)?;
            let validation = self.registry.validate(target, decision).map_err(thrown)?;
            let review_item_ids = match validation {
                WorkspaceHookReviewResolveResult::Accepted { review_item_ids } => review_item_ids,
                WorkspaceHookReviewResolveResult::Rejected { reason_code } => {
                    self.telemetry.response_rejected(target, reason_code);
                    return Ok(refused(reason_code));
                }
            };
            let Some(flow) = self.registry.get_current_flow(&self.options.session_id) else {
                return Ok(refused(WorkspaceHookReasonCode::ReviewSuperseded));
            };
            let snapshot = self.options.admission.get_current_snapshot();
            // The request is bound to the snapshot it was opened with. Today only `toggle`
            // replaces the snapshot, and it supersedes the flow; this check does not rely on it.
            if target.workspace_identity != snapshot.workspace_identity
                || target.bundle_digest != snapshot.bundle_digest
            {
                let reason_code = WorkspaceHookReasonCode::SnapshotMismatch;
                self.telemetry.response_rejected(target, reason_code);
                return Ok(refused(reason_code));
            }
            // Asked before the grant, so that a refusal by the policy is told as such and not as a
            // corrupt store.
            let coordinator = &self.options.coordinator;
            if !coordinator.can_mutate_persistent_trust(&snapshot.workspace_identity) {
                let reason_code = WorkspaceHookReasonCode::BlockedByPolicy;
                self.telemetry.response_rejected(target, reason_code);
                return Ok(refused(reason_code));
            }
            let items = flow.request().items.iter();
            let enabled = items.filter(|item| item.configured_enabled).count() as i64;
            let records = self.trust_records(&review_item_ids);
            (snapshot, enabled, review_item_ids, records)
        };
        let granted = match records {
            Ok(records) => self
                .grant(&records, cancel)
                .map(|held| (records.len(), held)),
            Err(error) => Err(error),
        };
        if let Err(RuntimeError::Cancelled(_)) = granted {
            return Err(self.ended_wait(cancel));
        }

        let _gate = self.enter_gate(&CancelToken::new())?;
        let taken = granted.and_then(|(count, held)| {
            let state = WorkspaceHookTrustStoreState {
                status: WorkspaceHookTrustStoreStatus::Ok,
                recovered_corrupt_path: None,
            };
            let coordinator = &self.options.coordinator;
            let taken = coordinator.replace_persistent_trust_records(&held, &state);
            taken.map(|()| count as i64).map_err(thrown)
        });
        let granted = match taken {
            Ok(granted) => granted,
            Err(error) => {
                // Not only the store fails here. The reason code stays that of the store (a new
                // one needs a review of the contracts); the message leads back to the cause.
                // Whoever makes such an error keeps full paths and digests out of its message.
                let message = error.message();
                self.telemetry
                    .trust_store_failure(&target.bundle_digest, Some(&message));
                return Ok(refused(WorkspaceHookReasonCode::TrustStoreCorrupt));
            }
        };
        let counts = WorkspaceHookDecisionCounts {
            granted_record_count: Some(granted),
            request_enabled_count: Some(enabled),
        };
        self.telemetry
            .decision_accepted(target, decision, Some(counts));
        let resolved = self.registry.resolve(target, decision).map_err(thrown)?;
        let review_item_ids = match resolved {
            WorkspaceHookReviewResolveResult::Accepted { review_item_ids } => review_item_ids,
            // Between the grant and here the time limit may have ended the review. The trust is
            // stored all the same, so the answer is accepted and the review is told as settled:
            // to say "expired" would be wrong. The line keeps the case visible.
            WorkspaceHookReviewResolveResult::Rejected { reason_code } => {
                self.telemetry.response_rejected(target, reason_code);
                review_item_ids
            }
        };
        self.emit_settled(
            &target.interaction_id,
            WorkspaceHookReviewSettledState::Resolved,
            None,
        )?;
        self.emit_admission_updated()?;
        // To trust one hook must not take the way in from the others: with hooks still waiting the
        // next generation is opened at once.
        self.refresh_pending_flow(&snapshot)?;
        Ok(accepted(review_item_ids))
    }

    /// `toggle(target, reviewItemId, enabled)`: switches a hook of the review on or off in the
    /// workspace's configuration. That makes a new bundle, whose review takes the place of the old
    /// one; its request is in the answer.
    pub fn toggle(
        &self,
        target: &WorkspaceHookReviewTarget,
        review_item_id: &str,
        enabled: bool,
        cancel: &CancelToken,
    ) -> Result<WorkspaceHookReviewToggleResult, RuntimeError> {
        let _turn = self.enter_queue(cancel)?;
        let review_item_ids = vec![review_item_id.to_string()];
        let snapshot = {
            let _gate = self.enter_gate(cancel)?;
            if let Err(reason_code) = self.validate_items(target, &review_item_ids)? {
                return Ok(refused(reason_code).into());
            }
            let snapshot = self.options.admission.get_current_snapshot();
            let mut hooks = snapshot.hooks.iter();
            let entry = hooks.find(|hook| hook.review_item_id == review_item_id);
            if !entry.is_some_and(|entry| entry.editable) {
                return Ok(refused(WorkspaceHookReasonCode::SnapshotMismatch).into());
            }
            snapshot
        };

        let input = WorkspaceHookReviewToggleInput {
            snapshot,
            review_item_id: review_item_id.to_string(),
            enabled,
        };
        // From the write on nothing runs until the new bundle is known. This needs no gate: the
        // admission has its own lock, and no request of a review asks whether it is invalid.
        let mut write_committed = false;
        let toggled = self.options.mutation.toggle(&input, &mut || {
            write_committed = true;
            let reason_code = WorkspaceHookReasonCode::ConfigRebuildFailed;
            self.options.admission.invalidate(reason_code);
            Ok(())
        });

        let _gate = self.enter_gate(&CancelToken::new())?;
        let replaced = toggled.and_then(|next| {
            let replaced = self.options.admission.replace_snapshot(next.clone());
            replaced.map(|()| next).map_err(thrown)
        });
        let next = match replaced {
            Ok(next) => next,
            Err(error) if !write_committed => {
                // What failed before the write is told by its own code (the bundle changed since
                // the review, the configuration cannot be read): "could not write" would send the
                // user to write again and again. The message leads back to the cause.
                let own = error.name() == WorkspaceHookMutationError::NAME;
                let code = error.code().filter(|_| own);
                let reason_code = code
                    .and_then(WorkspaceHookReasonCode::from_wire)
                    .unwrap_or(WorkspaceHookReasonCode::ConfigWriteFailed);
                self.telemetry.toggle_failure(
                    &target.bundle_digest,
                    reason_code,
                    Some(&error.message()),
                );
                return Ok(refused(reason_code).into());
            }
            Err(_) => {
                let reason_code = WorkspaceHookReasonCode::ConfigRebuildFailed;
                self.telemetry
                    .toggle_failure(&target.bundle_digest, reason_code, None);
                self.registry.fail(target, reason_code).map_err(thrown)?;
                self.emit_settled(
                    &target.interaction_id,
                    WorkspaceHookReviewSettledState::ConfigurationError,
                    Some(reason_code),
                )?;
                return Ok(refused(reason_code).into());
            }
        };
        let next_flow = self.refresh_pending_flow(&next)?;
        // The bundle is a new one: how many hooks wait is told again.
        self.emit_admission_updated()?;
        Ok(WorkspaceHookReviewToggleResult {
            result: accepted(review_item_ids),
            request: next_flow.map(|flow| flow.request().clone()),
        })
    }

    /// `revoke(target, reviewItemIds)`: takes back the trust in hooks of the review that `target`
    /// names.
    pub fn revoke(
        &self,
        target: &WorkspaceHookReviewTarget,
        review_item_ids: &[String],
        cancel: &CancelToken,
    ) -> Result<WorkspaceHookReviewCommandResult, RuntimeError> {
        let _turn = self.enter_queue(cancel)?;
        let (snapshot, digests, review_item_ids) = {
            let _gate = self.enter_gate(cancel)?;
            let review_item_ids = match self.validate_items(target, review_item_ids)? {
                Ok(review_item_ids) => review_item_ids,
                Err(reason_code) => return Ok(refused(reason_code)),
            };
            let snapshot = self.options.admission.get_current_snapshot();
            let digests = resolve_workspace_hook_review_digests(&snapshot, &review_item_ids)?;
            (snapshot, digests, review_item_ids)
        };
        let count = review_item_ids.len();
        self.apply_revoke(&snapshot, &digests, &review_item_ids, count, cancel)
    }

    /// `revokeCurrent(target)`: takes back the trust in declarations of the present bundle, with or
    /// without a review.
    pub fn revoke_current(
        &self,
        target: &WorkspaceHookTrustRevokeTarget,
        cancel: &CancelToken,
    ) -> Result<WorkspaceHookReviewCommandResult, RuntimeError> {
        let _turn = self.enter_queue(cancel)?;
        let (snapshot, digests, review_item_ids) = {
            let _gate = self.enter_gate(cancel)?;
            let snapshot = self.options.admission.get_current_snapshot();
            if target.session_id != self.options.session_id
                || target.remote_session_id.as_deref() != self.options.host.remote_session_id()
                || target.workspace_identity != snapshot.workspace_identity
                || target.bundle_digest != snapshot.bundle_digest
            {
                return Ok(refused(WorkspaceHookReasonCode::SnapshotMismatch));
            }
            let mut digests: Vec<String> = Vec::new();
            for digest in &target.hook_declaration_digests {
                if !digests.contains(digest) {
                    digests.push(digest.clone());
                }
            }
            let is_known = |digest: &String| {
                let mut hooks = snapshot.hooks.iter();
                hooks.any(|hook| hook.hook_declaration_digest == *digest)
            };
            if digests.is_empty() || !digests.iter().all(is_known) {
                return Ok(refused(WorkspaceHookReasonCode::SnapshotMismatch));
            }
            let hooks = snapshot.hooks.iter();
            let entries = hooks.filter(|hook| digests.contains(&hook.hook_declaration_digest));
            let review_item_ids = entries.map(|hook| hook.review_item_id.clone());
            let review_item_ids: Vec<String> = review_item_ids.collect();
            (snapshot, digests, review_item_ids)
        };
        let count = digests.len();
        self.apply_revoke(&snapshot, &digests, &review_item_ids, count, cancel)
    }

    /// The half that both revokes share: the store and the coordinator, outside the gate, and what
    /// is told of it. `count` is what the line says was taken back: items there, digests here.
    fn apply_revoke(
        &self,
        snapshot: &WorkspaceHookBundleSnapshot,
        digests: &[String],
        review_item_ids: &[String],
        count: usize,
        cancel: &CancelToken,
    ) -> Result<WorkspaceHookReviewCommandResult, RuntimeError> {
        let result = {
            let (either, _guards) = self.with_dispose(cancel);
            let input = ApplyWorkspaceHookRevokeInput {
                coordinator: &self.options.coordinator,
                digests,
                review_item_ids,
                snapshot,
                store: &self.options.store,
            };
            apply_workspace_hook_revoke(&input, &either).map_err(|_| self.ended_wait(cancel))?
        };
        if matches!(result, WorkspaceHookReviewCommandResult::Accepted { .. }) {
            let _gate = self.enter_gate(&CancelToken::new())?;
            self.telemetry
                .revoked(&snapshot.bundle_digest, count as i64);
            self.refresh_pending_flow(snapshot)?;
            self.emit_admission_updated()?;
        }
        Ok(result)
    }

    /// `registry.validate(target, { action: "trust_selected", reviewItemIds })`: `Err` holds why
    /// the review that `target` names does not take these items.
    fn validate_items(
        &self,
        target: &WorkspaceHookReviewTarget,
        review_item_ids: &[String],
    ) -> Result<Result<Vec<String>, WorkspaceHookReasonCode>, RuntimeError> {
        let decision = WorkspaceHookReviewDecision {
            action: WorkspaceHookReviewAction::TrustSelected,
            review_item_ids: review_item_ids.to_vec(),
        };
        let validation = self.registry.validate(target, &decision).map_err(thrown)?;
        Ok(match validation {
            WorkspaceHookReviewResolveResult::Accepted { review_item_ids } => Ok(review_item_ids),
            WorkspaceHookReviewResolveResult::Rejected { reason_code } => Err(reason_code),
        })
    }

    /// `refreshPendingFlow(snapshot)`: the next generation of the review that is pending, or a new
    /// review when none is and hooks wait for trust.
    ///
    /// Without the second a session would have no way to trust again after "trusted, resolved,
    /// revoked". It opens a review only: trust is still given by an answer to it alone.
    fn refresh_pending_flow(
        &self,
        snapshot: &WorkspaceHookBundleSnapshot,
    ) -> Result<Option<WorkspaceHookReviewFlow>, RuntimeError> {
        let evaluation = self.evaluate(snapshot)?;
        let announcing = self.announcement.begin();
        let Some((interaction_id, replacement, next)) =
            self.supersede_pending(snapshot, &evaluation)?
        else {
            drop(announcing);
            // `openReviewFlowForNewPendingItems(snapshot)`
            if !has_pending(&evaluation) {
                return Ok(None);
            }
            let flow = self.open_or_reuse_flow(snapshot, &evaluation)?;
            self.supervise_flow(flow.clone())?;
            return Ok(Some(flow));
        };
        self.telemetry.superseded(&replacement);
        self.lock().generation = replacement.generation;
        let superseded = WorkspaceHookReviewSupersededPayload {
            interaction_id,
            superseded_by_interaction_id: replacement.interaction_id.clone(),
        };
        let event = WorkspaceHookReviewLifecycleEvent::Superseded(superseded);
        self.options.host.emit(event)?;
        if !is_pending(&next) {
            // Its limit has passed by now: told before Requested, as in the original (module doc).
            // The wait is for the order alone: when its own limit ends it, Requested is told all
            // the same, or the host would hear of an end without its beginning.
            let _ = self.join_supervisors();
        }
        self.telemetry.request_created(&replacement);
        let nothing_pending = replacement.summary.pending_count == 0;
        let (target, interaction_id) = (
            to_workspace_hook_review_target(&replacement),
            replacement.interaction_id.clone(),
        );
        self.emit_requested(replacement)?;
        drop(announcing);
        if nothing_pending {
            self.registry
                .close_without_decision(&target)
                .map_err(thrown)?;
            self.emit_settled(
                &interaction_id,
                WorkspaceHookReviewSettledState::Resolved,
                None,
            )?;
        }
        Ok(Some(next))
    }

    /// Puts the next generation in the place of the review that is pending: the interaction of the
    /// one that is over, the new request and its flow. `None` when no review is pending, also when
    /// its limit comes between the question and the registry's `supersede`.
    fn supersede_pending(
        &self,
        snapshot: &WorkspaceHookBundleSnapshot,
        evaluation: &WorkspaceHookSnapshotEvaluation,
    ) -> Result<
        Option<(
            String,
            WorkspaceHookReviewRequestPayload,
            WorkspaceHookReviewFlow,
        )>,
        RuntimeError,
    > {
        let current = self.registry.get_current_flow(&self.options.session_id);
        let Some(current) = current.filter(is_pending) else {
            return Ok(None);
        };
        let old = current.request();
        let target = to_workspace_hook_review_target(old);
        let (id, generation) = (&old.review_flow_id, old.generation + 1);
        let replacement = self.build_request(snapshot, evaluation, id, generation);
        let next = self.registry.supersede(&target, &replacement);
        let next = next.map_err(thrown)?;
        Ok(next.map(|next| (old.interaction_id.clone(), replacement, next)))
    }

    fn lock(&self) -> MutexGuard<'_, ControllerState> {
        self.state
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    /// The error of a wait that a token ended: the controller's own or that of the caller.
    fn ended_wait(&self, cancel: &CancelToken) -> RuntimeError {
        if self.disposed.is_cancelled() {
            return RuntimeError::new(DISPOSED);
        }
        RuntimeError::Cancelled(cancel.reason().unwrap_or(CancelReason::Shutdown))
    }

    /// A token that fires with `cancel` or with `dispose`, as long as the guards live.
    fn with_dispose(&self, cancel: &CancelToken) -> (CancelToken, [CancelGuard; 2]) {
        let either = CancelToken::new();
        let guards = [cancel, &self.disposed].map(|token| {
            let either = either.clone();
            token.on_cancel(move |reason| {
                either.cancel(reason.clone());
            })
        });
        (either, guards)
    }

    fn enter<'a>(
        &self,
        turn: &'a Turn,
        cancel: &CancelToken,
    ) -> Result<TurnGuard<'a>, RuntimeError> {
        let (either, _guards) = self.with_dispose(cancel);
        let entered = turn.enter(&either);
        // A turn that is free is entered whatever the tokens say.
        if self.disposed.is_cancelled() || entered.is_none() {
            return Err(self.ended_wait(cancel));
        }
        entered.ok_or_else(|| self.ended_wait(cancel))
    }

    /// `enqueueMutation`: the turn of the four commands that change something.
    fn enter_queue(&self, cancel: &CancelToken) -> Result<TurnGuard<'_>, RuntimeError> {
        if self.gate.is_mine() || self.queue.is_mine() {
            return Err(RuntimeError::new(INSIDE_AN_EMIT));
        }
        self.enter(&self.queue, cancel)
    }

    /// The gate, or `None` on the thread that holds it already (a call from inside an emit).
    ///
    /// When the present review is over, its supervisors are waited for first. Each has its end
    /// already, since its chain leads to a flow that is over, so this lasts one emit at most. It
    /// keeps two orders of the original, whose wait for a flow goes on in the very turn in which
    /// the flow ends: the event of a timeout leaves before anything a later command shows, and no
    /// supervisor of an old flow wakes to find, and follow, a new one that has its own.
    fn enter_gate(&self, cancel: &CancelToken) -> Result<Option<TurnGuard<'_>>, RuntimeError> {
        if self.gate.is_mine() {
            return Ok(None);
        }
        let guard = self.enter(&self.gate, cancel)?;
        let current = self.registry.get_current_flow(&self.options.session_id);
        if !current.is_some_and(|flow| is_pending(&flow)) {
            self.join_supervisors()?;
        }
        Ok(Some(guard))
    }

    /// Waits for the supervisors. One that calls the controller from its own emit waits only for
    /// those before it, which have ended: a supervisor begins when the one before it is over.
    ///
    /// Only the holder of the gate comes here, so an announcement that stands is his own, and he
    /// comes from inside one of its emits or after the first: its event has been handed over.
    fn join_supervisors(&self) -> Result<(), RuntimeError> {
        self.announcement.end();
        let me = std::thread::current().id();
        let ends: Vec<Arc<Latch>> = {
            let state = self.lock();
            let others = state.supervisors.iter();
            let others = others.take_while(|supervisor| supervisor.thread.get() != Some(&me));
            others.map(|supervisor| supervisor.ended.clone()).collect()
        };
        if ends.iter().any(|ended| !ended.is_set()) {
            let (either, _guards) = self.with_dispose(&CancelToken::new());
            let target = either.clone();
            let _timer = self.options.clock.schedule(
                SUPERVISOR_LIMIT,
                Box::new(move || {
                    target.cancel(CancelReason::Timeout);
                }),
            );
            for ended in &ends {
                if ended.wait(&either).is_err() {
                    let disposed = self.disposed.is_cancelled();
                    let message = if disposed { DISPOSED } else { SUPERVISOR_STUCK };
                    return Err(RuntimeError::new(message));
                }
            }
        }
        let over: Vec<Supervisor> = {
            let mut state = self.lock();
            let count = ends.len().min(state.supervisors.len());
            state.supervisors.drain(..count).collect()
        };
        for supervisor in over {
            // A supervisor that panicked has ended too.
            let _ = supervisor.handle.join();
        }
        Ok(())
    }

    /// `superviseFlow(flow)`: every flow that is opened must be watched, or its timeout is heard by
    /// nobody (see workspace_hook_review_supervisor.rs). A flow has one supervisor: asking twice
    /// for a review, or the opening again after a revoke, meets the same flow.
    ///
    /// As in the original, a flow that took the place of a superseded one is not known here,
    /// though the supervisor of that one follows it: a review asked for then gets a second
    /// supervisor, and a timeout is told twice (a row shows it). Such supervisors go one after the
    /// other, so that each tells its line and its event together, as there.
    fn supervise_flow(&self, flow: WorkspaceHookReviewFlow) -> Result<(), RuntimeError> {
        let mut state = self.lock();
        if self.disposed.is_cancelled() {
            return Err(RuntimeError::new(DISPOSED));
        }
        if state
            .supervisors
            .iter()
            .any(|supervisor| supervisor.flow == flow)
        {
            return Ok(());
        }
        let previous = state
            .supervisors
            .last()
            .map(|supervisor| supervisor.ended.clone());
        let ended = Arc::new(Latch::new());
        let thread = Arc::new(OnceLock::new());
        let (at_end, own, watched) = (SetAtEnd(ended.clone()), thread.clone(), flow.clone());
        let (host, session_id) = (self.options.host.clone(), self.options.session_id.clone());
        let (registry, telemetry) = (self.registry.clone(), self.telemetry.clone());
        let (cancel, announcement) = (self.disposed.clone(), self.announcement.clone());
        let handle = registry::spawn("workspace-hook-review", move || {
            let _at_end = at_end;
            let _ = own.set(std::thread::current().id());
            if previous.is_some_and(|previous| previous.wait(&cancel).is_err()) {
                return;
            }
            let input = SuperviseWorkspaceHookReviewFlowInput {
                flow: watched,
                host: host.as_ref(),
                registry: &registry,
                session_id: &session_id,
                telemetry: &telemetry,
                announced: &|| announcement.wait(&cancel),
            };
            // As in the original nobody hears of an error: the end of a flow has no caller.
            let _ = supervise_workspace_hook_review_flow(input, &cancel);
        });
        state.supervisors.push(Supervisor {
            flow,
            ended,
            thread,
            handle,
        });
        Ok(())
    }

    fn evaluate(
        &self,
        snapshot: &WorkspaceHookBundleSnapshot,
    ) -> Result<WorkspaceHookSnapshotEvaluation, RuntimeError> {
        self.options
            .coordinator
            .evaluate_snapshot(snapshot)
            .map_err(thrown)
    }

    /// `openOrReuseFlow(snapshot, evaluation)`.
    fn open_or_reuse_flow(
        &self,
        snapshot: &WorkspaceHookBundleSnapshot,
        evaluation: &WorkspaceHookSnapshotEvaluation,
    ) -> Result<WorkspaceHookReviewFlow, RuntimeError> {
        let current = self.registry.get_current_flow(&self.options.session_id);
        match current.filter(is_pending) {
            Some(current) if current.request().bundle_digest == snapshot.bundle_digest => {
                return Ok(current);
            }
            // A review of another bundle: only the opening of the next one ends it.
            Some(_) => {}
            // The review before may have ended since the gate was entered, by its limit or by the
            // command from whose emit this call comes: its end leaves before the next one begins.
            None => self.join_supervisors()?,
        }
        let (known, generation) = {
            let state = self.lock();
            (state.review_flow_id.clone(), state.generation + 1)
        };
        let review_flow_id =
            known.unwrap_or_else(|| format!("workspace-hook-review:{}", self.create_id()));
        let request = self.build_request(snapshot, evaluation, &review_flow_id, generation);
        {
            let mut state = self.lock();
            state.review_flow_id = Some(review_flow_id);
            state.generation = generation;
        }
        let flow = self.registry.open(&request).map_err(thrown)?;
        self.telemetry.request_created(&request);
        self.emit_requested(request)?;
        Ok(flow)
    }

    /// `buildRequest(snapshot, evaluation, flow)`.
    fn build_request(
        &self,
        snapshot: &WorkspaceHookBundleSnapshot,
        evaluation: &WorkspaceHookSnapshotEvaluation,
        review_flow_id: &str,
        generation: u64,
    ) -> WorkspaceHookReviewRequestPayload {
        build_workspace_hook_review_request(&BuildWorkspaceHookReviewRequestInput {
            snapshot,
            evaluation,
            review_flow_id,
            generation,
            session_id: &self.options.session_id,
            host: self.options.host.as_ref(),
            now: &|| self.now(),
            create_id: &|| self.create_id(),
        })
    }

    fn now(&self) -> i64 {
        match &self.options.now {
            Some(now) => now(),
            None => self.options.clock.wall_ms(),
        }
    }

    fn create_id(&self) -> String {
        match &self.options.create_id {
            Some(create_id) => create_id(),
            None => zc_shared::uuid::create_uuid(),
        }
    }

    /// The first half of `applyPersistentTrust(reviewItemIds)`: the records to be granted.
    fn trust_records(
        &self,
        review_item_ids: &[String],
    ) -> Result<Vec<WorkspaceHookTrustRecord>, RuntimeError> {
        let snapshot = self.options.admission.get_current_snapshot();
        let coordinator = &self.options.coordinator;
        let allowed =
            coordinator.assert_persistent_trust_mutation_allowed(&snapshot.workspace_identity);
        allowed.map_err(thrown)?;
        let app_version = self.options.app_version.as_deref();
        create_workspace_hook_trust_records(CreateWorkspaceHookTrustRecordsInput {
            snapshot: &snapshot,
            review_item_ids,
            granted_at: &zc_json::date::to_iso(self.now()),
            app_version: app_version.filter(|version| !version.is_empty()),
        })
        .map_err(thrown)
    }

    /// Its second half: the store takes the records and answers all that it holds. Only the wait
    /// for the store ends with a token, and only that is `Cancelled`.
    fn grant(
        &self,
        records: &[WorkspaceHookTrustRecord],
        cancel: &CancelToken,
    ) -> Result<Vec<WorkspaceHookTrustRecord>, RuntimeError> {
        let (either, _guards) = self.with_dispose(cancel);
        (self.options.store)(&either)?.grant(records)
    }

    fn emit_requested(
        &self,
        request: WorkspaceHookReviewRequestPayload,
    ) -> Result<(), RuntimeError> {
        let request = Box::new(request);
        self.options
            .host
            .emit(WorkspaceHookReviewLifecycleEvent::Requested { request })
    }

    fn emit_settled(
        &self,
        interaction_id: &str,
        state: WorkspaceHookReviewSettledState,
        reason_code: Option<WorkspaceHookReasonCode>,
    ) -> Result<(), RuntimeError> {
        let settled = WorkspaceHookReviewSettledPayload {
            interaction_id: interaction_id.to_string(),
            state,
            reason_code: reason_code.map(|reason| reason.as_str().to_string()),
        };
        self.options
            .host
            .emit(WorkspaceHookReviewLifecycleEvent::Settled(settled))
    }

    /// `emitAdmissionUpdatedAfterMutation()`: how many hooks that are switched on still wait for
    /// trust. 0 is told too, since it takes the banner away.
    fn emit_admission_updated(&self) -> Result<(), RuntimeError> {
        let snapshot = self.options.admission.get_current_snapshot();
        let evaluation = self.evaluate(&snapshot)?;
        let pending = evaluation.items.iter().filter(|item| {
            item.configured_enabled && item.admission_class == WorkspaceHookAdmissionClass::Pending
        });
        let updated = WorkspaceHookAdmissionUpdatedPayload {
            pending_count: pending.count() as i64,
            bundle_digest: snapshot.bundle_digest,
            workspace_identity: Some(snapshot.workspace_identity).filter(|id| !id.is_empty()),
        };
        self.options
            .host
            .emit(WorkspaceHookReviewLifecycleEvent::AdmissionUpdated(updated))
    }
}

fn accepted(review_item_ids: Vec<String>) -> WorkspaceHookReviewCommandResult {
    WorkspaceHookReviewCommandResult::Accepted { review_item_ids }
}

fn refused(reason_code: WorkspaceHookReasonCode) -> WorkspaceHookReviewCommandResult {
    WorkspaceHookReviewCommandResult::Refused { reason_code }
}

fn thrown(error: ContractsError) -> RuntimeError {
    RuntimeError::new(error.to_string())
}

fn is_pending(flow: &WorkspaceHookReviewFlow) -> bool {
    flow.state().state == WorkspaceHookReviewFlowStatus::Pending
}

fn has_pending(evaluation: &WorkspaceHookSnapshotEvaluation) -> bool {
    let mut items = evaluation.items.iter();
    items.any(|item| item.admission_class == WorkspaceHookAdmissionClass::Pending)
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;
    use std::error::Error;
    use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};

    use serde_json::{Value, json};
    use zc_contracts::logging::logger::{LogContext, Logger};
    use zc_core::hooks::workspace_hook_policy::InMemoryWorkspaceHookPolicyProvider;
    use zc_core::hooks::workspace_hook_runtime_admission::{
        WorkspaceHookRuntimeAdmission, WorkspaceHookRuntimeAdmissionOptions,
        WorkspaceHookRuntimeAdmissionPort,
    };
    use zc_core::hooks::workspace_hook_trust_coordinator::{
        WorkspaceHookTrustCoordinator, WorkspaceHookTrustCoordinatorOptions,
    };
    use zc_json::stringify::to_string;
    use zc_rt::FakeClock;

    use super::*;
    use crate::app::workspace_hook_review_types::{
        WorkspaceHookReviewHostPort, WorkspaceHookReviewMutationPort,
        WorkspaceHookReviewToggleInput, WorkspaceHookTrustStoreMutationPort,
        WorkspaceHookTrustStoreReady,
    };

    /// The hard limit of a wait in these tests: what should come takes no time at all.
    const TEST_LIMIT: Duration = Duration::from_secs(10);

    /// Whether `holds` answers true within [`TEST_LIMIT`].
    fn comes_true(holds: impl Fn() -> bool) -> bool {
        let start = std::time::Instant::now();
        while !holds() {
            if start.elapsed() > TEST_LIMIT {
                return false;
            }
            std::thread::yield_now();
        }
        true
    }

    type Inside = Arc<dyn Fn(&str) + Send + Sync>;

    /// Held by every test that makes a controller: `registry::live()` counts the whole process.
    static ONE_AT_A_TIME: Mutex<()> = Mutex::new(());

    fn one_at_a_time() -> MutexGuard<'static, ()> {
        ONE_AT_A_TIME
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    /// Runs `call` on a thread of its own; `None` when it has no answer within `limit`.
    fn within<T: Send + 'static>(
        limit: Duration,
        call: impl FnOnce() -> T + Send + 'static,
    ) -> Option<T> {
        let (told, answer) = std::sync::mpsc::channel();
        std::thread::spawn(move || told.send(call()));
        answer.recv_timeout(limit).ok()
    }

    fn read<T: serde::de::DeserializeOwned>(value: &Value) -> T {
        serde_json::from_value(value.clone()).expect("the type")
    }

    /// The host, the store, the mutation and the logger of the probe, with the one list of what is
    /// seen outside.
    #[derive(Default)]
    struct World {
        log: Mutex<Vec<Value>>,
        requests: Mutex<Vec<WorkspaceHookReviewRequestPayload>>,
        /// What the next call of a part does.
        acts: Mutex<HashMap<String, Value>>,
        /// What the store holds.
        held: Mutex<Vec<Value>>,
        emit_fails: AtomicBool,
        /// Runs inside every emit, on its thread, with the type of the event.
        inside: Mutex<Option<Inside>>,
        /// Runs inside every line of the telemetry, with the line's context.
        inside_a_line: Mutex<Option<Inside>>,
        /// A held call has begun, and may go on.
        holding: Latch,
        release: Latch,
        /// The limit of a review passes while the id of this number is made; 0 is none.
        limit_at_id: AtomicU64,
        remote_session_id: Option<String>,
        next: Option<WorkspaceHookBundleSnapshot>,
    }

    impl World {
        fn add(&self, seen: Value) {
            self.log.lock().expect("the log").push(seen);
        }

        fn act(&self, part: &str) -> Value {
            let act = self.acts.lock().expect("the acts").remove(part);
            let act = act.unwrap_or_else(|| json!({}));
            if act["held"] == true {
                self.holding.set();
                assert!(comes_true(|| self.release.is_set()), "released");
            }
            act
        }

        /// The error of an act that fails.
        fn failure(act: &Value) -> Option<RuntimeError> {
            let message = act["fails"].as_str()?;
            let Some(code) = act["code"].as_str() else {
                return Some(RuntimeError::new(message));
            };
            let mut error = RuntimeError::named("WorkspaceHookMutationError", message);
            if let RuntimeError::Thrown(thrown) = &mut error {
                thrown.code = Some(code.to_string());
            }
            Some(error)
        }

        fn records(&self) -> Vec<WorkspaceHookTrustRecord> {
            read(&json!(*self.held.lock().expect("the records")))
        }
    }

    impl WorkspaceHookReviewHostPort for World {
        fn task_id(&self) -> &str {
            "task-1"
        }
        fn run_id(&self) -> &str {
            "run-1"
        }
        fn workspace_label(&self) -> &str {
            "w"
        }
        fn remote_session_id(&self) -> Option<&str> {
            self.remote_session_id.as_deref()
        }
        fn emit(&self, event: WorkspaceHookReviewLifecycleEvent) -> Result<(), RuntimeError> {
            use WorkspaceHookReviewLifecycleEvent as Event;
            let (name, payload) = match event {
                Event::Requested { request } => {
                    let payload = json!({ "request": request });
                    self.requests.lock().expect("the requests").push(*request);
                    ("workspace_hook_review_requested", payload)
                }
                Event::Settled(payload) => ("workspace_hook_review_settled", json!(payload)),
                Event::Superseded(payload) => ("workspace_hook_review_superseded", json!(payload)),
                Event::AdmissionUpdated(payload) => {
                    ("workspace_hook_admission_updated", json!(payload))
                }
            };
            self.add(json!(["emit", { "type": name, "payload": payload }]));
            let inside = self.inside.lock().expect("the callback").clone();
            if let Some(inside) = inside {
                inside(name);
            }
            if self.emit_fails.swap(false, Ordering::SeqCst) {
                return Err(RuntimeError::new("the host fails"));
            }
            Ok(())
        }
    }

    impl WorkspaceHookTrustStoreMutationPort for World {
        fn grant(
            &self,
            records: &[WorkspaceHookTrustRecord],
        ) -> Result<Vec<WorkspaceHookTrustRecord>, RuntimeError> {
            self.add(json!(["grant", records]));
            let act = self.act("grant");
            if let Some(error) = Self::failure(&act) {
                return Err(error);
            }
            {
                let mut held = self.held.lock().expect("the records");
                match act["records"].as_array() {
                    Some(records) => *held = records.clone(),
                    None => held.extend(records.iter().map(|record| json!(record))),
                }
            }
            Ok(self.records())
        }
        fn revoke(
            &self,
            workspace_identity: &str,
            digests: Option<&[String]>,
        ) -> Result<Vec<WorkspaceHookTrustRecord>, RuntimeError> {
            self.add(json!(["revoke", {
                "workspaceIdentity": workspace_identity, "hookDeclarationDigests": digests,
            }]));
            if let Some(error) = Self::failure(&self.act("revoke")) {
                return Err(error);
            }
            let digests = digests.unwrap_or_default();
            let taken_back = |record: &Value| {
                let digest = record["hookDeclarationDigest"].as_str();
                digests.iter().any(|other| Some(other.as_str()) == digest)
            };
            let mut held = self.held.lock().expect("the records");
            held.retain(|record| !taken_back(record));
            drop(held);
            Ok(self.records())
        }
    }

    impl WorkspaceHookReviewMutationPort for World {
        fn toggle(
            &self,
            input: &WorkspaceHookReviewToggleInput,
            on_write_committed: &mut dyn FnMut() -> Result<(), RuntimeError>,
        ) -> Result<WorkspaceHookBundleSnapshot, RuntimeError> {
            let bundle = &input.snapshot.bundle_digest;
            self.add(json!([
                "toggle",
                bundle,
                input.review_item_id,
                input.enabled
            ]));
            let act = self.act("toggle");
            let failure = Self::failure(&act);
            if act["committed"] != true
                && let Some(error) = failure
            {
                return Err(error);
            }
            on_write_committed()?;
            match Self::failure(&act) {
                Some(error) => Err(error),
                None => Ok(self.next.clone().expect("the next snapshot")),
            }
        }
    }

    impl Logger for World {
        fn debug(&self, message: &str, context: Option<&LogContext>) {
            self.add(json!(["line", message, context]));
        }
        fn info(&self, message: &str, context: Option<&LogContext>) {
            self.add(json!(["line", message, context]));
            let inside = self.inside_a_line.lock().expect("the callback").clone();
            if let Some(inside) = inside {
                inside(&json!(context).to_string());
            }
        }
        fn warn(&self, message: &str, context: Option<&LogContext>) {
            self.add(json!(["line", message, context]));
        }
        fn error(
            &self,
            message: &str,
            _: Option<&(dyn Error + 'static)>,
            context: Option<&LogContext>,
        ) {
            self.add(json!(["line", message, context]));
        }
        fn child(&self, _: &LogContext) -> Arc<dyn Logger> {
            unreachable!("no child is made")
        }
    }

    /// A controller over the original's setting of a row.
    struct Setting {
        controller: WorkspaceHookReviewController,
        world: Arc<World>,
        clock: FakeClock,
        policy: Arc<InMemoryWorkspaceHookPolicyProvider>,
        coordinator: Arc<WorkspaceHookTrustCoordinator>,
        admission: Arc<WorkspaceHookRuntimeAdmission>,
    }

    impl Setting {
        fn new(row: &Value) -> Self {
            let (options, snapshots) = (&row["options"], &row["snapshots"]);
            let policy = InMemoryWorkspaceHookPolicyProvider::new(None).expect("a policy");
            let policy = Arc::new(policy);
            let coordinator =
                WorkspaceHookTrustCoordinator::new(WorkspaceHookTrustCoordinatorOptions {
                    coordinator_epoch: "epoch-1".to_string(),
                    policy_provider: Some(policy.clone()),
                });
            let coordinator = Arc::new(coordinator.expect("a coordinator"));
            let setting_policy = &options["policy"];
            if !setting_policy.is_null() {
                let set = policy.set_workspace_policy("local:/w", &read(setting_policy));
                set.expect("the policy is set");
            }
            let status = match options["storeStatus"].as_str() {
                Some("corrupt") => WorkspaceHookTrustStoreStatus::Corrupt,
                _ => WorkspaceHookTrustStoreStatus::Missing,
            };
            let state = WorkspaceHookTrustStoreState {
                status,
                recovered_corrupt_path: None,
            };
            let taken = coordinator.replace_persistent_trust_records(&[], &state);
            taken.expect("no records are taken");
            let admission =
                WorkspaceHookRuntimeAdmission::new(WorkspaceHookRuntimeAdmissionOptions {
                    coordinator: coordinator.clone(),
                    enabled: Some(true),
                    logger: None,
                    ready: Arc::new(|_| Ok(())),
                    on_admission_state_changed: None,
                    snapshot: read(&snapshots["first"]),
                });
            let admission = Arc::new(admission);
            let world = Arc::new(World {
                remote_session_id: options["remoteSessionId"].as_str().map(str::to_string),
                next: snapshots.get("next").map(read),
                ..World::default()
            });
            let (store, missing) = (world.clone(), options["store"] == "missing");
            let ready: WorkspaceHookTrustStoreReady = Arc::new(move |_| {
                if missing {
                    return Err(RuntimeError::new("no store"));
                }
                Ok(store.clone())
            });
            let clock = FakeClock::new(1000);
            let ids = AtomicU64::new(0);
            let (played, seen) = (clock.clone(), world.clone());
            let create_id = move || {
                let id = ids.fetch_add(1, Ordering::SeqCst) + 1;
                if id == seen.limit_at_id.load(Ordering::SeqCst) {
                    played.advance(Duration::from_secs(600));
                }
                format!("id-{id}")
            };
            let controller =
                WorkspaceHookReviewController::new(WorkspaceHookReviewControllerOptions {
                    admission: admission.clone(),
                    clock: Arc::new(clock.clone()),
                    app_version: options["appVersion"].as_str().map(str::to_string),
                    coordinator: coordinator.clone(),
                    host: world.clone(),
                    logger: Some(world.clone()),
                    mutation: world.clone(),
                    session_id: "session-1".to_string(),
                    store: ready,
                    now: None,
                    create_id: Some(Arc::new(create_id)),
                });
            Self {
                controller,
                world,
                clock,
                policy,
                coordinator,
                admission,
            }
        }

        /// The target of a step: that of the at-th request, some members replaced.
        fn target(&self, step: &Value) -> WorkspaceHookReviewTarget {
            let at = step["at"].as_u64().expect("an index") as usize;
            let requests = self.world.requests.lock().expect("the requests");
            to_workspace_hook_review_target(&requests[at])
        }

        /// The answer of a command, as the probe writes it.
        fn command(&self, step: &Value) -> Value {
            let cancel = CancelToken::new();
            let answer = match step["do"].as_str().expect("a command") {
                "request" => {
                    let snapshot = self.admission.get_current_snapshot();
                    let member = |name: &str, present: String| {
                        step["with"][name].as_str().map_or(present, str::to_string)
                    };
                    let workspace = member("workspaceIdentity", snapshot.workspace_identity);
                    let bundle = member("bundleDigest", snapshot.bundle_digest);
                    self.controller.request_review(&workspace, &bundle, &cancel)
                }
                "respond" => {
                    let decision =
                        json!({ "action": "trust_selected", "reviewItemIds": step["items"] });
                    self.controller
                        .respond(&self.target(step), &read(&decision), &cancel)
                }
                "toggle" => {
                    let item = step["item"].as_str().expect("an item");
                    let enabled = step["enabled"].as_bool().expect("a switch");
                    let target = self.target(step);
                    let answer = self.controller.toggle(&target, item, enabled, &cancel);
                    let request = answer.as_ref().ok().and_then(|own| own.request.clone());
                    let mut answer = answer_json(answer.map(|own| own.result));
                    if let Some(request) = request {
                        answer["request"] = json!(request);
                    }
                    return answer;
                }
                "revoke" => {
                    let items: Vec<String> = read(&step["items"]);
                    self.controller.revoke(&self.target(step), &items, &cancel)
                }
                "revokeCurrent" => {
                    let snapshot = self.admission.get_current_snapshot();
                    let mut target = json!({
                        "sessionId": "session-1", "workspaceIdentity": snapshot.workspace_identity,
                        "bundleDigest": snapshot.bundle_digest,
                        "hookDeclarationDigests": step["digests"],
                    });
                    for (name, value) in step["with"].as_object().into_iter().flatten() {
                        target[name] = value.clone();
                    }
                    self.controller.revoke_current(&read(&target), &cancel)
                }
                other => unreachable!("no command {other}"),
            };
            answer_json(answer)
        }

        /// A step that is no command.
        fn act(&self, step: &Value, snapshots: &Value) {
            match step["do"].as_str().expect("a step") {
                "tick" => {
                    let time = step["ms"].as_u64().expect("a time");
                    self.clock.advance(Duration::from_millis(time));
                }
                "policy" => {
                    let set = self
                        .policy
                        .set_workspace_policy("local:/w", &read(&step["policy"]));
                    set.expect("the policy is set");
                }
                "replace" => {
                    let name = step["snapshot"].as_str().expect("a name");
                    let replaced = self.admission.replace_snapshot(read(&snapshots[name]));
                    replaced.expect("the snapshot is replaced");
                }
                "next" => {
                    let part = step["part"].as_str().expect("a part").to_string();
                    let mut acts = self.world.acts.lock().expect("the acts");
                    acts.insert(part, step["act"].clone());
                }
                "release" => self.world.release.set(),
                "hostFails" => self.world.emit_fails.store(true, Ordering::SeqCst),
                other => unreachable!("no step {other}"),
            }
        }

        /// Everything that a step set off has come to rest: the entry into the gate waits for the
        /// supervisors of a review that is over.
        fn rest(&self) {
            let entered = self.controller.enter_gate(&CancelToken::new());
            entered.expect("the supervisors end");
        }

        /// Plays the steps of a row; the answers of its commands.
        fn play(&self, row: &Value) -> Vec<Value> {
            std::thread::scope(|scope| {
                let mut answers = Vec::new();
                let mut started = Vec::new();
                for step in row["steps"].as_array().expect("the steps") {
                    let is_command = matches!(
                        step["do"].as_str(),
                        Some("request" | "respond" | "toggle" | "revoke" | "revokeCurrent")
                    );
                    if !is_command {
                        self.act(step, &row["snapshots"]);
                    } else if step["background"] == true {
                        started.push((answers.len(), scope.spawn(|| self.command(step))));
                        answers.push(Value::Null);
                        // The first one is held in its part, the others wait in the queue.
                        let waiting = || self.controller.queue.lock().waiting.len();
                        let arrived =
                            || self.world.holding.is_set() && waiting() + 1 >= started.len();
                        if !comes_true(arrived) {
                            // What waits is let go, so that the row ends and is told as wrong.
                            self.world.release.set();
                        }
                    } else {
                        answers.push(self.command(step));
                    }
                    if step["do"] == "release" {
                        for (index, command) in started.drain(..) {
                            answers[index] = command.join().expect("an answer");
                        }
                    }
                    self.rest();
                }
                answers
            })
        }

        fn after(&self) -> Value {
            let snapshot = self.admission.get_current_snapshot();
            let evaluation = self.coordinator.evaluate_snapshot(&snapshot);
            let items = evaluation.expect("an evaluation").items;
            let states: Vec<_> = items.iter().map(|item| item.trust_state).collect();
            let flow = self.controller.registry.get_current_flow("session-1");
            let flow = flow.map(|flow| {
                json!({ "generation": flow.request().generation, "state": flow.state().state })
            });
            json!({
                "bundleDigest": snapshot.bundle_digest, "states": states, "flow": flow,
                "held": *self.world.held.lock().expect("the records"),
            })
        }
    }

    fn answer_json(answer: Result<WorkspaceHookReviewCommandResult, RuntimeError>) -> Value {
        match answer {
            Ok(WorkspaceHookReviewCommandResult::Accepted { review_item_ids }) => {
                json!({ "accepted": true, "reviewItemIds": review_item_ids })
            }
            Ok(WorkspaceHookReviewCommandResult::Refused { reason_code }) => {
                json!({ "accepted": false, "reasonCode": reason_code })
            }
            Err(error) => json!({ "throws": error.message() }),
        }
    }

    /// The first place in which two lists differ, by its kind.
    fn differs(expected: &Value, got: &[Value]) -> Option<String> {
        let expected = expected.as_array().expect("a list");
        let same = |place: usize| match (expected.get(place), got.get(place)) {
            (Some(expected), Some(got)) => to_string(expected) == to_string(got),
            _ => false,
        };
        let place = (0..expected.len().max(got.len())).find(|place| !same(*place))?;
        Some(format!(
            "{place} of {} against {}",
            got.len(),
            expected.len()
        ))
    }

    /// The setting of a row, without its steps.
    fn setting_of(name: &str) -> Arc<Setting> {
        let record = include_str!("../../../../lanes/t23/hook_review_controller_probe.out");
        let mut rows = record
            .lines()
            .map(|line| serde_json::from_str::<Value>(line).expect("a row"));
        let row = rows.find(|row| row["case"] == name).expect("the row");
        Arc::new(Setting::new(&row))
    }

    /// The five commands, each on the first review and its first hook.
    fn five_commands() -> [Value; 5] {
        [
            json!({ "do": "request" }),
            json!({ "do": "respond", "at": 0, "items": ["item-0"] }),
            json!({ "do": "toggle", "at": 0, "item": "item-0", "enabled": false }),
            json!({ "do": "revoke", "at": 0, "items": ["item-0"] }),
            json!({ "do": "revokeCurrent", "digests": ["0".repeat(64)] }),
        ]
    }

    /// The types of the events that left, in order.
    fn events(setting: &Setting) -> Vec<String> {
        let log = setting.world.log.lock().expect("the log");
        let emits = log.iter().filter(|seen| seen[0] == "emit");
        let kinds = emits.filter_map(|seen| seen[1]["type"].as_str());
        kinds
            .map(|kind| kind.replace("workspace_hook_", ""))
            .collect()
    }

    /// A command from outside, on a thread of its own.
    fn ask(setting: &Arc<Setting>, step: &Value) -> Value {
        let (setting, step) = (setting.clone(), step.clone());
        within(TEST_LIMIT, move || setting.command(&step)).expect("an answer in time")
    }

    fn supervisors_alive() -> usize {
        let live = registry::live();
        live.iter()
            .filter(|name| *name == "workspace-hook-review")
            .count()
    }

    /// Condition 2: a request of a review from inside an emit runs nested, a queued command is
    /// refused at once, on the thread of a command as on that of a supervisor.
    #[test]
    fn a_call_from_inside_an_emit_never_waits_for_itself() {
        let _one = one_at_a_time();
        let setting = setting_of("toggle");
        let seen = Arc::new(Mutex::new(Vec::new()));
        let (inside, told) = (Arc::downgrade(&setting), seen.clone());
        *setting.world.inside.lock().expect("the callback") = Some(Arc::new(move |_| {
            let Some(setting) = inside.upgrade() else {
                return;
            };
            let answers = five_commands().map(|step| setting.command(&step));
            told.lock().expect("the answers").push(json!(answers));
        }));
        let accepted = json!({ "accepted": true, "reviewItemIds": [] });
        let refused = json!({ "throws": INSIDE_AN_EMIT });
        assert_eq!(ask(&setting, &five_commands()[0]), accepted);
        // One review, one supervisor, though it was asked for twice.
        assert_eq!(events(&setting), ["review_requested"]);
        assert_eq!(setting.controller.lock().supervisors.len(), 1);
        // The emits of a queued command.
        assert_eq!(ask(&setting, &five_commands()[1])["accepted"], true);
        let all = ["review_requested", "review_settled", "admission_updated"];
        assert_eq!(events(&setting), all);
        let expected = json!([accepted, refused, refused, refused, refused]);
        assert_eq!(*seen.lock().expect("the answers"), vec![expected; 3]);

        // The emit of a supervisor, whose thread is itself one of those that the gate waits for.
        let setting = setting_of("toggle");
        let inside = Arc::downgrade(&setting);
        *setting.world.inside.lock().expect("the callback") = Some(Arc::new(move |event| {
            if let (Some(setting), "workspace_hook_review_settled") = (inside.upgrade(), event) {
                let answer = setting.command(&five_commands()[0]);
                setting.world.add(json!(["nested", answer]));
            }
        }));
        ask(&setting, &five_commands()[0]);
        setting.clock.advance(Duration::from_secs(600));
        let nested = json!(["nested", accepted]);
        assert!(comes_true(|| {
            let log = setting.world.log.lock().expect("the log");
            log.contains(&nested)
        }));
        let all = ["review_requested", "review_settled", "review_requested"];
        assert_eq!(events(&setting), all);
    }

    /// Condition 3: a supervisor that does not come back from its emit holds the gate for the
    /// limit and no longer; no new review is opened, and one is once it has come back.
    #[test]
    fn a_supervisor_that_does_not_end_lets_no_review_begin() {
        let _one = one_at_a_time();
        let setting = setting_of("toggle");
        let inside = Arc::downgrade(&setting);
        *setting.world.inside.lock().expect("the callback") = Some(Arc::new(move |event| {
            if let (Some(setting), "workspace_hook_review_settled") = (inside.upgrade(), event) {
                setting.world.holding.set();
                comes_true(|| setting.world.release.is_set());
            }
        }));
        let request = &five_commands()[0];
        ask(&setting, request);
        setting.clock.advance(Duration::from_secs(600));
        assert!(comes_true(|| setting.world.holding.is_set()));

        let (told, answer) = std::sync::mpsc::channel();
        let (asking, step) = (setting.clone(), request.clone());
        std::thread::spawn(move || told.send(asking.command(&step)));
        // The only timer left is that of the limit.
        let (seconds, got) = (AtomicU64::new(0), Mutex::new(None));
        let answered = comes_true(|| {
            if setting.clock.pending_tasks() > 0 {
                setting.clock.advance(Duration::from_secs(1));
                seconds.fetch_add(1, Ordering::SeqCst);
            }
            let mut got = got.lock().expect("the answer");
            *got = answer.try_recv().ok();
            got.is_some()
        });
        assert!(answered, "the limit does not end the wait");
        let got = got.into_inner().expect("the answer");
        assert_eq!(got, Some(json!({ "throws": SUPERVISOR_STUCK })));
        assert_eq!(seconds.into_inner(), SUPERVISOR_LIMIT.as_secs());
        assert_eq!(events(&setting), ["review_requested", "review_settled"]);

        setting.world.release.set();
        assert_eq!(ask(&setting, request)["accepted"], true);
        let all = ["review_requested", "review_settled", "review_requested"];
        assert_eq!(events(&setting), all);
    }

    /// Condition 4: after `dispose` every call answers one error, those that wait and the one that
    /// works too, and no thread of the controller is left.
    #[test]
    fn after_dispose_nothing_runs_and_every_call_says_so() {
        let _one = one_at_a_time();
        let setting = setting_of("toggle");
        let [request, _, toggle, _, revoke_current] = five_commands();
        ask(&setting, &request);
        // Its own: tests of other files have supervisors of theirs at the same time.
        assert_eq!(setting.controller.lock().supervisors.len(), 1);
        let bundle = setting.admission.get_current_snapshot().bundle_digest;
        let held = ("toggle".to_string(), json!({ "held": true }));
        setting.world.acts.lock().expect("the acts").extend([held]);
        let start = |step: Value| {
            let (told, answer) = std::sync::mpsc::channel();
            let setting = setting.clone();
            std::thread::spawn(move || told.send(setting.command(&step)));
            answer
        };
        let working = start(toggle);
        assert!(comes_true(|| setting.world.holding.is_set()));
        let waiting = start(revoke_current);
        assert!(comes_true(
            || setting.controller.queue.lock().waiting.len() == 1
        ));

        let disposed = json!({ "throws": DISPOSED });
        let disposing = setting.clone();
        let done = within(TEST_LIMIT, move || disposing.controller.dispose());
        assert_eq!(done, Some(()));
        assert!(comes_true(|| supervisors_alive() == 0), "a thread is left");
        assert_eq!(waiting.recv_timeout(TEST_LIMIT), Ok(disposed.clone()));
        setting.world.release.set();
        assert_eq!(working.recv_timeout(TEST_LIMIT), Ok(disposed.clone()));
        // The new bundle came too late: the old one stays, and invalid.
        let present = setting.admission.get_current_snapshot().bundle_digest;
        assert_eq!(present, bundle);
        for step in five_commands() {
            assert_eq!(ask(&setting, &step), disposed, "{}", step["do"]);
        }
        setting.controller.dispose();
        assert!(comes_true(|| supervisors_alive() == 0), "a thread is left");
        assert_eq!(events(&setting), ["review_requested"]);
    }

    /// The limit takes the pending review after a toggle has seen it and before another takes its
    /// place: the third id is that of the interaction that would have done so. The timeout is told,
    /// a new review begins, and it has a supervisor of its own.
    #[test]
    fn a_limit_in_the_middle_of_a_refresh_leaves_a_review_that_is_watched() {
        let _one = one_at_a_time();
        let setting = setting_of("toggle");
        ask(&setting, &five_commands()[0]);
        setting.world.limit_at_id.store(3, Ordering::SeqCst);
        ask(&setting, &five_commands()[2]);
        let mut told = vec![
            "review_requested",
            "review_settled",
            "review_requested",
            "admission_updated",
        ];
        assert_eq!(events(&setting), told);
        setting.clock.advance(Duration::from_secs(600));
        told.push("review_settled");
        let watched = comes_true(|| events(&setting) == told);
        assert!(watched, "{:?}", events(&setting));
        setting.controller.dispose();
    }

    /// The limit of the review that takes another's place passes between `supersede` and the emit
    /// of Superseded, inside the line of the telemetry that stands there. The timeout waits for
    /// that emit. In the original no timer can fire between the two.
    #[test]
    fn a_limit_before_superseded_is_told_after_it() {
        let _one = one_at_a_time();
        let setting = setting_of("toggle");
        ask(&setting, &five_commands()[0]);
        let (held, passed) = (Arc::downgrade(&setting), AtomicBool::new(false));
        *setting.world.inside_a_line.lock().expect("the callback") = Some(Arc::new(move |line| {
            let Some(setting) = held.upgrade().filter(|_| line.contains("superseded")) else {
                return;
            };
            if passed.swap(true, Ordering::SeqCst) {
                return;
            }
            setting.clock.advance(Duration::from_secs(600));
            // Time enough for a supervisor that does not wait.
            for _ in 0..60 {
                if events(&setting).len() > 1 {
                    break;
                }
                std::thread::sleep(Duration::from_millis(5));
            }
        }));
        ask(&setting, &five_commands()[2]);
        let told = [
            "review_requested",
            "review_superseded",
            "review_settled",
            "review_requested",
            "admission_updated",
        ];
        assert_eq!(events(&setting), told);
        setting.controller.dispose();
    }

    /// An emit of Superseded that does not return, with the limit of the new review passed: the
    /// supervisor that waits for the announcement ends with `dispose` and tells nothing.
    #[test]
    fn dispose_ends_the_wait_for_an_announcement() {
        let _one = one_at_a_time();
        let setting = setting_of("toggle");
        ask(&setting, &five_commands()[0]);
        let held = Arc::downgrade(&setting);
        *setting.world.inside.lock().expect("the callback") = Some(Arc::new(move |event| {
            if let Some(setting) = held.upgrade().filter(|_| event.ends_with("superseded")) {
                setting.clock.advance(Duration::from_secs(600));
                setting.world.holding.set();
                assert!(comes_true(|| setting.world.release.is_set()), "released");
            }
        }));
        let caller = setting.clone();
        let caller = std::thread::spawn(move || ask(&caller, &five_commands()[2]));
        assert!(comes_true(|| setting.world.holding.is_set()), "in the emit");
        let app = setting.clone();
        let ended = within(TEST_LIMIT, move || app.controller.dispose());
        let told = events(&setting);
        setting.world.release.set();
        caller.join().expect("the caller ends");
        assert!(ended.is_some(), "dispose hangs");
        assert_eq!(told, ["review_requested", "review_superseded"]);
    }

    /// What condition 7 asks of the events of a run: a review is told as begun before any end of
    /// it, and none begins before an end of the one before it. Counts the ends of each kind.
    ///
    /// One end may come before its Requested, as in the original (read, not probed): a review that
    /// took another's place runs into its limit while Superseded is told. There its timer runs from
    /// `supersede` on (workspace-hook-review-flow.ts line 230), the controller waits for that emit
    /// (workspace-hook-review-controller.ts line 458) before the one of Requested (line 466), and
    /// the supervisor, which follows the chain, tells of the timeout in between
    /// (workspace-hook-review-supervisor.ts lines 28 to 43).
    fn check_order(log: &[Value], ends: &mut HashMap<String, u64>) -> Result<(), String> {
        let (mut begun, mut over) = (Vec::<String>::new(), Vec::<String>::new());
        let mut announced = None;
        for seen in log.iter().filter(|seen| seen[0] == "emit") {
            let (kind, payload) = (seen[1]["type"].as_str(), &seen[1]["payload"]);
            let of = |id: &Value| id.as_str().expect("an interaction").to_string();
            if kind == Some("workspace_hook_review_requested") {
                if begun.last().is_some_and(|last| !over.contains(last)) {
                    return Err("a review begins before the end of the one before it".to_string());
                }
                begun.push(of(&payload["request"]["interactionId"]));
            } else if kind != Some("workspace_hook_admission_updated") {
                let id = of(&payload["interactionId"]);
                let state = payload["state"].as_str().unwrap_or("superseded");
                let early = state == "timed_out" && announced.as_ref() == Some(&id);
                if !begun.contains(&id) && !early {
                    return Err(format!("{state} before its Requested"));
                }
                if state == "superseded" {
                    announced = Some(of(&payload["supersededByInteractionId"]));
                }
                over.push(id);
                *ends.entry(state.to_string()).or_default() += 1;
            }
        }
        if over.iter().any(|id| !begun.contains(id)) {
            return Err("an end without its Requested".to_string());
        }
        match begun.last() {
            Some(last) if !over.contains(last) => Err("the last review has no end".to_string()),
            _ => Ok(()),
        }
    }

    /// The events of the reviews in a log: how each was told, and the number of its interaction.
    fn in_short(log: &[Value]) -> String {
        let emits = log.iter().filter(|seen| seen[0] == "emit");
        let told = emits.filter_map(|seen| {
            let payload = &seen[1]["payload"];
            let request = &payload["request"]["interactionId"];
            let id = request.as_str().or(payload["interactionId"].as_str())?;
            let state = payload["state"].as_str();
            let kind = state.unwrap_or(if request.is_string() {
                "begins"
            } else {
                "superseded"
            });
            Some(format!("{kind} {}", id.rsplit(['-', ':']).next()?))
        });
        told.collect::<Vec<_>>().join(", ")
    }

    /// Four callers with six commands each, and a clock that three times passes the limit of a
    /// review. The log at the end.
    ///
    /// Time jumps at any moment, also in the middle of a command.
    fn many_commands(seed: u64) -> Vec<Value> {
        let setting = setting_of("toggle");
        std::thread::scope(|scope| {
            for caller in 0..4 {
                let setting = &setting;
                scope.spawn(move || {
                    let mut draw = seed * 4 + caller;
                    for _ in 0..6 {
                        draw = draw
                            .wrapping_mul(6364136223846793005)
                            .wrapping_add(1442695040888963407);
                        let asked = setting.world.requests.lock().expect("the requests").len();
                        // A command on a review needs one; the last one that was told is taken.
                        let choice = if asked == 0 {
                            0
                        } else {
                            (draw >> 33) as usize % 6
                        };
                        let mut step = five_commands()[choice.saturating_sub(1)].clone();
                        if step["at"].is_u64() {
                            step["at"] = json!(asked - 1);
                        }
                        setting.command(&step);
                    }
                });
            }
            scope.spawn(|| {
                for _ in 0..3 {
                    (0..200).for_each(|_| std::thread::yield_now());
                    setting.clock.advance(Duration::from_secs(600));
                }
            });
        });
        setting.clock.advance(Duration::from_secs(600));
        setting.rest();
        setting.controller.dispose();
        setting.world.log.lock().expect("the log").clone()
    }

    /// Condition 7: 400 runs, 16 at once.
    #[test]
    fn many_callers_at_once_keep_the_order_of_the_events() {
        let _one = one_at_a_time();
        let workers: Vec<_> = (0..16)
            .map(|worker| {
                std::thread::spawn(move || {
                    let (mut wrong, mut ends) = (Vec::new(), HashMap::new());
                    for run in (worker..400).step_by(16) {
                        let told = within(3 * TEST_LIMIT, move || many_commands(run));
                        let told = told.ok_or_else(|| "it hangs or panics".to_string());
                        let checked = told.and_then(|log| {
                            let checked = check_order(&log, &mut ends);
                            checked.map_err(|error| format!("{error}: {}", in_short(&log)))
                        });
                        if let Err(error) = checked {
                            wrong.push(format!("run {run}: {error}"));
                            break;
                        }
                    }
                    (wrong, ends)
                })
            })
            .collect();
        let (mut wrong, mut ends) = (Vec::new(), HashMap::<String, u64>::new());
        for worker in workers {
            let (failed, told) = worker.join().expect("a worker");
            wrong.extend(failed);
            for (kind, count) in told {
                *ends.entry(kind).or_default() += count;
            }
        }
        let first = &wrong[..wrong.len().min(5)];
        assert!(wrong.is_empty(), "{}: {first:?}", wrong.len());
        // The runs do meet every way in which a review ends here.
        for kind in ["resolved", "superseded", "timed_out"] {
            assert!(ends.contains_key(kind), "no review was {kind}");
        }
        assert!(comes_true(|| supervisors_alive() == 0), "a thread is left");
    }

    /// lanes/t23/hook_review_controller_probe.out: the original's reviews, each with its answers,
    /// the whole ordered list of what was seen outside, and what is held after.
    #[test]
    fn the_reviews_are_those_of_the_original() {
        let _one = one_at_a_time();
        let record = include_str!("../../../../lanes/t23/hook_review_controller_probe.out");
        let (mut asked, mut wrong) = (0, Vec::new());
        for line in record.lines() {
            let row: Value = serde_json::from_str(line).expect("a row");
            asked += 1;
            let played = row.clone();
            let played = within(3 * TEST_LIMIT, move || {
                let setting = Setting::new(&played);
                let answers = setting.play(&played);
                (setting, answers)
            });
            let Some((setting, answers)) = played else {
                panic!("{} hangs or panics", row["case"]);
            };
            let log = setting.world.log.lock().expect("the log").clone();
            if let Some(place) = differs(&row["answers"], &answers) {
                wrong.push(format!("{}: answers {place}", row["case"]));
            }
            if let Some(place) = differs(&row["log"], &log) {
                wrong.push(format!("{}: log {place}", row["case"]));
            }
            if to_string(&row["after"]) != to_string(&setting.after()) {
                wrong.push(format!("{}: after", row["case"]));
            }
        }
        let first = &wrong[..wrong.len().min(5)];
        assert!(wrong.is_empty(), "{} in {asked}: {first:?}", wrong.len());
        assert_eq!(asked, 61);
    }
}
