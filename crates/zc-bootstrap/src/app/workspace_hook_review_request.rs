//! Port of `apps/zcode-cli/packages/bootstrap/src/app/workspace-hook-review-request.ts` (105
//! lines): the request a host shows for a workspace hook review, the digests of the items a
//! decision names, and the target an answer is addressed to.
//!
//! Differences from the TypeScript:
//! - The one error is a [`RuntimeError`] with the original's text.
//! - `relative` and `basename` get the absolute paths of the snapshot; the original's `relative`
//!   would complete a relative one from the working directory of the process, and a snapshot holds
//!   none (read, not probed).
//!
//! The rows are lanes/t23/hook_review_request_probe.out, recorded under node v26.15.0 (24.14.0,
//! which the original's package names, is not measured).

use std::collections::{HashMap, HashSet};

use zc_adapters::plugins::helpers::relative;
use zc_adapters::skills::roots::basename;
use zc_contracts::hooks::workspace_hook_trust::{
    WORKSPACE_HOOK_REVIEW_TIMEOUT_MS, WorkspaceHookBundleSnapshot, WorkspaceHookTrustState,
};
use zc_core::hooks::workspace_hook_review_flow::WorkspaceHookReviewTarget;
use zc_core::hooks::workspace_hook_trust_types::WorkspaceHookSnapshotEvaluation;
use zc_core::runtime::types::RuntimeError;
use zc_shared::workspace_hook_digest::{
    CanonicalWorkspaceHookEntryData, CanonicalWorkspaceHookType,
};
use zc_shared::zcode_protocol_v4::workspace_hook_review::{
    WorkspaceHookReviewExecutionMode, WorkspaceHookReviewItem, WorkspaceHookReviewItemType,
    WorkspaceHookReviewRequestKind, WorkspaceHookReviewRequestPayload,
    WorkspaceHookReviewSourceFile, WorkspaceHookReviewSummary, WorkspaceHookReviewTrustState,
    WorkspaceHookReviewWarningCode,
};

use super::workspace_hook_review_types::WorkspaceHookReviewHostPort;

/// The parameter of [`build_workspace_hook_review_request`].
pub struct BuildWorkspaceHookReviewRequestInput<'a> {
    /// `snapshot`.
    pub snapshot: &'a WorkspaceHookBundleSnapshot,
    /// `evaluation`.
    pub evaluation: &'a WorkspaceHookSnapshotEvaluation,
    /// `reviewFlowId`.
    pub review_flow_id: &'a str,
    /// `generation`.
    pub generation: u64,
    /// `sessionId`.
    pub session_id: &'a str,
    /// `host`.
    pub host: &'a dyn WorkspaceHookReviewHostPort,
    /// `now()`: milliseconds since the epoch.
    pub now: &'a dyn Fn() -> i64,
    /// `createId()`.
    pub create_id: &'a dyn Fn() -> String,
}

/// `buildWorkspaceHookReviewRequest(input)`. The clock is read once, then one id is taken.
pub fn build_workspace_hook_review_request(
    input: &BuildWorkspaceHookReviewRequestInput<'_>,
) -> WorkspaceHookReviewRequestPayload {
    let created_at = (input.now)();
    let snapshot = input.snapshot;
    let state_by_item: HashMap<&str, WorkspaceHookTrustState> = input
        .evaluation
        .items
        .iter()
        .map(|item| (item.review_item_id.as_str(), item.trust_state))
        .collect();
    let items: Vec<WorkspaceHookReviewItem> = snapshot
        .hooks
        .iter()
        .map(|entry| {
            let state = state_by_item.get(entry.review_item_id.as_str());
            review_item(
                entry,
                state.map_or(WorkspaceHookReviewTrustState::BlockedUntrusted, |state| {
                    review_trust_state(*state)
                }),
            )
        })
        .collect();
    let events: HashSet<_> = items.iter().map(|item| item.event).collect();
    // `pendingCount` is a field of the protocol's contract: the schema of the payload checks it
    // against the trust states alone and never looks at `configuredEnabled`, so a filter on one side
    // would break the contract. A hook that is switched off can be trusted with the snapshot under
    // review: the switch decides whether it runs, trust decides whether it is let in.
    let pending = items.iter().filter(|item| {
        matches!(
            item.trust_state,
            WorkspaceHookReviewTrustState::PendingTrust
                | WorkspaceHookReviewTrustState::Revoked
                | WorkspaceHookReviewTrustState::StaleDigest
        )
    });
    let summary = WorkspaceHookReviewSummary {
        event_count: events.len() as u64,
        hook_count: items.len() as u64,
        pending_count: pending.count() as u64,
    };
    WorkspaceHookReviewRequestPayload {
        kind: WorkspaceHookReviewRequestKind::WorkspaceHookReview,
        review_flow_id: input.review_flow_id.to_string(),
        generation: input.generation,
        interaction_id: format!("workspace-hook-interaction:{}", (input.create_id)()),
        session_id: input.session_id.to_string(),
        task_id: input.host.task_id().to_string(),
        run_id: input.host.run_id().to_string(),
        workspace_identity: snapshot.workspace_identity.clone(),
        workspace_label: input.host.workspace_label().to_string(),
        remote_session_id: input
            .host
            .remote_session_id()
            .filter(|remote| !remote.is_empty())
            .map(str::to_string),
        bundle_digest: snapshot.bundle_digest.clone(),
        created_at: created_at as f64,
        deadline_at: (created_at + WORKSPACE_HOOK_REVIEW_TIMEOUT_MS) as f64,
        source_files: snapshot
            .source_files
            .iter()
            .map(|source| WorkspaceHookReviewSourceFile {
                path: source.canonical_path.clone(),
                display_path: display_path(&source.base_dir, &source.canonical_path),
                editable: source.editable,
            })
            .collect(),
        summary,
        items,
        warning_code: WorkspaceHookReviewWarningCode::WorkspaceHooksExecuteCode,
    }
}

/// `relative(baseDir, canonicalPath) || basename(canonicalPath)`.
fn display_path(base_dir: &str, canonical_path: &str) -> String {
    let shown = relative(base_dir, canonical_path);
    if shown.is_empty() {
        return basename(canonical_path);
    }
    shown
}

/// One entry of `items`.
fn review_item(
    entry: &CanonicalWorkspaceHookEntryData,
    trust_state: WorkspaceHookReviewTrustState,
) -> WorkspaceHookReviewItem {
    let matcher = entry.matcher.clone().filter(|matcher| !matcher.is_empty());
    // The name on the wire is the name in TypeScript; a unit variant always has one.
    let event = serde_json::to_value(entry.event).unwrap_or_default();
    let event = event.as_str().unwrap_or_default();
    WorkspaceHookReviewItem {
        review_item_id: entry.review_item_id.clone(),
        event: entry.event,
        type_: match entry.type_ {
            CanonicalWorkspaceHookType::Command => WorkspaceHookReviewItemType::Command,
            CanonicalWorkspaceHookType::Process => WorkspaceHookReviewItemType::Process,
        },
        display_name: match &matcher {
            // The middle dot of the original's line 29.
            Some(matcher) => format!("{event} \u{b7} {matcher}"),
            None => event.to_string(),
        },
        matcher,
        display_command: match (entry.type_, &entry.args) {
            (CanonicalWorkspaceHookType::Process, Some(args)) => {
                let words: Vec<&str> = std::iter::once(&entry.command)
                    .chain(args)
                    .map(String::as_str)
                    .collect();
                words.join(" ")
            }
            _ => entry.command.clone(),
        },
        source_path: entry.source_relative_path.clone(),
        // The schema of the snapshot lets no negative number through.
        resolved_timeout_ms: entry.resolved_timeout_ms.max(0) as u64,
        resolved_max_output_bytes: entry.resolved_max_output_bytes.max(0) as u64,
        execution_mode: match (entry.type_, entry.async_) {
            (CanonicalWorkspaceHookType::Command, Some(true)) => {
                WorkspaceHookReviewExecutionMode::Background
            }
            _ => WorkspaceHookReviewExecutionMode::Foreground,
        },
        configured_enabled: entry.configured_enabled,
        editable: entry.editable,
        trust_state,
    }
}

/// The protocol's name of a trust state; both types have the same seven.
fn review_trust_state(state: WorkspaceHookTrustState) -> WorkspaceHookReviewTrustState {
    match state {
        WorkspaceHookTrustState::NotApplicable => WorkspaceHookReviewTrustState::NotApplicable,
        WorkspaceHookTrustState::PendingTrust => WorkspaceHookReviewTrustState::PendingTrust,
        WorkspaceHookTrustState::TrustedPersistent => {
            WorkspaceHookReviewTrustState::TrustedPersistent
        }
        WorkspaceHookTrustState::BlockedUntrusted => {
            WorkspaceHookReviewTrustState::BlockedUntrusted
        }
        WorkspaceHookTrustState::BlockedPolicy => WorkspaceHookReviewTrustState::BlockedPolicy,
        WorkspaceHookTrustState::Revoked => WorkspaceHookReviewTrustState::Revoked,
        WorkspaceHookTrustState::StaleDigest => WorkspaceHookReviewTrustState::StaleDigest,
    }
}

/// `resolveWorkspaceHookReviewDigests(snapshot, reviewItemIds)`: the declaration digest of each
/// named item, an item named twice once; an item the snapshot does not hold is an error.
pub fn resolve_workspace_hook_review_digests(
    snapshot: &WorkspaceHookBundleSnapshot,
    review_item_ids: &[String],
) -> Result<Vec<String>, RuntimeError> {
    let by_id: HashMap<&str, &str> = snapshot
        .hooks
        .iter()
        .map(|entry| {
            (
                entry.review_item_id.as_str(),
                entry.hook_declaration_digest.as_str(),
            )
        })
        .collect();
    let mut seen = HashSet::new();
    review_item_ids
        .iter()
        .filter(|review_item_id| seen.insert(*review_item_id))
        .map(|review_item_id| match by_id.get(review_item_id.as_str()) {
            Some(digest) => Ok(digest.to_string()),
            None => Err(RuntimeError::new(format!(
                "Unknown Workspace Hook review item: {review_item_id}"
            ))),
        })
        .collect()
}

/// `toWorkspaceHookReviewTarget(request)`.
pub fn to_workspace_hook_review_target(
    request: &WorkspaceHookReviewRequestPayload,
) -> WorkspaceHookReviewTarget {
    WorkspaceHookReviewTarget {
        session_id: request.session_id.clone(),
        task_id: request.task_id.clone(),
        run_id: request.run_id.clone(),
        remote_session_id: request
            .remote_session_id
            .clone()
            .filter(|remote| !remote.is_empty()),
        workspace_identity: request.workspace_identity.clone(),
        bundle_digest: request.bundle_digest.clone(),
        review_flow_id: request.review_flow_id.clone(),
        generation: request.generation,
        interaction_id: request.interaction_id.clone(),
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Mutex;

    use serde_json::{Value, json};
    use zc_json::stringify::to_string;

    use super::*;
    use crate::app::workspace_hook_review_types::WorkspaceHookReviewLifecycleEvent;

    /// The host of a row.
    struct Host(Value);

    impl Host {
        fn text(&self, member: &str) -> &str {
            self.0[member].as_str().expect("a text")
        }
    }

    impl WorkspaceHookReviewHostPort for Host {
        fn task_id(&self) -> &str {
            self.text("taskId")
        }
        fn run_id(&self) -> &str {
            self.text("runId")
        }
        fn workspace_label(&self) -> &str {
            self.text("workspaceLabel")
        }
        fn remote_session_id(&self) -> Option<&str> {
            self.0["remoteSessionId"].as_str()
        }
        fn emit(&self, _: WorkspaceHookReviewLifecycleEvent) -> Result<(), RuntimeError> {
            unreachable!("a request is built without an event")
        }
    }

    /// The members of a row's request with the answer of the port, in the text of the wire: the order
    /// of the keys counts.
    fn answer_of(row: &Value, snapshot: &WorkspaceHookBundleSnapshot) -> Value {
        let input = &row["input"];
        let evaluation = serde_json::from_value(row["evaluation"].clone());
        let calls = Mutex::new(Vec::new());
        let call = |name: &str| calls.lock().expect("the calls").push(name.to_string());
        let request = build_workspace_hook_review_request(&BuildWorkspaceHookReviewRequestInput {
            snapshot,
            evaluation: &evaluation.expect("an evaluation"),
            review_flow_id: input["reviewFlowId"].as_str().expect("a flow"),
            generation: input["generation"].as_u64().expect("a generation"),
            session_id: input["sessionId"].as_str().expect("a session"),
            host: &Host(input["host"].clone()),
            now: &|| {
                call("now");
                input["now"].as_i64().expect("a time")
            },
            create_id: &|| {
                call("id");
                input["id"].as_str().expect("an id").to_string()
            },
        });
        let target = to_workspace_hook_review_target(&request);
        json!({ "calls": calls.into_inner().expect("the calls"), "answer": request, "target": target })
    }

    /// lanes/t23/hook_review_request_probe.out: the three functions of the original in 19 cases.
    #[test]
    fn a_request_and_its_digests_are_those_of_the_original() {
        let record = include_str!("../../../../lanes/t23/hook_review_request_probe.out");
        let (mut asked, mut wrong) = (0, Vec::new());
        for line in record.lines() {
            let row: Value = serde_json::from_str(line).expect("a row");
            let snapshot = serde_json::from_value(row["snapshot"].clone()).expect("a snapshot");
            let got = match row.get("reviewItemIds") {
                None => answer_of(&row, &snapshot),
                Some(ids) => {
                    let ids: Vec<String> = serde_json::from_value(ids.clone()).expect("ids");
                    match resolve_workspace_hook_review_digests(&snapshot, &ids) {
                        Ok(digests) => json!({ "digests": digests }),
                        Err(error) => json!({ "error": error.message() }),
                    }
                }
            };
            asked += 1;
            for (member, got) in got.as_object().expect("members") {
                if to_string(&row[member]) != to_string(got) {
                    wrong.push(format!("{}: {member}", row["case"]));
                }
            }
        }
        let first = &wrong[..wrong.len().min(5)];
        assert!(wrong.is_empty(), "{} in {asked}: {first:?}", wrong.len());
        assert_eq!(asked, 19);
    }
}
