//! Port of `apps/zcode-cli/packages/core/src/hooks/workspace-hook-trust-evaluation.ts` (99
//! lines): the trust state of one workspace hook entry.
//!
//! Differences: the object parameter is [`EvaluateWorkspaceHookEntryInput`]; the maps and sets
//! are `HashMap` / `HashSet` (their iteration order is never visible: the stale-slot search only
//! asks whether any record matches); the schema parse may fail, so the result is a `Result`.
//! `WORKSPACE_HOOK_STATE_ADMISSION_MAP[state]` is the contracts' `workspace_hook_state_admission`.
//! `record.matcherAtGrant === entry.matcher` compares an absent record matcher as `undefined`,
//! which equals neither `null` nor a string.

use std::collections::{HashMap, HashSet};

use serde_json::{Map, Value, json};
use zc_contracts::errors::index::{ContractsError, parse_as};
use zc_contracts::hooks::workspace_hook_trust::{
    CanonicalWorkspaceHookEntry, WorkspaceHookAdmissionClass, WorkspaceHookBundleSnapshot,
    WorkspaceHookEffectiveState, WorkspaceHookTrustState, workspace_hook_effective_state_schema,
    workspace_hook_state_admission,
};
use zc_contracts::hooks::workspace_hook_trust_store::WorkspaceHookPolicy;
use zc_json::maybe::Maybe;
use zc_shared::workspace_hook_trust_store_file::WorkspaceHookTrustRecord;

use super::workspace_hook_trust_types::WorkspaceHookTrustStoreStatus;

/// The object parameter of [`evaluate_workspace_hook_entry`].
#[derive(Debug, Clone, Copy)]
pub struct EvaluateWorkspaceHookEntryInput<'a> {
    /// The entry.
    pub entry: &'a CanonicalWorkspaceHookEntry,
    /// The snapshot that holds it.
    pub snapshot: &'a WorkspaceHookBundleSnapshot,
    /// The policy that applies.
    pub policy: &'a WorkspaceHookPolicy,
    /// The persistent records by [`trust_key`].
    pub persistent_records: &'a HashMap<String, WorkspaceHookTrustRecord>,
    /// The keys revoked in this process.
    pub revoked_keys: &'a HashSet<String>,
    /// The trust store status.
    pub store_status: WorkspaceHookTrustStoreStatus,
}

/// `evaluateWorkspaceHookEntry`.
pub fn evaluate_workspace_hook_entry(
    input: EvaluateWorkspaceHookEntryInput<'_>,
) -> Result<WorkspaceHookEffectiveState, ContractsError> {
    let EvaluateWorkspaceHookEntryInput {
        entry,
        snapshot,
        policy,
        ..
    } = input;
    let key = trust_key(&snapshot.workspace_identity, &entry.hook_declaration_digest);
    let persistent = input.persistent_records.get(&key);
    let is_deny = matches!(policy, WorkspaceHookPolicy::Deny { .. });

    let trust_state = if is_deny {
        WorkspaceHookTrustState::BlockedPolicy
    } else if input.store_status == WorkspaceHookTrustStoreStatus::Corrupt {
        WorkspaceHookTrustState::BlockedUntrusted
    } else if matches!(policy, WorkspaceHookPolicy::AllowTrustedOnly { .. }) {
        if persistent.is_some() {
            WorkspaceHookTrustState::TrustedPersistent
        } else {
            WorkspaceHookTrustState::BlockedPolicy
        }
    } else if persistent.is_some() {
        WorkspaceHookTrustState::TrustedPersistent
    } else if input.revoked_keys.contains(&key) {
        WorkspaceHookTrustState::Revoked
    } else if has_stale_slot_record(snapshot, entry, input.persistent_records.values()) {
        WorkspaceHookTrustState::StaleDigest
    } else {
        WorkspaceHookTrustState::PendingTrust
    };

    let mapped = workspace_hook_state_admission(trust_state);
    let source_path = snapshot
        .source_files
        .get(entry.source_file_index as usize)
        .map(|source| source.canonical_path.clone())
        .unwrap_or_else(|| entry.source_relative_path.clone());
    let mut state = Map::new();
    state.insert("reviewItemId".to_string(), json!(entry.review_item_id));
    state.insert(
        "sourceRootEnabled".to_string(),
        json!(entry.source_root_enabled),
    );
    state.insert(
        "declarationEnabled".to_string(),
        json!(entry.declaration_enabled),
    );
    state.insert(
        "runtimeHooksEnabled".to_string(),
        json!(entry.runtime_hooks_enabled),
    );
    state.insert(
        "configuredEnabled".to_string(),
        json!(entry.configured_enabled),
    );
    state.insert("editable".to_string(), json!(entry.editable));
    state.insert("trustState".to_string(), json!(trust_state.as_str()));
    state.insert(
        "admissionClass".to_string(),
        json!(mapped.admission_class.as_str()),
    );
    state.insert(
        "effectiveRunnable".to_string(),
        json!(
            mapped.admission_class == WorkspaceHookAdmissionClass::Admitted
                && entry.configured_enabled
                && !is_deny
        ),
    );
    state.insert(
        "workspaceIdentity".to_string(),
        json!(snapshot.workspace_identity),
    );
    state.insert("bundleDigest".to_string(), json!(snapshot.bundle_digest));
    state.insert(
        "hookDeclarationDigest".to_string(),
        json!(entry.hook_declaration_digest),
    );
    state.insert("sourcePaths".to_string(), json!([source_path]));
    state.insert("reasonCode".to_string(), json!(mapped.reason_code.as_str()));
    parse_as(
        &workspace_hook_effective_state_schema(),
        &Value::Object(state),
    )
}

/// `trustKey`: `workspaceIdentity`, NUL, `hookDeclarationDigest`.
pub fn trust_key(workspace_identity: &str, hook_declaration_digest: &str) -> String {
    format!("{workspace_identity}\u{0}{hook_declaration_digest}")
}

fn has_stale_slot_record<'a>(
    snapshot: &WorkspaceHookBundleSnapshot,
    entry: &CanonicalWorkspaceHookEntry,
    records: impl Iterator<Item = &'a WorkspaceHookTrustRecord>,
) -> bool {
    let Some(source) = snapshot.source_files.get(entry.source_file_index as usize) else {
        return false;
    };
    for record in records {
        if record.workspace_identity != snapshot.workspace_identity {
            continue;
        }
        if record.hook_declaration_digest == entry.hook_declaration_digest {
            continue;
        }
        let (Some(discovery_order), Some(matcher_index), Some(hook_index)) = (
            record.source_discovery_order_at_grant,
            record.matcher_index_at_grant,
            record.hook_index_at_grant,
        ) else {
            continue;
        };
        let same_matcher = match (&record.matcher_at_grant, &entry.matcher) {
            (Maybe::Null, None) => true,
            (Maybe::Value(recorded), Some(matcher)) => recorded == matcher,
            _ => false,
        };
        if record.event_at_grant == entry.event
            && record.source_path_at_grant == entry.source_relative_path
            && discovery_order == source.discovery_order
            && same_matcher
            && matcher_index == entry.matcher_index
            && hook_index == entry.hook_index
        {
            return true;
        }
    }
    false
}
