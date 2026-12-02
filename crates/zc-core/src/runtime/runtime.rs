//! Port of `apps/zcode-cli/packages/core/src/runtime.ts` (40 lines): the public face of the
//! runtime: `AgentRuntime`, the types callers name, and `RuntimeFactory`.
//!
//! WAITS ON: `AgentRuntime` (runtime/agent_runtime.rs, lane t5; waits on the items listed in
//! runtime/internal.rs), `AgentRuntimeDeps` and `ResumeSessionResult` (runtime/types.rs, lane t5;
//! wait on `ToolRegistry`, `ToolExecutor`, `WorkspaceHookRuntimeAdmissionPort`,
//! `SessionHistoryHydrationResult`), and the method files of part 9 and 10
//! (`WorkspaceGenerateTextInput`, `WorkspaceGenerateTextResult`, `StartSavedWorkflowRunResult`,
//! `AmendWorkflowRunSettingsInput`, `AmendWorkflowRunSettingsResult`: methods/
//! workspace_generate_text.rs, dynamic_workflow_run_start.rs, dynamic_workflow_run_settings.rs,
//! lane t5, skeletons). Written, not compiled.
//!
//! Mapping: `create(config): Promise<AgentRuntime>` is a blocking constructor that may fail.

#[cfg(any())]
mod unverified {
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
        ExecuteTurnOptions, ModelExecutionContext, PermissionDecisionResult,
        PromptAdmissionOptions, PromptAdmissionReceipt, ProviderRuntimeHeadersPort,
        ResumeSessionOptions, ResumeSessionResult, StopActiveForegroundExecutionOptions,
        StopActiveForegroundExecutionResult, TurnResult, WorkspaceCheckpointSummary,
        WorkspaceFileRewindApplyResult, WorkspaceFileRewindPreview, WorkspaceForkResult,
        WorkspaceRewindRestoredFile, WorkspaceRewindResult,
    };

    use super::types::RuntimeError;

    /// `RuntimeFactory`.
    pub trait RuntimeFactory: Send + Sync {
        /// `create(config)`.
        fn create(&self, config: AgentRuntimeConfig) -> Result<Arc<AgentRuntime>, RuntimeError>;
    }
}
