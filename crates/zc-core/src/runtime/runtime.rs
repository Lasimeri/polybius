//! Port of `apps/zcode-cli/packages/core/src/runtime.ts` (40 lines): the public face of the
//! runtime: `AgentRuntime`, the types callers name, and `RuntimeFactory`.
//!
//! No gate: the re-exports of the method files (dynamic_workflow_run_start.rs,
//! dynamic_workflow_run_settings.rs, workspace_generate_text.rs) name types that exist.
//!
//! Mapping: `create(config): Promise<AgentRuntime>` is a blocking constructor that may fail.

use std::sync::Arc;

pub use super::agent_runtime::AgentRuntime;
pub use super::methods::dynamic_workflow_run_settings::{
    AmendWorkflowRunSettingsInput, AmendWorkflowRunSettingsResult,
};
pub use super::methods::dynamic_workflow_run_start::StartSavedWorkflowRunResult;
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
