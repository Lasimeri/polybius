//! Port of `apps/zcode-cli/packages/core/src/index.ts` (196 lines): the core package barrel.
//!
//! Each `export * from "./x.js"` is `pub use super::x::*;`, each named re-export a named
//! `pub use` of the Rust file the ledger names. Every name was checked against the target file
//! (generator `lanes/t8/scratch/index_spec.txt`). A re-export whose target file is still a
//! one-line skeleton, or whose items stand gated in place there, is gated here in place with
//! `WAITS ON:`. Deviations: `permission/index.rs` re-exports only `service.rs` (not
//! `broker.rs`), so the broker names come from `permission::broker` directly; `color` is the
//! module `output::color`.

// Agent components
pub use super::agent::index::*;

// Context Builder
pub use super::context::index::*;

// Compact helpers
pub use super::compact::index::*;

// Memory paths
pub use super::memory::project_root::resolve_project_memory_root;

// Tool components
pub use super::tool::bash_timeout_policy::{
    BashTimeoutPolicy, DEFAULT_BASH_MAX_TIMEOUT_MS, DEFAULT_BASH_TIMEOUT_MS,
    DEFAULT_BASH_TIMEOUT_POLICY, resolve_bash_timeout_ms, resolve_bash_timeout_policy,
};
pub use super::tool::executor::executor::{ToolExecutor, ToolExecutorImpl, create_tool_executor};
pub use super::tool::handlers::index::{built_in_tools, register_built_in_tools};
// WAITS ON: crates/zc-core/src/tool/handlers/saved_workflows/index.rs (skeleton)
#[cfg(any())]
pub use super::tool::handlers::saved_workflows::index::{
    ResolvedSavedWorkflow, SAVED_WORKFLOW_SENTINEL, SavedWorkflowListResult,
    SavedWorkflowMoveResult, SavedWorkflowParseErrorReason, SavedWorkflowParseResult,
    SavedWorkflowResolveFailure, SavedWorkflowResolveResult, SavedWorkflowRoot,
    SavedWorkflowRootsOptions, WorkflowArgsValidation, find_saved_workflow_shadowing,
    list_saved_workflows, move_saved_workflow, parse_saved_workflow, resolve_saved_workflow,
    save_saved_workflow, saved_workflow_exists, saved_workflow_file_name, saved_workflow_path,
    saved_workflow_root, saved_workflow_roots, serialize_saved_workflow, validate_workflow_args,
};
// WAITS ON: crates/zc-core/src/tool/handlers/submit_result.rs (skeleton)
#[cfg(any())]
pub use super::tool::handlers::submit_result::{
    create_submit_result_tool_entry, submit_result_tool_entry,
};
// WAITS ON: crates/zc-core/src/tool/handlers/workflow_drafts.rs (skeleton)
#[cfg(any())]
pub use super::tool::handlers::workflow_drafts::{WriteWorkflowDraftInput, write_workflow_draft};
// WAITS ON: crates/zc-core/src/tool/handlers/workflow_script_analysis.rs (skeleton)
#[cfg(any())]
pub use super::tool::handlers::workflow_script_analysis::analyze_script;
pub use super::tool::registry::{ToolRegistry, ToolRegistryImpl, create_tool_registry};
pub use super::tool::scheduler::{
    READ_ONLY_TOOLS, ToolDependency, ToolSchedule, ToolScheduleItem, ToolScheduler,
    default_tool_scheduler,
};
pub use super::tool::types::{
    ExecutableToolCall, ToolBatchEvent, ToolBatchResult, ToolEntry, ToolExecutionContext,
    ToolExecutionResult, ToolHandler, ToolMetadata, ToolResultSerialization,
};

// Hooks
pub use super::hooks::index::*;

// MCP components
pub use super::mcp::index::*;

// Plugin conversation references (@ Plugin capability hint)
// WAITS ON: crates/zc-core/src/plugin_reference/index.rs (skeleton)
#[cfg(any())]
pub use super::plugin_reference::index::*;

// Node REPL/browser-use plugin runtime primitives
// WAITS ON: crates/zc-core/src/browser_client/index.rs (skeleton)
#[cfg(any())]
pub use super::browser_client::index::{BrowserClientTransport, setup_browser_runtime};
// WAITS ON: crates/zc-core/src/repl/node_repl_session.rs (skeleton)
#[cfg(any())]
pub use super::repl::node_repl_session::{
    NodeReplCuaAppIdentity, NodeReplImage, NodeReplRequestMeta, NodeReplRunResult, NodeReplSession,
    NodeReplSessionOptions, NodeReplStructuredResult,
};

// Subagent components
pub use super::subagent::index::*;

// Runtime task components
pub use super::runtime_task::index::*;

// Workflow components
// WAITS ON: crates/zc-core/src/workflow/definition.rs (skeleton)
#[cfg(any())]
pub use super::workflow::definition::*;
// WAITS ON: crates/zc-core/src/workflow/expert/expert.rs (skeleton)
#[cfg(any())]
pub use super::workflow::expert::expert::*;
// WAITS ON: crates/zc-core/src/workflow/lifecycle.rs (skeleton)
#[cfg(any())]
pub use super::workflow::lifecycle::*;
// WAITS ON: crates/zc-core/src/workflow/scheduler/scheduler.rs (skeleton)
#[cfg(any())]
pub use super::workflow::scheduler::scheduler::*;

// Permission components
pub use super::permission::broker::{
    DenyPermissionBroker, ManualPermissionBroker, ManualPermissionBrokerOptions,
    create_deny_permission_broker, create_manual_permission_broker,
};
pub use super::permission::service::{
    PermissionBehavior, PermissionConfig, PermissionContext, PermissionDecisionResult,
    PermissionService, PermissionToolCapability, default_permission_config,
};

// Runtime
pub use super::runtime::helpers::child_client_ports::{ChildClientPortsContext, ClientFacingPorts};
pub use super::runtime::helpers::persisted_remote_session_path_repair::repair_persisted_remote_session_paths;
pub use super::runtime::helpers::steering::{clone_message_for_fork, clone_part_for_fork};
pub use super::runtime::helpers::turn_errors::create_external_turn_fault_error;
pub use super::runtime::runtime::{
    ActiveTurnInfo, AgentRuntime, AgentRuntimeConfig, AgentRuntimeDeps, ConversationRewindResult,
    ExecuteTurnOptions, ModelExecutionContext, PromptAdmissionOptions, PromptAdmissionReceipt,
    ProviderRuntimeHeadersPort, ResumeSessionOptions, ResumeSessionResult, RuntimeFactory,
    TurnResult, WorkspaceCheckpointSummary, WorkspaceFileRewindApplyResult,
    WorkspaceFileRewindPreview, WorkspaceForkResult, WorkspaceRewindRestoredFile,
    WorkspaceRewindResult,
};
// WAITS ON: crates/zc-core/src/runtime/methods/dynamic_workflow_run_settings.rs,
// dynamic_workflow_run_start.rs and workspace_generate_text.rs (their re-exports in
// runtime/runtime.rs stand gated)
#[cfg(any())]
pub use super::runtime::runtime::{
    AmendWorkflowRunSettingsInput, AmendWorkflowRunSettingsResult, StartSavedWorkflowRunResult,
    WorkspaceGenerateTextInput, WorkspaceGenerateTextResult,
};

// Output helpers
pub use super::output::{color, format_json, supports_color};

// Environment helpers
pub use super::environment::{RuntimeInfo, get_runtime_info};

pub use zc_contracts::events::session_events::{SessionEvent, SessionEventType};
pub use zc_contracts::interfaces::session_port::SessionEventSink;
pub use zc_contracts::logging::logger::{LogContext, LogEntry, LogLevel, Logger, LoggerFactory};
