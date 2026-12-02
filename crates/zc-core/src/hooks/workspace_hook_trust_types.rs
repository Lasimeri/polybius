//! Port of `apps/zcode-cli/packages/core/src/hooks/workspace-hook-trust-types.ts` (23 lines):
//! the state of the trust store and the evaluation of one bundle snapshot.
//!
//! Differences: none (the string union is an enum with its wire values).

use serde::{Deserialize, Serialize};
use zc_contracts::hooks::workspace_hook_trust::{
    WorkspaceHookEffectiveState, WorkspaceHookReasonCode, WorkspaceHookSecurityRevision,
};
use zc_contracts::hooks::workspace_hook_trust_store::WorkspaceHookPolicy;

/// `WorkspaceHookTrustStoreStatus`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum WorkspaceHookTrustStoreStatus {
    /// No store file yet.
    #[serde(rename = "missing")]
    Missing,
    /// The store was read.
    #[serde(rename = "ok")]
    Ok,
    /// The store could not be read.
    #[serde(rename = "corrupt")]
    Corrupt,
}

/// `WorkspaceHookTrustStoreState`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkspaceHookTrustStoreState {
    /// The status.
    pub status: WorkspaceHookTrustStoreStatus,
    /// Where a corrupt store was moved.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub recovered_corrupt_path: Option<String>,
}

/// `WorkspaceHookSnapshotEvaluation`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkspaceHookSnapshotEvaluation {
    /// The workspace.
    pub workspace_identity: String,
    /// The bundle digest of the snapshot.
    pub bundle_digest: String,
    /// The policy that applied.
    pub policy: WorkspaceHookPolicy,
    /// The security revision at evaluation time.
    pub security_revision: WorkspaceHookSecurityRevision,
    /// The trust store status.
    pub store_status: WorkspaceHookTrustStoreStatus,
    /// Why the snapshot as a whole is blocked.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason_code: Option<WorkspaceHookReasonCode>,
    /// One effective state per hook of the snapshot.
    pub items: Vec<WorkspaceHookEffectiveState>,
}
