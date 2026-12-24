//! Port of `apps/zcode-cli/packages/bootstrap/src/app/workspace-hook-review-revoke.ts` (41 lines):
//! the user takes back the trust in some hooks of a workspace.
//!
//! NAMED DIFFERENCE: the cancel token has no counterpart in the original. `store` is a promise
//! there, here it is a blocking wait that ends when the token fires. The original answers every
//! error of the store and of its records as `workspace_hooks_trust_store_corrupt`; a cancelled wait
//! is no such error and goes up as `Err`.
//!
//! As in the original, a record that is malformed is found while the coordinator takes the store's
//! records: its old ones are gone by then, those before the malformed one are in, the revision has
//! not moved, and nothing is revoked.
//!
//! The rows are lanes/t23/hook_review_revoke_probe.out, recorded under node v26.15.0 (24.14.0,
//! which the original's package names, is not measured).

use zc_contracts::hooks::workspace_hook_trust::{
    WorkspaceHookBundleSnapshot, WorkspaceHookReasonCode,
};
use zc_contracts::hooks::workspace_hook_trust_store::WorkspaceHookPolicy;
use zc_core::hooks::workspace_hook_trust_coordinator::{
    WorkspaceHookTrustCoordinator, WorkspaceHookTrustRevokeInput,
};
use zc_core::hooks::workspace_hook_trust_types::{
    WorkspaceHookTrustStoreState, WorkspaceHookTrustStoreStatus,
};
use zc_core::runtime::types::RuntimeError;
use zc_rt::{CancelReason, CancelToken};

use super::workspace_hook_review_types::{
    WorkspaceHookReviewCommandResult, WorkspaceHookTrustStoreReady,
};

/// The parameter of [`apply_workspace_hook_revoke`].
pub struct ApplyWorkspaceHookRevokeInput<'a> {
    /// `coordinator`.
    pub coordinator: &'a WorkspaceHookTrustCoordinator,
    /// `digests`: the declarations to revoke.
    pub digests: &'a [String],
    /// `reviewItemIds`: what the answer names.
    pub review_item_ids: &'a [String],
    /// `snapshot`.
    pub snapshot: &'a WorkspaceHookBundleSnapshot,
    /// `store`.
    pub store: &'a WorkspaceHookTrustStoreReady,
}

/// `applyWorkspaceHookRevoke(input)`. The store is asked only where the policy lets the user decide.
pub fn apply_workspace_hook_revoke(
    input: &ApplyWorkspaceHookRevokeInput<'_>,
    cancel: &CancelToken,
) -> Result<WorkspaceHookReviewCommandResult, CancelReason> {
    let refused = |reason_code| Ok(WorkspaceHookReviewCommandResult::Refused { reason_code });
    match input
        .coordinator
        .get_policy(&input.snapshot.workspace_identity)
    {
        WorkspaceHookPolicy::UserDecides { .. } => {}
        WorkspaceHookPolicy::AllowTrustedOnly { .. } => {
            return refused(WorkspaceHookReasonCode::PolicyRequiresPretrust);
        }
        WorkspaceHookPolicy::Deny { .. } => {
            return refused(WorkspaceHookReasonCode::BlockedByPolicy);
        }
    }
    match revoke_in_store_and_coordinator(input, cancel) {
        Ok(()) => Ok(WorkspaceHookReviewCommandResult::Accepted {
            review_item_ids: input.review_item_ids.to_vec(),
        }),
        Err(RuntimeError::Cancelled(reason)) => Err(reason),
        Err(RuntimeError::Thrown(_)) => refused(WorkspaceHookReasonCode::TrustStoreCorrupt),
    }
}

/// The body of the original's `try`.
fn revoke_in_store_and_coordinator(
    input: &ApplyWorkspaceHookRevokeInput<'_>,
    cancel: &CancelToken,
) -> Result<(), RuntimeError> {
    let workspace_identity = &input.snapshot.workspace_identity;
    let store = (input.store)(cancel)?;
    let records = store.revoke(workspace_identity, Some(input.digests))?;
    let state = WorkspaceHookTrustStoreState {
        status: WorkspaceHookTrustStoreStatus::Ok,
        recovered_corrupt_path: None,
    };
    input
        .coordinator
        .replace_persistent_trust_records(&records, &state)
        .map_err(|error| RuntimeError::new(error.to_string()))?;
    input.coordinator.revoke(WorkspaceHookTrustRevokeInput {
        workspace_identity,
        hook_declaration_digests: input.digests,
    });
    Ok(())
}

#[cfg(test)]
mod tests {
    use std::sync::{Arc, Mutex};

    use serde_json::{Value, json};
    use zc_contracts::errors::index::ContractsError;
    use zc_contracts::hooks::workspace_hook_trust_store::WorkspaceHookTrustRecord;
    use zc_core::hooks::workspace_hook_policy::{
        InMemoryWorkspaceHookPolicyProvider, WorkspaceHookPolicyListener,
        WorkspaceHookPolicyProvider,
    };
    use zc_core::hooks::workspace_hook_trust_coordinator::WorkspaceHookTrustCoordinatorOptions;

    use super::*;
    use crate::app::workspace_hook_review_types::WorkspaceHookTrustStoreMutationPort;

    /// The provider of the row whose policy cannot be read.
    struct NoPolicy;

    impl WorkspaceHookPolicyProvider for NoPolicy {
        fn get_policy(&self, _: &str) -> Result<WorkspaceHookPolicy, ContractsError> {
            Err(ContractsError::Failed("no policy".to_string()))
        }
        fn subscribe(&self, _: WorkspaceHookPolicyListener) -> Box<dyn FnOnce() + Send> {
            Box::new(|| {})
        }
    }

    /// The store of a row: what it holds, and the calls of its revoke.
    struct Store {
        answer: Value,
        held: Mutex<Value>,
        calls: Mutex<Vec<Value>>,
    }

    impl WorkspaceHookTrustStoreMutationPort for Store {
        fn grant(
            &self,
            _: &[WorkspaceHookTrustRecord],
        ) -> Result<Vec<WorkspaceHookTrustRecord>, RuntimeError> {
            unreachable!("a revoke grants nothing")
        }
        fn revoke(
            &self,
            workspace_identity: &str,
            digests: Option<&[String]>,
        ) -> Result<Vec<WorkspaceHookTrustRecord>, RuntimeError> {
            self.calls.lock().expect("the calls").push(json!({
                "workspaceIdentity": workspace_identity, "hookDeclarationDigests": digests,
            }));
            let Some(records) = self.answer.get("records") else {
                return Err(RuntimeError::new("the store fails"));
            };
            *self.held.lock().expect("the records") = records.clone();
            Ok(read(records))
        }
    }

    fn read<T: serde::de::DeserializeOwned>(value: &Value) -> T {
        serde_json::from_value(value.clone()).expect("the type")
    }

    /// The coordinator of a row, which holds the records `before`.
    fn coordinator(row: &Value) -> WorkspaceHookTrustCoordinator {
        let policy_provider: Arc<dyn WorkspaceHookPolicyProvider> = if row["policy"] == "throws" {
            Arc::new(NoPolicy)
        } else {
            let policy = Some(read(&row["policy"]));
            Arc::new(InMemoryWorkspaceHookPolicyProvider::new(policy).expect("a policy"))
        };
        let coordinator =
            WorkspaceHookTrustCoordinator::new(WorkspaceHookTrustCoordinatorOptions {
                coordinator_epoch: "epoch-1".to_string(),
                policy_provider: Some(policy_provider),
            })
            .expect("a coordinator");
        let before: Vec<WorkspaceHookTrustRecord> = read(&row["before"]);
        let state = WorkspaceHookTrustStoreState {
            status: WorkspaceHookTrustStoreStatus::Ok,
            recovered_corrupt_path: None,
        };
        let taken = coordinator.replace_persistent_trust_records(&before, &state);
        taken.expect("the records are taken");
        coordinator
    }

    /// lanes/t23/hook_review_revoke_probe.out: the function of the original in 15 cases, with what
    /// the coordinator and the store hold before and after.
    #[test]
    fn a_revoke_leaves_what_that_of_the_original_leaves() {
        let record = include_str!("../../../../lanes/t23/hook_review_revoke_probe.out");
        let (mut asked, mut wrong) = (0, Vec::new());
        for line in record.lines() {
            let row: Value = serde_json::from_str(line).expect("a row");
            let snapshot: WorkspaceHookBundleSnapshot = read(&row["snapshot"]);
            let coordinator = coordinator(&row);
            let counter = || {
                let revision = coordinator.get_security_revision(&snapshot.workspace_identity);
                revision.counter
            };
            let counter_before = counter();
            let store = Arc::new(Store {
                answer: row["store"].clone(),
                held: Mutex::new(row["before"].clone()),
                calls: Mutex::default(),
            });
            let is_there = row["store"]["fails"] != "wait";
            let given = store.clone();
            let ready: WorkspaceHookTrustStoreReady = Arc::new(move |_| {
                if !is_there {
                    return Err(RuntimeError::new("no store"));
                }
                Ok(given.clone())
            });
            let answer = apply_workspace_hook_revoke(
                &ApplyWorkspaceHookRevokeInput {
                    coordinator: &coordinator,
                    digests: &read::<Vec<String>>(&row["digests"]),
                    review_item_ids: &read::<Vec<String>>(&row["reviewItemIds"]),
                    snapshot: &snapshot,
                    store: &ready,
                },
                &CancelToken::new(),
            );
            let evaluation = coordinator
                .evaluate_snapshot(&snapshot)
                .expect("an evaluation");
            let states = evaluation.items.iter().map(|item| item.trust_state);
            let got = json!({
                "calls": *store.calls.lock().expect("the calls"),
                "answer": match answer.expect("nobody cancels") {
                    WorkspaceHookReviewCommandResult::Accepted { review_item_ids } => {
                        json!({ "accepted": true, "reviewItemIds": review_item_ids })
                    }
                    WorkspaceHookReviewCommandResult::Refused { reason_code } => {
                        json!({ "accepted": false, "reasonCode": reason_code })
                    }
                },
                "after": {
                    "counterBefore": counter_before,
                    "counter": counter(),
                    "states": states.collect::<Vec<_>>(),
                    "held": *store.held.lock().expect("the records"),
                },
            });
            asked += 1;
            for (member, got) in got.as_object().expect("members") {
                if row[member] != *got {
                    wrong.push(format!("{}: {member}", row["case"]));
                }
            }
        }
        let first = &wrong[..wrong.len().min(5)];
        assert!(wrong.is_empty(), "{} in {asked}: {first:?}", wrong.len());
        assert_eq!(asked, 15);
    }

    /// The port's own: a wait that is cancelled is no corrupt store, and nothing changes.
    #[test]
    fn a_cancelled_wait_goes_up() {
        let record = include_str!("../../../../lanes/t23/hook_review_revoke_probe.out");
        let row: Value =
            serde_json::from_str(record.lines().next().expect("a line")).expect("JSON");
        let snapshot: WorkspaceHookBundleSnapshot = read(&row["snapshot"]);
        let coordinator = coordinator(&row);
        let before = coordinator.get_security_revision(&snapshot.workspace_identity);
        let ready: WorkspaceHookTrustStoreReady = Arc::new(|cancel| {
            cancel.check()?;
            unreachable!("the token has fired")
        });
        let cancel = CancelToken::new();
        cancel.cancel(CancelReason::Shutdown);
        let answer = apply_workspace_hook_revoke(
            &ApplyWorkspaceHookRevokeInput {
                coordinator: &coordinator,
                digests: &read::<Vec<String>>(&row["digests"]),
                review_item_ids: &[],
                snapshot: &snapshot,
                store: &ready,
            },
            &cancel,
        );
        assert_eq!(answer, Err(CancelReason::Shutdown));
        let after = coordinator.get_security_revision(&snapshot.workspace_identity);
        assert_eq!(before, after);
    }
}
