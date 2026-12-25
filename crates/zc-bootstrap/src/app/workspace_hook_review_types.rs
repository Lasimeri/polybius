//! Port of `apps/zcode-cli/packages/bootstrap/src/app/workspace-hook-review-types.ts` (78
//! lines): the ports and results of the workspace hook review controller.
//!
//! Differences from the TypeScript:
//! - `Promise<T>` members block and return `Result<T, RuntimeError>`.
//! - `store: Promise<WorkspaceHookTrustStoreMutationPort>` is [`WorkspaceHookTrustStoreReady`], a
//!   blocking wait for the store that returns promptly once the token fires, like
//!   `WorkspaceHookAdmissionReady` of the core.

use std::sync::Arc;

use zc_contracts::events::session_events::{
    WorkspaceHookAdmissionUpdatedPayload, WorkspaceHookReviewSettledPayload,
    WorkspaceHookReviewSupersededPayload,
};
use zc_contracts::hooks::workspace_hook_trust::{
    WorkspaceHookBundleSnapshot, WorkspaceHookReasonCode,
};
use zc_contracts::hooks::workspace_hook_trust_store::WorkspaceHookTrustRecord;
use zc_contracts::logging::logger::Logger;
use zc_core::hooks::workspace_hook_runtime_admission::WorkspaceHookRuntimeAdmissionPort;
use zc_core::hooks::workspace_hook_trust_coordinator::WorkspaceHookTrustCoordinator;
use zc_core::runtime::types::RuntimeError;
use zc_rt::CancelToken;
use zc_shared::zcode_protocol_v4::workspace_hook_review::WorkspaceHookReviewRequestPayload;

/// `WorkspaceHookReviewLifecycleEvent`: the session event the controller asks its host to
/// append.
#[derive(Debug, Clone, PartialEq)]
pub enum WorkspaceHookReviewLifecycleEvent {
    /// `WorkspaceHookReviewRequested`.
    Requested {
        /// `payload.request`.
        request: Box<WorkspaceHookReviewRequestPayload>,
    },
    /// `WorkspaceHookReviewSettled`.
    Settled(WorkspaceHookReviewSettledPayload),
    /// `WorkspaceHookReviewSuperseded`.
    Superseded(WorkspaceHookReviewSupersededPayload),
    /// `WorkspaceHookAdmissionUpdated`.
    AdmissionUpdated(WorkspaceHookAdmissionUpdatedPayload),
}

/// `WorkspaceHookReviewHostPort`.
pub trait WorkspaceHookReviewHostPort: Send + Sync {
    /// `taskId`.
    fn task_id(&self) -> &str;
    /// `runId`.
    fn run_id(&self) -> &str;
    /// `workspaceLabel`.
    fn workspace_label(&self) -> &str;
    /// `remoteSessionId`.
    fn remote_session_id(&self) -> Option<&str>;
    /// `emit(event)`.
    fn emit(&self, event: WorkspaceHookReviewLifecycleEvent) -> Result<(), RuntimeError>;
}

/// The first parameter of [`WorkspaceHookReviewMutationPort::toggle`].
#[derive(Debug, Clone)]
pub struct WorkspaceHookReviewToggleInput {
    /// `snapshot`.
    pub snapshot: WorkspaceHookBundleSnapshot,
    /// `reviewItemId`.
    pub review_item_id: String,
    /// `enabled`.
    pub enabled: bool,
}

/// `WorkspaceHookReviewMutationPort`.
pub trait WorkspaceHookReviewMutationPort: Send + Sync {
    /// `toggle(input, onWriteCommitted)`: the snapshot after the write.
    fn toggle(
        &self,
        input: &WorkspaceHookReviewToggleInput,
        on_write_committed: &mut dyn FnMut() -> Result<(), RuntimeError>,
    ) -> Result<WorkspaceHookBundleSnapshot, RuntimeError>;
}

/// `WorkspaceHookTrustStoreMutationPort`; both functions return the records of the store.
pub trait WorkspaceHookTrustStoreMutationPort: Send + Sync {
    /// `grant(records)`.
    fn grant(
        &self,
        records: &[WorkspaceHookTrustRecord],
    ) -> Result<Vec<WorkspaceHookTrustRecord>, RuntimeError>;
    /// `revoke({ workspaceIdentity, hookDeclarationDigests? })`.
    fn revoke(
        &self,
        workspace_identity: &str,
        hook_declaration_digests: Option<&[String]>,
    ) -> Result<Vec<WorkspaceHookTrustRecord>, RuntimeError>;
}

/// `WorkspaceHookReviewCommandResult`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum WorkspaceHookReviewCommandResult {
    /// `accepted: true`.
    Accepted {
        /// `reviewItemIds`.
        review_item_ids: Vec<String>,
    },
    /// `accepted: false`.
    Refused {
        /// `reasonCode`.
        reason_code: WorkspaceHookReasonCode,
    },
}

/// `store`: blocks until the trust store is loaded.
pub type WorkspaceHookTrustStoreReady = Arc<
    dyn Fn(&CancelToken) -> Result<Arc<dyn WorkspaceHookTrustStoreMutationPort>, RuntimeError>
        + Send
        + Sync,
>;

/// `WorkspaceHookReviewControllerOptions`.
#[derive(Clone)]
pub struct WorkspaceHookReviewControllerOptions {
    /// `admission`.
    pub admission: Arc<dyn WorkspaceHookRuntimeAdmissionPort>,
    /// The clock of the reviews' time limits, and of `now` when none is given. The original takes
    /// the global `setTimeout` and `Date.now`.
    pub clock: Arc<dyn zc_rt::Clock>,
    /// `appVersion`.
    pub app_version: Option<String>,
    /// `coordinator`.
    pub coordinator: Arc<WorkspaceHookTrustCoordinator>,
    /// `host`.
    pub host: Arc<dyn WorkspaceHookReviewHostPort>,
    /// `logger`.
    pub logger: Option<Arc<dyn Logger>>,
    /// `mutation`.
    pub mutation: Arc<dyn WorkspaceHookReviewMutationPort>,
    /// `sessionId`.
    pub session_id: String,
    /// `store`.
    pub store: WorkspaceHookTrustStoreReady,
    /// `now`.
    pub now: Option<Arc<dyn Fn() -> i64 + Send + Sync>>,
    /// `createId`.
    pub create_id: Option<Arc<dyn Fn() -> String + Send + Sync>>,
}
