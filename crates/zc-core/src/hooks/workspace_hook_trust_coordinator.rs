//! Port of `apps/zcode-cli/packages/core/src/hooks/workspace-hook-trust-coordinator.ts` (197
//! lines): the in-process authority over workspace hook trust (policy, persistent records,
//! revocations and the security revision of every workspace).
//!
//! Differences (docs/PORTING.md section 5):
//! - The mutable fields live in one mutex shared with the policy listener (the listener holds a
//!   weak reference, so the provider does not keep the coordinator alive). Every public method
//!   is one critical section, like a synchronous JavaScript method; the policy provider's
//!   `get_policy` is called inside it (a provider must not call back into the coordinator from
//!   `get_policy`; the in-memory provider never does, and it calls listeners only after
//!   releasing its own lock).
//! - The constructor and the throwing methods return `Result` with a [`ContractsError`].
//! - `evaluateSnapshot({ snapshot })` takes the snapshot itself (an object of one field);
//!   `revoke` takes [`WorkspaceHookTrustRevokeInput`].
//! - The `Map`s and `Set`s are `HashMap` / `HashSet`: their iteration order is not visible
//!   (it only decides the order in which per-workspace counters are bumped).
//! - The zod 4 trust record schema of shared reports its error text as `ContractsError::Failed`.

use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex, MutexGuard};

use serde_json::Value;
use zc_contracts::errors::index::{ContractsError, parse_as};
use zc_contracts::hooks::workspace_hook_trust::{
    WorkspaceHookBundleSnapshot, WorkspaceHookReasonCode, WorkspaceHookSecurityRevision,
};
use zc_contracts::hooks::workspace_hook_trust_store::{
    WorkspaceHookPolicy, workspace_hook_policy_schema,
};
use zc_shared::workspace_hook_trust_store_file::{
    WorkspaceHookTrustRecord, workspace_hook_trust_record_schema,
};

use super::workspace_hook_policy::{
    InMemoryWorkspaceHookPolicyProvider, WorkspaceHookPolicyChange, WorkspaceHookPolicyProvider,
};
use super::workspace_hook_trust_evaluation::{
    EvaluateWorkspaceHookEntryInput, evaluate_workspace_hook_entry, trust_key,
};
use super::workspace_hook_trust_types::{
    WorkspaceHookSnapshotEvaluation, WorkspaceHookTrustStoreState, WorkspaceHookTrustStoreStatus,
};

/// `WorkspaceHookTrustCoordinatorOptions`.
#[derive(Clone)]
pub struct WorkspaceHookTrustCoordinatorOptions {
    /// The epoch of this coordinator (a revision of another epoch never validates).
    pub coordinator_epoch: String,
    /// The policy provider; an in-memory one with the built-in default when absent.
    pub policy_provider: Option<Arc<dyn WorkspaceHookPolicyProvider>>,
}

/// The object parameter of [`WorkspaceHookTrustCoordinator::revoke`].
#[derive(Debug, Clone, Copy)]
pub struct WorkspaceHookTrustRevokeInput<'a> {
    /// The workspace.
    pub workspace_identity: &'a str,
    /// The declarations to revoke.
    pub hook_declaration_digests: &'a [String],
}

struct CoordinatorState {
    coordinator_epoch: String,
    revisions: HashMap<String, i64>,
    persistent_records: HashMap<String, WorkspaceHookTrustRecord>,
    revoked_keys: HashSet<String>,
    store_state: WorkspaceHookTrustStoreState,
}

/// The result of `resolvePolicy`.
struct ResolvedPolicy {
    policy: WorkspaceHookPolicy,
    reason_code: Option<WorkspaceHookReasonCode>,
}

/// `WorkspaceHookTrustCoordinator`.
pub struct WorkspaceHookTrustCoordinator {
    coordinator_epoch: String,
    policy_provider: Arc<dyn WorkspaceHookPolicyProvider>,
    state: Arc<Mutex<CoordinatorState>>,
}

fn lock(state: &Mutex<CoordinatorState>) -> MutexGuard<'_, CoordinatorState> {
    state
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

fn js_trim(value: &str) -> &str {
    value.trim_matches(zc_json::number::is_js_whitespace)
}

fn policy_mode(policy: &WorkspaceHookPolicy) -> &'static str {
    match policy {
        WorkspaceHookPolicy::Deny { .. } => "deny",
        WorkspaceHookPolicy::UserDecides { .. } => "user_decides",
        WorkspaceHookPolicy::AllowTrustedOnly { .. } => "allow_trusted_only",
    }
}

impl WorkspaceHookTrustCoordinator {
    /// `new WorkspaceHookTrustCoordinator(options)`.
    pub fn new(options: WorkspaceHookTrustCoordinatorOptions) -> Result<Self, ContractsError> {
        if js_trim(&options.coordinator_epoch).is_empty() {
            return Err(ContractsError::Failed(
                "coordinatorEpoch must not be empty".to_string(),
            ));
        }
        let policy_provider: Arc<dyn WorkspaceHookPolicyProvider> = match options.policy_provider {
            Some(provider) => provider,
            None => Arc::new(InMemoryWorkspaceHookPolicyProvider::new(None)?),
        };
        let state = Arc::new(Mutex::new(CoordinatorState {
            coordinator_epoch: options.coordinator_epoch.clone(),
            revisions: HashMap::new(),
            persistent_records: HashMap::new(),
            revoked_keys: HashSet::new(),
            store_state: WorkspaceHookTrustStoreState {
                status: WorkspaceHookTrustStoreStatus::Missing,
                recovered_corrupt_path: None,
            },
        }));
        let listener_state = Arc::downgrade(&state);
        // The TypeScript drops the unsubscribe function; dropping it here keeps the listener.
        let _unsubscribe =
            policy_provider.subscribe(Arc::new(move |change: &WorkspaceHookPolicyChange| {
                let Some(state) = listener_state.upgrade() else {
                    return;
                };
                let mut state = lock(&state);
                if let Some(workspace_identity) = change
                    .workspace_identity
                    .as_deref()
                    .filter(|identity| !identity.is_empty())
                {
                    state.bump_revision(workspace_identity);
                    return;
                }
                for workspace_identity in state.list_known_workspace_identities() {
                    state.bump_revision(&workspace_identity);
                }
            }));
        Ok(WorkspaceHookTrustCoordinator {
            coordinator_epoch: options.coordinator_epoch,
            policy_provider,
            state,
        })
    }

    /// `getPolicy`.
    pub fn get_policy(&self, workspace_identity: &str) -> WorkspaceHookPolicy {
        self.resolve_policy(workspace_identity).policy
    }

    /// `assertPersistentTrustMutationAllowed`.
    pub fn assert_persistent_trust_mutation_allowed(
        &self,
        workspace_identity: &str,
    ) -> Result<(), ContractsError> {
        let policy = self.resolve_policy(workspace_identity).policy;
        if !matches!(policy, WorkspaceHookPolicy::UserDecides { .. }) {
            return Err(ContractsError::Failed(format!(
                "Policy {} does not allow persistent Trust mutation",
                policy_mode(&policy)
            )));
        }
        Ok(())
    }

    /// `canMutatePersistentTrust`: the non-throwing eligibility check. The controller's respond
    /// uses it before a mutation to return the exact reason code (a policy refusal must not be
    /// reported as `trust_store_corrupt` by a catch-all); the asserting form inside
    /// applyDecision stays as a second line of defence.
    pub fn can_mutate_persistent_trust(&self, workspace_identity: &str) -> bool {
        matches!(
            self.resolve_policy(workspace_identity).policy,
            WorkspaceHookPolicy::UserDecides { .. }
        )
    }

    /// `replacePersistentTrustRecords`.
    pub fn replace_persistent_trust_records(
        &self,
        records: &[WorkspaceHookTrustRecord],
        state: &WorkspaceHookTrustStoreState,
    ) -> Result<(), ContractsError> {
        let mut guard = lock(&self.state);
        let mut previous_workspaces: Vec<String> = Vec::new();
        for record in guard.persistent_records.values() {
            push_unique(&mut previous_workspaces, &record.workspace_identity);
        }
        guard.persistent_records.clear();
        for value in records {
            let record = parse_trust_record(value)?;
            let key = trust_key(&record.workspace_identity, &record.hook_declaration_digest);
            guard.revoked_keys.remove(&key);
            push_unique(&mut previous_workspaces, &record.workspace_identity);
            guard.persistent_records.insert(key, record);
        }
        guard.store_state = state.clone();
        if state.status == WorkspaceHookTrustStoreStatus::Corrupt {
            for workspace_identity in guard.list_known_workspace_identities() {
                push_unique(&mut previous_workspaces, &workspace_identity);
            }
        }
        for workspace_identity in previous_workspaces {
            guard.bump_revision(&workspace_identity);
        }
        Ok(())
    }

    /// `revoke`.
    pub fn revoke(
        &self,
        input: WorkspaceHookTrustRevokeInput<'_>,
    ) -> WorkspaceHookSecurityRevision {
        let mut guard = lock(&self.state);
        let mut digests: Vec<String> = Vec::new();
        for digest in input.hook_declaration_digests {
            push_unique(&mut digests, digest);
        }
        for digest in digests {
            let key = trust_key(input.workspace_identity, &digest);
            guard.persistent_records.remove(&key);
            guard.revoked_keys.insert(key);
        }
        guard.bump_revision(input.workspace_identity)
    }

    /// `evaluateSnapshot`.
    pub fn evaluate_snapshot(
        &self,
        snapshot: &WorkspaceHookBundleSnapshot,
    ) -> Result<WorkspaceHookSnapshotEvaluation, ContractsError> {
        let workspace_identity = snapshot.workspace_identity.clone();
        let mut guard = lock(&self.state);
        guard.ensure_revision(&workspace_identity);
        let policy_result = self.resolve_policy(&workspace_identity);
        let store_status = guard.store_state.status;
        let items = snapshot
            .hooks
            .iter()
            .map(|entry| {
                evaluate_workspace_hook_entry(EvaluateWorkspaceHookEntryInput {
                    entry,
                    snapshot,
                    policy: &policy_result.policy,
                    persistent_records: &guard.persistent_records,
                    revoked_keys: &guard.revoked_keys,
                    store_status,
                })
            })
            .collect::<Result<Vec<_>, _>>()?;
        let security_revision = guard.security_revision(&workspace_identity);
        let reason_code = match policy_result.reason_code {
            Some(reason_code) => Some(reason_code),
            None if store_status == WorkspaceHookTrustStoreStatus::Corrupt => {
                Some(WorkspaceHookReasonCode::TrustStoreCorrupt)
            }
            None => None,
        };
        Ok(WorkspaceHookSnapshotEvaluation {
            workspace_identity,
            bundle_digest: snapshot.bundle_digest.clone(),
            policy: policy_result.policy,
            security_revision,
            store_status,
            reason_code,
            items,
        })
    }

    /// `getSecurityRevision`.
    pub fn get_security_revision(&self, workspace_identity: &str) -> WorkspaceHookSecurityRevision {
        lock(&self.state).security_revision(workspace_identity)
    }

    /// `validateSecurityRevision`.
    pub fn validate_security_revision(
        &self,
        workspace_identity: &str,
        revision: &WorkspaceHookSecurityRevision,
    ) -> bool {
        revision.coordinator_epoch == self.coordinator_epoch
            && revision.counter == lock(&self.state).ensure_revision(workspace_identity)
    }

    fn resolve_policy(&self, workspace_identity: &str) -> ResolvedPolicy {
        let parsed = self
            .policy_provider
            .get_policy(workspace_identity)
            .and_then(|policy| {
                serde_json::to_value(&policy)
                    .map_err(|error| ContractsError::Failed(error.to_string()))
            })
            .and_then(|value: Value| parse_as(&workspace_hook_policy_schema(), &value));
        match parsed {
            Ok(policy) => ResolvedPolicy {
                policy,
                reason_code: None,
            },
            Err(_) => ResolvedPolicy {
                policy: WorkspaceHookPolicy::Deny {
                    reason: "Workspace Hook policy provider unavailable".to_string(),
                    policy_revision: "provider-error:fail-closed".to_string(),
                },
                reason_code: Some(WorkspaceHookReasonCode::BlockedByPolicy),
            },
        }
    }
}

impl CoordinatorState {
    fn bump_revision(&mut self, workspace_identity: &str) -> WorkspaceHookSecurityRevision {
        let counter = self.ensure_revision(workspace_identity) + 1;
        self.revisions
            .insert(workspace_identity.to_string(), counter);
        WorkspaceHookSecurityRevision {
            coordinator_epoch: self.coordinator_epoch.clone(),
            counter,
        }
    }

    fn ensure_revision(&mut self, workspace_identity: &str) -> i64 {
        if let Some(current) = self.revisions.get(workspace_identity) {
            return *current;
        }
        self.revisions.insert(workspace_identity.to_string(), 0);
        0
    }

    fn security_revision(&mut self, workspace_identity: &str) -> WorkspaceHookSecurityRevision {
        WorkspaceHookSecurityRevision {
            coordinator_epoch: self.coordinator_epoch.clone(),
            counter: self.ensure_revision(workspace_identity),
        }
    }

    fn list_known_workspace_identities(&self) -> Vec<String> {
        let mut result: Vec<String> = Vec::new();
        for workspace_identity in self.revisions.keys() {
            push_unique(&mut result, workspace_identity);
        }
        for record in self.persistent_records.values() {
            push_unique(&mut result, &record.workspace_identity);
        }
        result
    }
}

fn parse_trust_record(
    record: &WorkspaceHookTrustRecord,
) -> Result<WorkspaceHookTrustRecord, ContractsError> {
    let value =
        serde_json::to_value(record).map_err(|error| ContractsError::Failed(error.to_string()))?;
    let parsed = workspace_hook_trust_record_schema()
        .parse(&value)
        .map_err(|error| ContractsError::Failed(error.to_string()))?;
    zc_schema::typed::from_value(parsed).map_err(|error| ContractsError::Failed(error.to_string()))
}

fn push_unique(values: &mut Vec<String>, value: &str) {
    if !values.iter().any(|known| known == value) {
        values.push(value.to_string());
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use zc_contracts::hooks::workspace_hook_trust::{
        WorkspaceHookAdmissionClass, WorkspaceHookTrustState,
        create_workspace_hook_bundle_snapshot, workspace_hook_state_admission,
    };

    // Ported from tests/workspace-hook-trust-domain.test.ts (WorkspaceHookTrustCoordinator).

    const DIGEST_A: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
    const DIGEST_B: &str = "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb";
    const BUNDLE: &str = "cccccccccccccccccccccccccccccccccccccccccccccccccccccccccccccccc";
    const WORKSPACE: &str = "local:/workspace";

    struct Entry {
        digest: &'static str,
        command: &'static str,
        hook_index: Option<u64>,
    }

    fn entry(digest: &'static str, command: &'static str) -> Entry {
        Entry {
            digest,
            command,
            hook_index: None,
        }
    }

    fn snapshot(entries: &[Entry]) -> WorkspaceHookBundleSnapshot {
        let hooks: Vec<Value> = entries
            .iter()
            .enumerate()
            .map(|(index, entry)| {
                json!({
                    "reviewItemId": format!("item-{index}"),
                    "event": "SessionStart",
                    "matcherIndex": 0,
                    "hookIndex": entry.hook_index.unwrap_or(index as u64),
                    "sourceFileIndex": 0,
                    "sourceRelativePath": ".zcode/config.json",
                    "matcher": "startup",
                    "type": "command",
                    "command": entry.command,
                    "resolvedTimeoutMs": 60000,
                    "resolvedMaxOutputBytes": 32768,
                    "sourceRootEnabled": true,
                    "declarationEnabled": true,
                    "runtimeHooksEnabled": true,
                    "configuredEnabled": true,
                    "editable": true,
                    "declarationDigestAlgorithm": "sha256",
                    "hookDeclarationDigest": entry.digest
                })
            })
            .collect();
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
            "hooks": hooks,
            "digestAlgorithm": "sha256",
            "bundleDigest": BUNDLE
        }))
        .expect("the fixture snapshot parses")
    }

    fn default_snapshot() -> WorkspaceHookBundleSnapshot {
        snapshot(&[entry(DIGEST_A, "echo one")])
    }

    fn record(digest: &str) -> WorkspaceHookTrustRecord {
        serde_json::from_value(json!({
            "workspaceIdentity": WORKSPACE,
            "hookDeclarationDigest": digest,
            "digestAlgorithm": "sha256",
            "decision": "trusted",
            "grantedAt": "2026-08-06T00:00:00.000Z",
            "bundleDigestAtGrant": BUNDLE,
            "eventAtGrant": "SessionStart",
            "displayCommandAtGrant": "echo one",
            "sourcePathAtGrant": ".zcode/config.json",
            "sourceDiscoveryOrderAtGrant": 0,
            "matcherAtGrant": "startup",
            "matcherIndexAtGrant": 0,
            "hookIndexAtGrant": 0
        }))
        .expect("the fixture record decodes")
    }

    fn ok_state() -> WorkspaceHookTrustStoreState {
        WorkspaceHookTrustStoreState {
            status: WorkspaceHookTrustStoreStatus::Ok,
            recovered_corrupt_path: None,
        }
    }

    fn coordinator(
        epoch: &str,
        provider: Option<Arc<dyn WorkspaceHookPolicyProvider>>,
    ) -> WorkspaceHookTrustCoordinator {
        WorkspaceHookTrustCoordinator::new(WorkspaceHookTrustCoordinatorOptions {
            coordinator_epoch: epoch.to_string(),
            policy_provider: provider,
        })
        .expect("the coordinator starts")
    }

    fn first_state(
        coordinator: &WorkspaceHookTrustCoordinator,
        snapshot: &WorkspaceHookBundleSnapshot,
    ) -> (WorkspaceHookTrustState, bool) {
        let evaluation = coordinator
            .evaluate_snapshot(snapshot)
            .expect("it evaluates");
        (
            evaluation.items[0].trust_state,
            evaluation.items[0].effective_runnable,
        )
    }

    #[test]
    fn decides_synchronously_in_deny_trusted_only_persistent_pending_order() {
        let policy = Arc::new(InMemoryWorkspaceHookPolicyProvider::new(None).expect("a provider"));
        let coordinator = coordinator("epoch-1", Some(policy.clone()));
        coordinator
            .replace_persistent_trust_records(&[record(DIGEST_A)], &ok_state())
            .expect("the records are stored");
        assert_eq!(
            first_state(&coordinator, &default_snapshot()),
            (WorkspaceHookTrustState::TrustedPersistent, true)
        );

        policy
            .set_workspace_policy(
                WORKSPACE,
                &WorkspaceHookPolicy::AllowTrustedOnly {
                    reason: None,
                    policy_revision: "managed:1".to_string(),
                },
            )
            .expect("the policy is set");
        let changed = snapshot(&[entry(DIGEST_B, "echo two")]);
        assert_eq!(
            first_state(&coordinator, &changed),
            (WorkspaceHookTrustState::BlockedPolicy, false)
        );

        policy
            .set_workspace_policy(
                WORKSPACE,
                &WorkspaceHookPolicy::UserDecides {
                    policy_revision: "managed:2".to_string(),
                },
            )
            .expect("the policy is set");
        assert_eq!(
            first_state(&coordinator, &changed),
            (WorkspaceHookTrustState::StaleDigest, false)
        );

        policy
            .set_workspace_policy(
                WORKSPACE,
                &WorkspaceHookPolicy::Deny {
                    reason: "organization disabled workspace hooks".to_string(),
                    policy_revision: "managed:3".to_string(),
                },
            )
            .expect("the policy is set");
        assert_eq!(
            first_state(&coordinator, &default_snapshot()),
            (WorkspaceHookTrustState::BlockedPolicy, false)
        );
    }

    #[test]
    fn unpersisted_trust_is_never_granted_by_a_session_or_a_rebuilt_coordinator() {
        let first = coordinator("epoch-1", None);
        assert_eq!(
            first_state(&first, &default_snapshot()).0,
            WorkspaceHookTrustState::PendingTrust
        );
        let restarted = coordinator("epoch-2", None);
        assert_eq!(
            first_state(&restarted, &default_snapshot()).0,
            WorkspaceHookTrustState::PendingTrust
        );
    }

    #[test]
    fn policy_records_and_revoke_raise_the_revision_and_old_revisions_fail() {
        let policy = Arc::new(InMemoryWorkspaceHookPolicyProvider::new(None).expect("a provider"));
        let coordinator = coordinator("epoch-1", Some(policy.clone()));
        let initial = coordinator.get_security_revision(WORKSPACE);

        coordinator
            .replace_persistent_trust_records(&[record(DIGEST_A)], &ok_state())
            .expect("the records are stored");
        let granted = coordinator.get_security_revision(WORKSPACE);
        assert!(granted.counter > initial.counter);
        assert!(!coordinator.validate_security_revision(WORKSPACE, &initial));
        assert!(coordinator.validate_security_revision(WORKSPACE, &granted));

        let digests = [DIGEST_A.to_string()];
        coordinator.revoke(WorkspaceHookTrustRevokeInput {
            workspace_identity: WORKSPACE,
            hook_declaration_digests: &digests,
        });
        let revoked = coordinator.get_security_revision(WORKSPACE);
        assert!(revoked.counter > granted.counter);
        let evaluation = coordinator
            .evaluate_snapshot(&default_snapshot())
            .expect("it evaluates");
        assert_eq!(
            evaluation.items[0].trust_state,
            WorkspaceHookTrustState::Revoked
        );
        assert_eq!(
            evaluation.items[0].admission_class,
            workspace_hook_state_admission(WorkspaceHookTrustState::Revoked).admission_class
        );
        assert_eq!(
            evaluation.items[0].admission_class,
            WorkspaceHookAdmissionClass::Pending
        );
        assert!(!evaluation.items[0].effective_runnable);

        policy
            .set_workspace_policy(
                WORKSPACE,
                &WorkspaceHookPolicy::Deny {
                    reason: "hot update".to_string(),
                    policy_revision: "managed:4".to_string(),
                },
            )
            .expect("the policy is set");
        assert!(coordinator.get_security_revision(WORKSPACE).counter > revoked.counter);
    }

    struct FailingProvider;

    impl WorkspaceHookPolicyProvider for FailingProvider {
        fn get_policy(
            &self,
            _workspace_identity: &str,
        ) -> Result<WorkspaceHookPolicy, ContractsError> {
            Err(ContractsError::Failed(
                "managed provider unavailable".to_string(),
            ))
        }

        fn subscribe(
            &self,
            _listener: super::super::workspace_hook_policy::WorkspaceHookPolicyListener,
        ) -> Box<dyn FnOnce() + Send> {
            Box::new(|| {})
        }
    }

    #[test]
    fn a_failing_policy_provider_fails_closed_and_forbids_trust_writes() {
        let coordinator = coordinator("epoch-1", Some(Arc::new(FailingProvider)));
        let evaluation = coordinator
            .evaluate_snapshot(&default_snapshot())
            .expect("it evaluates");
        assert!(matches!(
            evaluation.policy,
            WorkspaceHookPolicy::Deny { .. }
        ));
        assert_eq!(
            evaluation.items[0].trust_state,
            WorkspaceHookTrustState::BlockedPolicy
        );
        assert!(!evaluation.items[0].effective_runnable);
        let error = coordinator
            .assert_persistent_trust_mutation_allowed(WORKSPACE)
            .expect_err("the mutation is refused");
        assert!(
            error
                .to_string()
                .contains("does not allow persistent Trust mutation")
        );
    }

    #[test]
    fn a_corrupt_store_fails_closed_and_an_exact_slot_shows_a_stale_digest() {
        let coordinator = coordinator("epoch-1", None);
        coordinator
            .replace_persistent_trust_records(&[record(DIGEST_A)], &ok_state())
            .expect("the records are stored");
        let changed = snapshot(&[Entry {
            hook_index: Some(0),
            ..entry(DIGEST_B, "echo changed")
        }]);
        assert_eq!(
            first_state(&coordinator, &changed),
            (WorkspaceHookTrustState::StaleDigest, false)
        );

        coordinator
            .replace_persistent_trust_records(
                &[],
                &WorkspaceHookTrustStoreState {
                    status: WorkspaceHookTrustStoreStatus::Corrupt,
                    recovered_corrupt_path: Some("/security/store.corrupt-1".to_string()),
                },
            )
            .expect("the state is stored");
        let evaluation = coordinator
            .evaluate_snapshot(&default_snapshot())
            .expect("it evaluates");
        assert_eq!(
            evaluation.store_status,
            WorkspaceHookTrustStoreStatus::Corrupt
        );
        assert_eq!(
            evaluation.reason_code,
            Some(WorkspaceHookReasonCode::TrustStoreCorrupt)
        );
        assert_eq!(
            evaluation.items[0].trust_state,
            WorkspaceHookTrustState::BlockedUntrusted
        );
        assert!(!evaluation.items[0].effective_runnable);
    }
}
