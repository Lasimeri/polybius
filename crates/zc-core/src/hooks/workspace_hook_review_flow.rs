//! Port of `apps/zcode-cli/packages/core/src/hooks/workspace-hook-review-flow.ts` (315 lines):
//! the runtime-owned registry of Workspace Hook review generations (one current flow per
//! session, superseded explicitly, settled once by a decision, a failure, a close or its
//! deadline).
//!
//! Differences:
//! - The registry takes the clock (`Arc<dyn Clock>`) the TypeScript reads globally
//!   (`setTimeout`, `Date.now()`); `unref` has no counterpart.
//! - `MutableWorkspaceHookReviewFlow` is the shared flow (`Arc`); its `public` object is
//!   [`WorkspaceHookReviewFlow`], a handle to the same `Arc` whose equality is identity (the
//!   test's `toBe`). `request` is a field, `state` a live copy (the getter), `result` a blocking
//!   wait on a [`Latch`] set once with the outcome (`Promise<WorkspaceHookReviewOutcome>`).
//! - The registry map is one mutex; every method is one critical section (JavaScript runs each
//!   synchronously). The timer task touches only its flow (through a `Weak`), never the map, so
//!   it can settle a flow in the middle of such a section: `settle` asks and settles in one step
//!   and answers whether it did, and `resolve`, `fail` and `closeWithoutDecision` then answer as
//!   for a review that was over when they began.
//! - RECORDED DEVIATION: `supersede` of a review that is settled opens nothing and answers `None`.
//!   The original's opens the replacement also then; its one caller looks first, in the same turn,
//!   and so never does, and the port makes that look and that act one step.
//! - `schema.parse(...)` throws: the methods that parse return `Result<_, ContractsError>`, and
//!   the thrown `Error`s are `ContractsError::Failed` with the same text. A parse failure inside
//!   the timer would be an uncaught exception in JavaScript; there it is dropped.
//! - `WorkspaceHookReviewResolveResult` is an enum; its `reasonCode` is the shared
//!   [`WorkspaceHookReasonCode`] (only `ReviewSuperseded` and `SnapshotMismatch` occur).

use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex, MutexGuard, Weak};
use std::time::Duration;

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use zc_contracts::errors::index::{ContractsError, parse_as};
use zc_contracts::hooks::{
    WorkspaceHookReasonCode, WorkspaceHookReviewFlowState, WorkspaceHookReviewFlowStatus,
    workspace_hook_review_flow_state_schema,
};
use zc_rt::clock::{Clock, Scheduled};
use zc_rt::latch::Latch;
use zc_rt::{CancelToken, RtResult};
use zc_shared::zcode_protocol_v4::workspace_hook_review::{
    WorkspaceHookReviewAction, WorkspaceHookReviewDecision, WorkspaceHookReviewRequestPayload,
    workspace_hook_review_decision_schema, workspace_hook_review_request_payload_schema,
};

/// `WorkspaceHookReviewTarget`: the generation and snapshot a response is addressed to.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkspaceHookReviewTarget {
    /// The session.
    pub session_id: String,
    /// The task.
    pub task_id: String,
    /// The run.
    pub run_id: String,
    /// The remote session.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub remote_session_id: Option<String>,
    /// The workspace identity.
    pub workspace_identity: String,
    /// The SHA-256 of the hook bundle.
    pub bundle_digest: String,
    /// The review flow.
    pub review_flow_id: String,
    /// The flow generation.
    pub generation: u64,
    /// The interaction.
    pub interaction_id: String,
}

/// `WorkspaceHookReviewOutcome["action"]`: the decision's action or `"no_change"`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum WorkspaceHookReviewOutcomeAction {
    /// `"trust_selected"`
    #[serde(rename = "trust_selected")]
    TrustSelected,
    /// `"no_change"`
    #[serde(rename = "no_change")]
    NoChange,
}

/// `WorkspaceHookReviewOutcome`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkspaceHookReviewOutcome {
    /// What the review decided.
    pub action: WorkspaceHookReviewOutcomeAction,
    /// The trusted review items.
    pub review_item_ids: Vec<String>,
    /// Why nothing changed, when nothing did.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason_code: Option<WorkspaceHookReasonCode>,
}

/// `WorkspaceHookReviewResolveResult`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum WorkspaceHookReviewResolveResult {
    /// `{ accepted: true, reviewItemIds }`
    Accepted {
        /// The review items the decision names, without duplicates.
        review_item_ids: Vec<String>,
    },
    /// `{ accepted: false, reasonCode }`: `workspace_hooks_review_superseded` or
    /// `workspace_hooks_snapshot_mismatch`.
    Rejected {
        /// Why the decision was refused.
        reason_code: WorkspaceHookReasonCode,
    },
}

impl WorkspaceHookReviewResolveResult {
    /// `accepted`.
    pub fn accepted(&self) -> bool {
        matches!(self, WorkspaceHookReviewResolveResult::Accepted { .. })
    }
}

/// `WorkspaceHookReviewFlow`: the public view of one review generation.
#[derive(Clone)]
pub struct WorkspaceHookReviewFlow {
    flow: Arc<MutableWorkspaceHookReviewFlow>,
}

impl std::fmt::Debug for WorkspaceHookReviewFlow {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("WorkspaceHookReviewFlow")
            .field("request", &self.flow.request)
            .field("state", &self.state())
            .finish()
    }
}

impl PartialEq for WorkspaceHookReviewFlow {
    /// Identity of the flow (JavaScript object identity).
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.flow, &other.flow)
    }
}

impl WorkspaceHookReviewFlow {
    /// `request`.
    pub fn request(&self) -> &WorkspaceHookReviewRequestPayload {
        &self.flow.request
    }

    /// `state`: a copy of the current state.
    pub fn state(&self) -> WorkspaceHookReviewFlowState {
        self.flow.lock().state.clone()
    }

    /// `await result`: blocks until the flow is settled.
    pub fn result(&self, cancel: &CancelToken) -> RtResult<WorkspaceHookReviewOutcome> {
        self.flow.result.wait(cancel)?;
        Ok(self
            .flow
            .outcome
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .clone()
            .expect("a set result latch has its outcome stored before it"))
    }
}

/// `MutableWorkspaceHookReviewFlow`.
struct MutableWorkspaceHookReviewFlow {
    request: WorkspaceHookReviewRequestPayload,
    result: Latch,
    outcome: Mutex<Option<WorkspaceHookReviewOutcome>>,
    mutable: Mutex<MutableFlowState>,
}

/// The fields of the flow that change: its state and its timer (`timer?`; dropping the
/// handle is `clearTimeout`).
struct MutableFlowState {
    state: WorkspaceHookReviewFlowState,
    timer: Option<Scheduled>,
}

impl MutableWorkspaceHookReviewFlow {
    fn lock(&self) -> MutexGuard<'_, MutableFlowState> {
        self.mutable
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    /// `resolveResult(outcome)`: the first call wins.
    fn resolve_result(&self, outcome: WorkspaceHookReviewOutcome) {
        {
            let mut slot = self
                .outcome
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            if slot.is_some() {
                return;
            }
            *slot = Some(outcome);
        }
        self.result.set();
    }

    fn public(self: &Arc<Self>) -> WorkspaceHookReviewFlow {
        WorkspaceHookReviewFlow {
            flow: Arc::clone(self),
        }
    }
}

/// The input of `settle`.
struct SettleInput {
    state: WorkspaceHookReviewFlowStatus,
    superseded_by_interaction_id: Option<String>,
    outcome: WorkspaceHookReviewOutcome,
}

/// `WorkspaceHookReviewFlowRegistry`: runtime-owned review generation registry. It contains no
/// persistence or UI behavior.
pub struct WorkspaceHookReviewFlowRegistry {
    clock: Arc<dyn Clock>,
    current_by_session: Mutex<HashMap<String, Arc<MutableWorkspaceHookReviewFlow>>>,
}

impl std::fmt::Debug for WorkspaceHookReviewFlowRegistry {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("WorkspaceHookReviewFlowRegistry")
            .finish_non_exhaustive()
    }
}

impl WorkspaceHookReviewFlowRegistry {
    /// `new WorkspaceHookReviewFlowRegistry()` with the clock its timers use.
    pub fn new(clock: Arc<dyn Clock>) -> Self {
        WorkspaceHookReviewFlowRegistry {
            clock,
            current_by_session: Mutex::new(HashMap::new()),
        }
    }

    fn sessions(&self) -> MutexGuard<'_, HashMap<String, Arc<MutableWorkspaceHookReviewFlow>>> {
        self.current_by_session
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    /// `open(value)`: the pending flow of the same generation, or a new current flow.
    pub fn open(
        &self,
        value: &WorkspaceHookReviewRequestPayload,
    ) -> Result<WorkspaceHookReviewFlow, ContractsError> {
        let request = parse_request(value)?;
        let mut sessions = self.sessions();
        if let Some(current) = sessions.get(&request.session_id)
            && current.lock().state.state == WorkspaceHookReviewFlowStatus::Pending
        {
            if same_generation(&current.request, &request) {
                return Ok(current.public());
            }
            return Err(ContractsError::Failed(
                "A pending Workspace Hook review must be superseded explicitly".into(),
            ));
        }
        let flow = self.create_flow(request)?;
        sessions.insert(flow.request.session_id.clone(), Arc::clone(&flow));
        Ok(flow.public())
    }

    /// `supersede(target, replacement)`: settles the current generation as superseded and
    /// opens the replacement. `None`: the current generation is no longer pending; nothing was
    /// settled and nothing opened.
    pub fn supersede(
        &self,
        target: &WorkspaceHookReviewTarget,
        replacement: &WorkspaceHookReviewRequestPayload,
    ) -> Result<Option<WorkspaceHookReviewFlow>, ContractsError> {
        let mut sessions = self.sessions();
        let current = match sessions.get(&target.session_id) {
            Some(current) if matches_generation(&current.request, target) => Arc::clone(current),
            _ => {
                return Err(ContractsError::Failed(
                    "Cannot supersede an unknown Workspace Hook review generation".into(),
                ));
            }
        };
        let next_request = parse_request(replacement)?;
        if next_request.session_id != current.request.session_id
            || next_request.review_flow_id != current.request.review_flow_id
            || next_request.generation <= current.request.generation
        {
            return Err(ContractsError::Failed(
                "Replacement must advance the same Workspace Hook review flow".into(),
            ));
        }
        let settled = settle(
            &current,
            SettleInput {
                state: WorkspaceHookReviewFlowStatus::Superseded,
                superseded_by_interaction_id: Some(next_request.interaction_id.clone()),
                outcome: WorkspaceHookReviewOutcome {
                    action: WorkspaceHookReviewOutcomeAction::NoChange,
                    review_item_ids: Vec::new(),
                    reason_code: Some(WorkspaceHookReasonCode::ReviewSuperseded),
                },
            },
        )?;
        if !settled {
            return Ok(None);
        }
        let next = self.create_flow(next_request)?;
        sessions.insert(next.request.session_id.clone(), Arc::clone(&next));
        Ok(Some(next.public()))
    }

    /// `validate(target, decisionValue)`.
    pub fn validate(
        &self,
        target: &WorkspaceHookReviewTarget,
        decision_value: &WorkspaceHookReviewDecision,
    ) -> Result<WorkspaceHookReviewResolveResult, ContractsError> {
        let sessions = self.sessions();
        validate_current(sessions.get(&target.session_id), target, decision_value)
    }

    /// `resolve(target, decisionValue)`: settles the current generation with the decision when
    /// it validates.
    pub fn resolve(
        &self,
        target: &WorkspaceHookReviewTarget,
        decision_value: &WorkspaceHookReviewDecision,
    ) -> Result<WorkspaceHookReviewResolveResult, ContractsError> {
        let sessions = self.sessions();
        let validation =
            validate_current(sessions.get(&target.session_id), target, decision_value)?;
        let WorkspaceHookReviewResolveResult::Accepted { review_item_ids } = &validation else {
            return Ok(validation);
        };
        let Some(current) = sessions.get(&target.session_id) else {
            return Ok(WorkspaceHookReviewResolveResult::Rejected {
                reason_code: WorkspaceHookReasonCode::ReviewSuperseded,
            });
        };
        let decision = parse_decision(decision_value)?;
        let settled = settle(
            current,
            SettleInput {
                state: WorkspaceHookReviewFlowStatus::Resolved,
                superseded_by_interaction_id: None,
                outcome: WorkspaceHookReviewOutcome {
                    action: match decision.action {
                        WorkspaceHookReviewAction::TrustSelected => {
                            WorkspaceHookReviewOutcomeAction::TrustSelected
                        }
                    },
                    review_item_ids: review_item_ids.clone(),
                    reason_code: None,
                },
            },
        )?;
        if !settled {
            return Ok(WorkspaceHookReviewResolveResult::Rejected {
                reason_code: WorkspaceHookReasonCode::ReviewSuperseded,
            });
        }
        Ok(validation)
    }

    /// `fail(target, reasonCode)`: cancels the current pending generation of that snapshot.
    pub fn fail(
        &self,
        target: &WorkspaceHookReviewTarget,
        reason_code: WorkspaceHookReasonCode,
    ) -> Result<bool, ContractsError> {
        let sessions = self.sessions();
        let Some(current) = settleable(sessions.get(&target.session_id), target) else {
            return Ok(false);
        };
        settle(
            current,
            SettleInput {
                state: WorkspaceHookReviewFlowStatus::Cancelled,
                superseded_by_interaction_id: None,
                outcome: WorkspaceHookReviewOutcome {
                    action: WorkspaceHookReviewOutcomeAction::NoChange,
                    review_item_ids: Vec::new(),
                    reason_code: Some(reason_code),
                },
            },
        )
    }

    /// `closeWithoutDecision(target)`: resolves the current pending generation with no change.
    pub fn close_without_decision(
        &self,
        target: &WorkspaceHookReviewTarget,
    ) -> Result<bool, ContractsError> {
        let sessions = self.sessions();
        let Some(current) = settleable(sessions.get(&target.session_id), target) else {
            return Ok(false);
        };
        settle(
            current,
            SettleInput {
                state: WorkspaceHookReviewFlowStatus::Resolved,
                superseded_by_interaction_id: None,
                outcome: WorkspaceHookReviewOutcome {
                    action: WorkspaceHookReviewOutcomeAction::NoChange,
                    review_item_ids: Vec::new(),
                    reason_code: None,
                },
            },
        )
    }

    /// `getCurrentFlow(sessionId)`.
    pub fn get_current_flow(&self, session_id: &str) -> Option<WorkspaceHookReviewFlow> {
        self.sessions().get(session_id).map(|flow| flow.public())
    }

    /// `getCurrent(sessionId)`: a copy of the current state.
    pub fn get_current(&self, session_id: &str) -> Option<WorkspaceHookReviewFlowState> {
        self.sessions()
            .get(session_id)
            .map(|flow| flow.lock().state.clone())
    }

    fn create_flow(
        &self,
        request: WorkspaceHookReviewRequestPayload,
    ) -> Result<Arc<MutableWorkspaceHookReviewFlow>, ContractsError> {
        let state: WorkspaceHookReviewFlowState = parse_as(
            &workspace_hook_review_flow_state_schema(),
            &json!({
                "reviewFlowId": request.review_flow_id,
                "generation": request.generation,
                "interactionId": request.interaction_id,
                "sessionId": request.session_id,
                "workspaceIdentity": request.workspace_identity,
                "bundleDigest": request.bundle_digest,
                "state": WorkspaceHookReviewFlowStatus::Pending.as_str(),
                "createdAt": js_number(request.created_at),
                "deadlineAt": js_number(request.deadline_at),
            }),
        )?;
        let delay_ms = (request.deadline_at - self.clock.wall_ms() as f64).max(0.0);
        let flow = Arc::new(MutableWorkspaceHookReviewFlow {
            request,
            result: Latch::new(),
            outcome: Mutex::new(None),
            mutable: Mutex::new(MutableFlowState { state, timer: None }),
        });
        let weak: Weak<MutableWorkspaceHookReviewFlow> = Arc::downgrade(&flow);
        let timer = self.clock.schedule(
            Duration::from_millis(delay_ms as u64),
            Box::new(move || {
                let Some(flow) = weak.upgrade() else {
                    return;
                };
                // The timer's own question, "pending?", is asked by `settle`; whether it did
                // anything concerns nobody here. A parse failure would be an uncaught exception
                // of a JavaScript timer.
                let _ = settle(
                    &flow,
                    SettleInput {
                        state: WorkspaceHookReviewFlowStatus::TimedOut,
                        superseded_by_interaction_id: None,
                        outcome: WorkspaceHookReviewOutcome {
                            action: WorkspaceHookReviewOutcomeAction::NoChange,
                            review_item_ids: Vec::new(),
                            reason_code: Some(WorkspaceHookReasonCode::InteractionTimeout),
                        },
                    },
                );
            }),
        );
        flow.lock().timer = Some(timer);
        Ok(flow)
    }
}

// For the tests of this file alone; no other build holds it. What stands here is run once, at the
// entry of the next `settle` of this thread, before its lock: the moment between a caller's look
// at a review and its settling, in which another thread may settle it.
#[cfg(test)]
thread_local! {
    static BEFORE_SETTLE: std::cell::RefCell<Option<Box<dyn FnOnce()>>> =
        const { std::cell::RefCell::new(None) };
}

/// `settle(flow, input)`: asks whether the flow is pending and settles it in one step, under its
/// lock. Answers whether this call settled it: `false` when another one had done so before.
fn settle(
    flow: &MutableWorkspaceHookReviewFlow,
    input: SettleInput,
) -> Result<bool, ContractsError> {
    #[cfg(test)]
    if let Some(between) = BEFORE_SETTLE.with(|hook| hook.borrow_mut().take()) {
        between();
    }
    let timer = {
        let mut mutable = flow.lock();
        if mutable.state.state != WorkspaceHookReviewFlowStatus::Pending {
            return Ok(false);
        }
        let timer = mutable.timer.take();
        let mut next = serde_json::to_value(&mutable.state)
            .map_err(|error| ContractsError::Failed(error.to_string()))?;
        next["state"] = Value::String(input.state.as_str().to_string());
        if let Some(interaction_id) = input
            .superseded_by_interaction_id
            .filter(|interaction_id| !interaction_id.is_empty())
        {
            next["supersededByInteractionId"] = Value::String(interaction_id);
        }
        mutable.state = parse_as(&workspace_hook_review_flow_state_schema(), &next)?;
        timer
    };
    drop(timer);
    flow.resolve_result(input.outcome);
    Ok(true)
}

fn validate_current(
    current: Option<&Arc<MutableWorkspaceHookReviewFlow>>,
    target: &WorkspaceHookReviewTarget,
    decision_value: &WorkspaceHookReviewDecision,
) -> Result<WorkspaceHookReviewResolveResult, ContractsError> {
    let Some(current) = current else {
        return Ok(WorkspaceHookReviewResolveResult::Rejected {
            reason_code: WorkspaceHookReasonCode::ReviewSuperseded,
        });
    };
    if !matches_generation(&current.request, target)
        || current.lock().state.state != WorkspaceHookReviewFlowStatus::Pending
    {
        return Ok(WorkspaceHookReviewResolveResult::Rejected {
            reason_code: WorkspaceHookReasonCode::ReviewSuperseded,
        });
    }
    if !matches_snapshot(&current.request, target) {
        return Ok(WorkspaceHookReviewResolveResult::Rejected {
            reason_code: WorkspaceHookReasonCode::SnapshotMismatch,
        });
    }
    let decision = parse_decision(decision_value)?;
    let review_item_ids = resolve_decision_item_ids(&current.request, &decision);
    let known_items: HashSet<&str> = current
        .request
        .items
        .iter()
        .map(|item| item.review_item_id.as_str())
        .collect();
    if review_item_ids
        .iter()
        .any(|review_item_id| !known_items.contains(review_item_id.as_str()))
    {
        return Ok(WorkspaceHookReviewResolveResult::Rejected {
            reason_code: WorkspaceHookReasonCode::SnapshotMismatch,
        });
    }
    Ok(WorkspaceHookReviewResolveResult::Accepted { review_item_ids })
}

/// The guard shared by `fail` and `closeWithoutDecision`.
fn settleable<'a>(
    current: Option<&'a Arc<MutableWorkspaceHookReviewFlow>>,
    target: &WorkspaceHookReviewTarget,
) -> Option<&'a Arc<MutableWorkspaceHookReviewFlow>> {
    let current = current?;
    if current.lock().state.state != WorkspaceHookReviewFlowStatus::Pending
        || !matches_generation(&current.request, target)
        || !matches_snapshot(&current.request, target)
    {
        return None;
    }
    Some(current)
}

fn parse_request(
    value: &WorkspaceHookReviewRequestPayload,
) -> Result<WorkspaceHookReviewRequestPayload, ContractsError> {
    parse_shared(&workspace_hook_review_request_payload_schema(), value)
}

fn parse_decision(
    value: &WorkspaceHookReviewDecision,
) -> Result<WorkspaceHookReviewDecision, ContractsError> {
    parse_shared(&workspace_hook_review_decision_schema(), value)
}

/// Parses with a schema of the original's shared package, whose errors are worded as zod 4 does.
/// [`parse_as`] alone words them as zod 3, which is right for the schemas of the contracts.
fn parse_shared<T: Serialize + serde::de::DeserializeOwned>(
    schema: &zc_schema::Schema,
    value: &T,
) -> Result<T, ContractsError> {
    let value =
        serde_json::to_value(value).map_err(|error| ContractsError::Failed(error.to_string()))?;
    schema
        .parse(&value)
        .map_err(|error| ContractsError::Failed(error.to_string()))?;
    parse_as(schema, &value)
}

fn js_number(value: f64) -> Value {
    zc_json::number::canonical(value)
        .map(Value::Number)
        .unwrap_or(Value::Null)
}

fn same_generation(
    left: &WorkspaceHookReviewRequestPayload,
    right: &WorkspaceHookReviewRequestPayload,
) -> bool {
    left.review_flow_id == right.review_flow_id
        && left.generation == right.generation
        && left.interaction_id == right.interaction_id
        && left.bundle_digest == right.bundle_digest
}

fn matches_snapshot(
    request: &WorkspaceHookReviewRequestPayload,
    target: &WorkspaceHookReviewTarget,
) -> bool {
    request.session_id == target.session_id
        && request.task_id == target.task_id
        && request.run_id == target.run_id
        && request.remote_session_id == target.remote_session_id
        && request.workspace_identity == target.workspace_identity
        && request.bundle_digest == target.bundle_digest
}

fn matches_generation(
    request: &WorkspaceHookReviewRequestPayload,
    target: &WorkspaceHookReviewTarget,
) -> bool {
    request.review_flow_id == target.review_flow_id
        && request.generation == target.generation
        && request.interaction_id == target.interaction_id
}

fn resolve_decision_item_ids(
    _request: &WorkspaceHookReviewRequestPayload,
    decision: &WorkspaceHookReviewDecision,
) -> Vec<String> {
    unique(&decision.review_item_ids)
}

fn unique(values: &[String]) -> Vec<String> {
    let mut seen = HashSet::new();
    values
        .iter()
        .filter(|value| seen.insert(value.as_str()))
        .cloned()
        .collect()
}

#[cfg(test)]
mod tests {
    // Ported from tests/workspace-hook-review-flow.test.ts.
    use super::*;
    use zc_rt::clock::{FakeClock, SystemClock};

    fn request(generation: u64) -> WorkspaceHookReviewRequestPayload {
        let digest = if generation == 1 { "a" } else { "b" }.repeat(64);
        serde_json::from_value(json!({
            "kind": "workspaceHookReview",
            "reviewFlowId": "flow-1",
            "generation": generation,
            "interactionId": format!("interaction-{generation}"),
            "sessionId": "session-1",
            "taskId": "session-1",
            "runId": "run-1",
            "workspaceIdentity": "local:/workspace",
            "workspaceLabel": "workspace",
            "bundleDigest": digest,
            "createdAt": generation * 1_000,
            "deadlineAt": generation * 1_000 + 10_000,
            "sourceFiles": [{
                "path": "/workspace/.zcode/config.json",
                "displayPath": ".zcode/config.json",
                "editable": true
            }],
            "summary": { "eventCount": 1, "hookCount": 1, "pendingCount": 1 },
            "items": [{
                "reviewItemId": "item-0",
                "event": "SessionStart",
                "matcher": "startup",
                "type": "command",
                "displayName": "SessionStart \u{b7} startup",
                "displayCommand": "echo project",
                "sourcePath": ".zcode/config.json",
                "resolvedTimeoutMs": 60_000,
                "resolvedMaxOutputBytes": 32_768,
                "executionMode": "foreground",
                "configuredEnabled": true,
                "editable": true,
                "trustState": "pending_trust"
            }],
            "warningCode": "workspace_hooks_execute_code"
        }))
        .expect("the test request is a review request payload")
    }

    fn target(value: &WorkspaceHookReviewRequestPayload) -> WorkspaceHookReviewTarget {
        WorkspaceHookReviewTarget {
            session_id: value.session_id.clone(),
            task_id: value.task_id.clone(),
            run_id: value.run_id.clone(),
            remote_session_id: value.remote_session_id.clone(),
            workspace_identity: value.workspace_identity.clone(),
            bundle_digest: value.bundle_digest.clone(),
            review_flow_id: value.review_flow_id.clone(),
            generation: value.generation,
            interaction_id: value.interaction_id.clone(),
        }
    }

    fn decision() -> WorkspaceHookReviewDecision {
        serde_json::from_value(json!({ "action": "trust_selected", "reviewItemIds": ["item-0"] }))
            .expect("the test decision is a review decision")
    }

    /// A clock whose wall time is now and whose timers fire only when advanced (vitest's fake
    /// timers keep `Date.now()` at the real time).
    fn fake_clock() -> FakeClock {
        FakeClock::new(SystemClock::new().wall_ms())
    }

    fn rejected(reason_code: WorkspaceHookReasonCode) -> WorkspaceHookReviewResolveResult {
        WorkspaceHookReviewResolveResult::Rejected { reason_code }
    }

    #[test]
    fn reuses_the_pending_generation_of_the_same_bundle() {
        let registry = WorkspaceHookReviewFlowRegistry::new(Arc::new(fake_clock()));
        let first = registry.open(&request(1)).expect("the first open succeeds");
        let second = registry
            .open(&request(1))
            .expect("the second open succeeds");
        assert!(second == first);
        assert_eq!(
            registry.get_current("session-1").map(|state| state.state),
            Some(WorkspaceHookReviewFlowStatus::Pending)
        );
    }

    #[test]
    fn accepts_only_the_first_valid_decision_of_the_current_generation() {
        let registry = WorkspaceHookReviewFlowRegistry::new(Arc::new(fake_clock()));
        let flow = registry.open(&request(1)).expect("open succeeds");
        assert_eq!(
            registry.resolve(&target(flow.request()), &decision()).ok(),
            Some(WorkspaceHookReviewResolveResult::Accepted {
                review_item_ids: vec!["item-0".into()]
            })
        );
        assert_eq!(
            registry.resolve(&target(flow.request()), &decision()).ok(),
            Some(rejected(WorkspaceHookReasonCode::ReviewSuperseded))
        );
        assert_eq!(
            flow.result(&CancelToken::new()).ok(),
            Some(WorkspaceHookReviewOutcome {
                action: WorkspaceHookReviewOutcomeAction::TrustSelected,
                review_item_ids: vec!["item-0".into()],
                reason_code: None,
            })
        );
    }

    #[test]
    fn a_superseded_generation_never_accepts_a_response_again() {
        let registry = WorkspaceHookReviewFlowRegistry::new(Arc::new(fake_clock()));
        let first = registry.open(&request(1)).expect("open succeeds");
        let second = registry
            .supersede(&target(first.request()), &request(2))
            .expect("supersede succeeds")
            .expect("the first was pending");
        assert_eq!(
            first.state().state,
            WorkspaceHookReviewFlowStatus::Superseded
        );
        assert_eq!(
            first.state().superseded_by_interaction_id.as_deref(),
            Some(second.request().interaction_id.as_str())
        );
        assert_eq!(
            registry.resolve(&target(first.request()), &decision()).ok(),
            Some(rejected(WorkspaceHookReasonCode::ReviewSuperseded))
        );
        assert_eq!(
            registry
                .get_current("session-1")
                .map(|state| state.interaction_id),
            Some("interaction-2".to_string())
        );
    }

    #[test]
    fn the_deadline_only_expires_the_snapshot_without_a_trust_decision() {
        let clock = fake_clock();
        let registry = WorkspaceHookReviewFlowRegistry::new(Arc::new(clock.clone()));
        let flow = registry.open(&request(1)).expect("open succeeds");
        clock.advance(Duration::from_millis(10_001));
        assert_eq!(
            flow.result(&CancelToken::new()).ok(),
            Some(WorkspaceHookReviewOutcome {
                action: WorkspaceHookReviewOutcomeAction::NoChange,
                review_item_ids: Vec::new(),
                reason_code: Some(WorkspaceHookReasonCode::InteractionTimeout),
            })
        );
        assert_eq!(
            registry.get_current("session-1").map(|state| state.state),
            Some(WorkspaceHookReviewFlowStatus::TimedOut)
        );
        assert_eq!(clock.pending_tasks(), 0);
    }

    /// Runs `act` with `between` played at the next entry of `settle`, on this thread.
    fn with_before_settle<T>(between: impl FnOnce() + 'static, act: impl FnOnce() -> T) -> T {
        super::BEFORE_SETTLE.with(|hook| *hook.borrow_mut() = Some(Box::new(between)));
        let answer = act();
        let left = super::BEFORE_SETTLE.with(|hook| hook.borrow_mut().take());
        assert!(left.is_none(), "nothing was settled");
        answer
    }

    /// Not a test of the original, which cannot meet this: there each command looks and settles
    /// in one turn. Here the limit takes the review between the look and the settling of each of
    /// the four commands, and none of them may say that it ended the review.
    #[test]
    fn a_command_that_the_limit_overtakes_says_that_it_did_nothing() {
        let mut wrong = Vec::new();
        for command in ["supersede", "resolve", "fail", "close"] {
            let clock = fake_clock();
            let registry = WorkspaceHookReviewFlowRegistry::new(Arc::new(clock.clone()));
            let first = registry.open(&request(1)).expect("open succeeds");
            let at = target(first.request());
            let limit = move || clock.advance(Duration::from_millis(10_001));
            let did_nothing = with_before_settle(limit, || match command {
                "supersede" => {
                    let next = registry.supersede(&at, &request(2));
                    next.expect("supersede answers").is_none()
                        && registry.get_current_flow("session-1").as_ref() == Some(&first)
                }
                "resolve" => {
                    registry.resolve(&at, &decision()).ok()
                        == Some(rejected(WorkspaceHookReasonCode::ReviewSuperseded))
                }
                "fail" => {
                    let reason = WorkspaceHookReasonCode::ConfigRebuildFailed;
                    !registry.fail(&at, reason).expect("fail answers")
                }
                _ => !registry.close_without_decision(&at).expect("close answers"),
            });
            assert_eq!(first.state().state, WorkspaceHookReviewFlowStatus::TimedOut);
            if !did_nothing {
                wrong.push(command);
            }
        }
        assert_eq!(wrong, Vec::<&str>::new());
    }

    /// The other way round: the timer has seen its review pending, and `supersede` comes before
    /// the timer settles it. The review is superseded, once, and the next one is pending.
    #[test]
    fn a_limit_that_a_supersede_overtakes_does_nothing() {
        // The time at which the first request was made: the second then has a second left.
        let clock = FakeClock::new(1_000);
        let registry = Arc::new(WorkspaceHookReviewFlowRegistry::new(Arc::new(
            clock.clone(),
        )));
        let first = registry.open(&request(1)).expect("open succeeds");
        let (others, at) = (Arc::clone(&registry), target(first.request()));
        let supersede = move || {
            let next = others.supersede(&at, &request(2));
            assert!(next.expect("supersede succeeds").is_some());
        };
        with_before_settle(supersede, || {
            clock.advance(Duration::from_millis(10_001));
        });
        assert_eq!(
            first.state().state,
            WorkspaceHookReviewFlowStatus::Superseded
        );
        let outcome = first.result(&CancelToken::new()).expect("an outcome");
        assert_eq!(
            outcome.reason_code,
            Some(WorkspaceHookReasonCode::ReviewSuperseded)
        );
        let current = registry.get_current("session-1").expect("a review");
        assert_eq!(current.generation, 2);
        assert_eq!(current.state, WorkspaceHookReviewFlowStatus::Pending);
    }

    #[test]
    fn any_mismatch_of_workspace_bundle_or_interaction_fails_closed() {
        let registry = WorkspaceHookReviewFlowRegistry::new(Arc::new(fake_clock()));
        let flow = registry.open(&request(1)).expect("open succeeds");
        let mismatched = WorkspaceHookReviewTarget {
            bundle_digest: "f".repeat(64),
            ..target(flow.request())
        };
        assert_eq!(
            registry.resolve(&mismatched, &decision()).ok(),
            Some(rejected(WorkspaceHookReasonCode::SnapshotMismatch))
        );
        assert_eq!(
            registry.get_current("session-1").map(|state| state.state),
            Some(WorkspaceHookReviewFlowStatus::Pending)
        );
    }

    #[test]
    fn refuses_a_wrong_task_a_stale_run_and_a_remote_session_route_mismatch() {
        let registry = WorkspaceHookReviewFlowRegistry::new(Arc::new(fake_clock()));
        let remote_request = WorkspaceHookReviewRequestPayload {
            remote_session_id: Some("remote-1".into()),
            ..request(1)
        };
        let flow = registry.open(&remote_request).expect("open succeeds");
        let cases = [
            WorkspaceHookReviewTarget {
                task_id: "wrong-task".into(),
                ..target(flow.request())
            },
            WorkspaceHookReviewTarget {
                run_id: "stale-run".into(),
                ..target(flow.request())
            },
            WorkspaceHookReviewTarget {
                remote_session_id: Some("remote-2".into()),
                ..target(flow.request())
            },
        ];
        for mismatched in cases {
            assert_eq!(
                registry.resolve(&mismatched, &decision()).ok(),
                Some(rejected(WorkspaceHookReasonCode::SnapshotMismatch))
            );
        }
        assert_eq!(
            registry.get_current("session-1").map(|state| state.state),
            Some(WorkspaceHookReviewFlowStatus::Pending)
        );
    }
}
