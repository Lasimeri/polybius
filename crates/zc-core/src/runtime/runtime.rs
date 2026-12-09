//! Port of `apps/zcode-cli/packages/core/src/runtime.ts` (40 lines): the public face of the
//! runtime: `AgentRuntime`, the types callers name, and `RuntimeFactory`.
//!
//! Kept in place inside `#[cfg(any())]`: the re-exports of the method files of parts 9 and 10,
//! WAITS ON `WorkspaceGenerateTextInput`, `WorkspaceGenerateTextResult`,
//! `StartSavedWorkflowRunResult`, `AmendWorkflowRunSettingsInput`,
//! `AmendWorkflowRunSettingsResult` (methods/workspace_generate_text.rs,
//! dynamic_workflow_run_start.rs, dynamic_workflow_run_settings.rs, lane t5, skeletons).
//!
//! Mapping: `create(config): Promise<AgentRuntime>` is a blocking constructor that may fail.

use std::sync::Arc;

pub use super::agent_runtime::AgentRuntime;
#[cfg(any())]
pub use super::methods::dynamic_workflow_run_settings::{
    AmendWorkflowRunSettingsInput, AmendWorkflowRunSettingsResult,
};
#[cfg(any())]
pub use super::methods::dynamic_workflow_run_start::StartSavedWorkflowRunResult;
#[cfg(any())]
pub use super::methods::workspace_generate_text::{
    WorkspaceGenerateTextInput, WorkspaceGenerateTextResult,
};
pub use super::types::{
    ActiveTurnInfo, AgentRuntimeConfig, AgentRuntimeDeps, ConversationRewindResult,
    ExecuteTurnOptions, ModelExecutionContext, PermissionDecisionResult, PromptAdmissionOptions,
    PromptAdmissionReceipt, ProviderRuntimeHeadersPort, ResumeSessionOptions, ResumeSessionResult,
    StopActiveForegroundExecutionOptions, StopActiveForegroundExecutionResult, TurnResult,
    WorkspaceCheckpointSummary, WorkspaceFileRewindApplyResult, WorkspaceFileRewindPreview,
    WorkspaceForkResult, WorkspaceRewindRestoredFile, WorkspaceRewindResult,
};

use super::types::RuntimeError;

/// `RuntimeFactory`.
pub trait RuntimeFactory: Send + Sync {
    /// `create(config)`.
    fn create(&self, config: AgentRuntimeConfig) -> Result<Arc<AgentRuntime>, RuntimeError>;
}
