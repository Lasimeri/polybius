//! Port of `apps/zcode-cli/packages/core/src/runtime/types.ts` (982 lines): the runtime's
//! configuration, options, results and turn-state shapes.
//!
//! Mapping (lanes/t5/STATUS.md section 2): `AbortSignal` fields are `Option<CancelToken>`
//! (absence is tested by the original), `AbortController` is an owned `CancelToken`, a
//! `Promise<T>` held as a value is a `zc_rt::Deferred<Result<T, RuntimeError>>`, `Date` is
//! milliseconds since the epoch, a JavaScript `Map` / `Set` whose order is visible is an
//! insertion-ordered `Vec`, inline object and literal-union types get a name of their own, and
//! an intersection `A & B` is a struct holding `A` as `base` that dereferences to it.
//!
//! Every item of types.ts is ported (`ResumeSessionResult` unwrapped in the fourth run, once
//! agent/session_history_hydrator.rs compiled). `AgentRuntimeDeps` is consumed by the
//! constructor (no `Clone`: it holds the optional `ContextBuilder` by value); its
//! `now: () => Date` answers epoch milliseconds.
//!
//! Added in Rust: [`RuntimeError`] and [`ThrownError`], the runtime's error enum (PORTING.md
//! section 6; zc-core has no `error.rs`): the JavaScript `Error` values the runtime throws and
//! inspects; [`SharedPromise`], a promise the runtime stores and several callers await
//! (`mcpStartupPromise`, the pending session persistence), which `zc_rt::Deferred` (one waiter)
//! cannot be.

use std::fmt;
use std::ops::{Deref, DerefMut};
use std::sync::Arc;

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use zc_contracts::compact::index::{CompactPhase, CompactReason, CompactTrigger};
use zc_contracts::config::index::ModelAnomalyGuardConfigPatch;
use zc_contracts::errors::index::CoreError;
use zc_contracts::events::session_events::{
    ContextUsageBreakdownItem, OffPeakRunType, SessionEvent, TurnExecutionModelFallbackReason,
};
use zc_contracts::hooks::index::HooksRuntimeConfig;
use zc_contracts::interfaces::context_source_port::{
    EnvInfo, ProjectContext, ResolvedUserInstructions, UserInstructionsOptions,
};
use zc_contracts::interfaces::execution_port::{EmbeddedSearchBackend, ExecutionShellSelection};
use zc_contracts::interfaces::permission_port::PermissionUpdate;
use zc_contracts::interfaces::runtime_input_presentation::RuntimeInputPresentation;
use zc_contracts::interfaces::session_port::{
    CollaborationMode, PendingTurnInput, PortError, SessionProjection, SharedContextRef,
    TurnInputIntentMetadata, TurnSteerResult,
};
use zc_contracts::interfaces::session_store_port::{
    AttachmentImageMetadata, AttachmentStorageMetadata, FilePartSource, ForkChildSessionMetadata,
    ForkCommandFact, ForkInitialInput, MessageVisibility, SessionTaskType,
    StableForkGoalBoundaryMetadata, StableForkTargetMetadata, SyntheticUserMessageSource,
};
use zc_contracts::interfaces::shared::{
    JsRecord, MessageId, PartId, QueryId, SessionId, ToolCallId, TraceId, TurnId, WorkspaceId,
};
use zc_contracts::interfaces::subagent_port::SubagentModelOverride;
use zc_contracts::model::index::{
    ModelId, ModelMessageContentBlock, ModelProviderId, ModelReasoningContentBlock, ModelToolCall,
    ModelUsage, ModelUsageSummary,
};
use zc_contracts::model::invocation_context::{ModelRequestAuth, ModelRequestDependencies};
use zc_contracts::model::model::Model;
use zc_contracts::plugins::index::PluginReferenceCatalog;
use zc_contracts::rewind::index::{
    CheckpointCreatedPayload, RewindScope, RewindStrategy, RewindTargetEvaluation,
};
use zc_contracts::tools::tool_search::{ToolSearchExecutionContext, ToolSearchMode};
use zc_contracts::tracing::tracer::TraceContext;
use zc_rt::{CancelReason, CancelToken, Deferred, Latch, RtError};
use zc_shared::execution_state::ExecutionState;
use zc_shared::mcp::McpServerConfig;
use zc_shared::model_selection::ModelSelection;
use zc_shared::request_security_edition::verification_policy::RequestVerificationReason;
use zc_shared::subagent_profile::AgentProfile;
use zc_shared::subagent_runtime_config::BuiltInModelSelectionOverrides;
use zc_shared::zcode_protocol::index::{
    ZCodeModelContextBudgetStrategy, ZCodeProviderAccountAccess,
};
use zc_shared::zcode_protocol_v4::workflow_row_meta::{
    BackgroundResultOriginMeta, BackgroundResultSource,
};

use crate::agent::message_history::{ModelInputMessage, RuntimeMessageEntry};
use crate::agent::session_history_hydrator::SessionHistoryHydrationResult;
use crate::compact::policy::AutoCompactPolicyConfig;
use crate::context::builder::{ContextBuildError, ContextBuilder};
use crate::context::types::{
    ContextBuildResult, OutputStylePromptConfig, PresentationSurface, WorkflowActorContext,
};
use crate::hooks::types::HookRunner;
use crate::hooks::workspace_hook_runtime_admission::WorkspaceHookRuntimeAdmissionPort;
use crate::permission::service::PermissionService;
use crate::runtime_task::registry::RuntimeTaskRegistry;
use crate::subagent::context_builder::SubagentContextBuilder;
use crate::subagent::definitions::{GetAgentDefinitions, LoadAgentDefinitions};
use crate::tool::bash_timeout_policy::BashTimeoutPolicy;
use crate::tool::executor::types::ToolExecutor;
use crate::tool::registry::ToolRegistry;
use crate::tool::scheduler::ToolScheduler;
use crate::tool::types::ToolExecutionResult;
use zc_contracts::hooks::workspace_hook_trust::WorkspaceHookBundleSnapshot;
use zc_contracts::interfaces::automation_port::AutomationPort;
use zc_contracts::interfaces::browser_control_port::BrowserControlPort;
use zc_contracts::interfaces::coordinator_response_port::CoordinatorResponsePort;
use zc_contracts::interfaces::dynamic_workflow_run_port::DynamicWorkflowRunPort;
use zc_contracts::interfaces::dynamic_workflow_snippet_port::DynamicWorkflowSnippetPort;
use zc_contracts::interfaces::execution_port::ExecutionPort;
use zc_contracts::interfaces::file_system_port::FileSystemPort;
use zc_contracts::interfaces::http_client_port::HttpClientPort;
use zc_contracts::interfaces::image_processor_port::ImageProcessorPort;
use zc_contracts::interfaces::mcp_port::McpPort;
use zc_contracts::interfaces::model_catalog_port::ModelCatalogPort;
use zc_contracts::interfaces::off_peak_port::OffPeakPort;
use zc_contracts::interfaces::pdf_document_port::PdfDocumentPort;
use zc_contracts::interfaces::permission_port::PermissionBrokerPort;
use zc_contracts::interfaces::session_mailbox_port::SessionMailboxPort;
use zc_contracts::interfaces::session_port::{SessionEventSink, SessionEventStorePort};
use zc_contracts::interfaces::session_store_port::SessionStorePort;
use zc_contracts::interfaces::subagent_port::SubagentPort;
use zc_contracts::interfaces::tool_artifact_store_port::ToolArtifactStorePort;
use zc_contracts::interfaces::topic_resource_port::TopicResourcePort;
use zc_contracts::interfaces::workflow_escalate_port::WorkflowEscalatePort;
use zc_contracts::interfaces::workflow_port::WorkflowPort;
use zc_contracts::interfaces::workflow_submit_port::WorkflowSubmitPort;
use zc_contracts::logging::logger::Logger;
use zc_contracts::model::index::{
    JsonSchema, ModelNetworkStatusEvent, ModelRequestAdmission, ModelStreamRecoveryStatus,
    ModelToolContract,
};
use zc_contracts::skills::index::SkillPort;
use zc_contracts::telemetry::agent_execution::{
    AgentExecutionTelemetryPort, AgentTelemetryCausation, AgentTelemetryCausationMode,
};
use zc_shared::model_selection::EffectiveModelSelectionResult;
use zc_shared::off_peak_execution::OffPeakLifecycleEvent;

// -----------------------------------------------
// Agent Runtime
// -----------------------------------------------

/// `AgentRuntimeConfig.toolSearch`.
#[derive(Debug, Clone, Default)]
pub struct AgentRuntimeConfigToolSearch {
    /// `mode`.
    pub mode: Option<ToolSearchMode>,
}

/// `AgentRuntimeConfig.clientMode` / `deliveryKind`:
/// `"desktop-continuous" | "web-remote-replayable"`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum RuntimeClientMode {
    /// `"desktop-continuous"`.
    #[serde(rename = "desktop-continuous")]
    DesktopContinuous,
    /// `"web-remote-replayable"`.
    #[serde(rename = "web-remote-replayable")]
    WebRemoteReplayable,
}

/// `AgentRuntimeConfig.modelStreaming`: `"off" | "on"`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum ModelStreamingMode {
    /// `"off"`.
    #[serde(rename = "off")]
    Off,
    /// `"on"`.
    #[serde(rename = "on")]
    On,
}

/// `AgentRuntimeConfig.streamingToolExecution`: `"off" | "readOnly"`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum StreamingToolExecutionMode {
    /// `"off"`.
    #[serde(rename = "off")]
    Off,
    /// `"readOnly"`.
    #[serde(rename = "readOnly")]
    ReadOnly,
}

/// `AgentRuntimeConfig.targetCompletionVerification`.
#[derive(Debug, Clone, Default)]
pub struct TargetCompletionVerificationConfig {
    /// `enabled`.
    pub enabled: Option<bool>,
}

/// `AgentRuntimeConfig.midConversationSystem.mode`: `"auto" | "force"`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum MidConversationSystemMode {
    /// `"auto"`.
    #[serde(rename = "auto")]
    Auto,
    /// `"force"`.
    #[serde(rename = "force")]
    Force,
}

/// `AgentRuntimeConfig.midConversationSystem`.
#[derive(Debug, Clone, Default)]
pub struct MidConversationSystemConfig {
    /// `mode`.
    pub mode: Option<MidConversationSystemMode>,
}

/// `AgentRuntimeConfig.subagents`.
#[derive(Debug, Clone, Default)]
pub struct AgentRuntimeSubagentsConfig {
    /// `enabled`.
    pub enabled: Option<bool>,
    /// The longest silence of a foreground subagent without any child event; defaults to the
    /// model stream's idle timeout.
    pub inactivity_timeout_ms: Option<u64>,
    /// `autoBackgroundMs`.
    pub auto_background_ms: Option<u64>,
    /// `backgroundBashMaxMs`.
    pub background_bash_max_ms: Option<u64>,
    /// `maxTurns`.
    pub max_turns: Option<u64>,
    /// `outputRootDir`.
    pub output_root_dir: Option<String>,
    /// `profiles`.
    pub profiles: Option<Vec<AgentProfile>>,
    /// `builtInModelSelectionOverrides` (`"general-purpose"` and `"Explore"`).
    pub built_in_model_selection_overrides: Option<BuiltInModelSelectionOverrides>,
}

/// `AgentRuntimeConfig.toolset`: `"main" | "explore"`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum RuntimeToolset {
    /// `"main"`.
    #[serde(rename = "main")]
    Main,
    /// `"explore"`.
    #[serde(rename = "explore")]
    Explore,
}

/// `AgentRuntimeConfig.toolConcurrency`.
#[derive(Debug, Clone, Default)]
pub struct ToolConcurrencyConfig {
    /// `maxConcurrency`.
    pub max_concurrency: Option<u64>,
}

/// `AgentRuntimeConfig.runtimeFeatures`.
#[derive(Debug, Clone, Default)]
pub struct RuntimeFeatures {
    /// Whether the node_repl tool (`js`) is registered. Bootstrap derives it from whether the
    /// official ZCode plugin is enabled; an ordinary plugin manifest cannot declare it.
    pub node_repl: Option<bool>,
    /// Whether node_repl may inject `agent.browsers`. The host must also provide a
    /// browserControlPort.
    pub browser_use: Option<bool>,
    /// Whether the CUA broker credentials are injected into the shared node_repl; it does not
    /// register a separate CUA MCP server.
    pub computer_use: Option<bool>,
    /// The docs asset directory of the official browser-use plugin. Bootstrap derives it from
    /// the plugin's `metadata.rootPath`; it is not part of the plugin manifest schema.
    pub browser_documentation_root: Option<String>,
}

/// `AgentRuntimeConfig.mcp`.
#[derive(Debug, Clone, Default)]
pub struct AgentRuntimeMcpConfig {
    /// `enabled`.
    pub enabled: Option<bool>,
    /// `servers`.
    pub servers: Option<JsRecord<McpServerConfig>>,
    /// Process-local provenance supplied by bootstrap after resolving bundled official
    /// plugins. Never derive this list from serialized MCP config.
    pub trusted_official_cua_server_names: Option<Vec<String>>,
}

/// `AgentRuntimeConfig.titleGeneration`.
#[derive(Debug, Clone, Default)]
pub struct TitleGenerationConfig {
    /// `enabled`.
    pub enabled: Option<bool>,
    /// `modelSelection`.
    pub model_selection: Option<ModelSelection>,
    /// `timeoutMs`.
    pub timeout_ms: Option<u64>,
}

/// `AgentRuntimeConfig.workflowActor`.
#[derive(Debug, Clone, Default)]
pub struct WorkflowActorConfig {
    /// `name`.
    pub name: Option<String>,
    /// `persona`.
    pub persona: Option<String>,
}

/// `AgentRuntimeConfig.subagentContext`.
#[derive(Debug, Clone)]
pub struct SubagentContextConfig {
    /// `agentPrompt`.
    pub agent_prompt: String,
    /// `userInstructions`.
    pub user_instructions: Option<ResolvedUserInstructions>,
}

/// The original hands `config.workflowActor` (`{ name?, persona? }`) to the builder's
/// `WorkflowActorContext` by structural typing; this is that hand-over.
impl From<WorkflowActorConfig> for WorkflowActorContext {
    fn from(config: WorkflowActorConfig) -> Self {
        WorkflowActorContext {
            name: config.name,
            persona: config.persona,
        }
    }
}

/// The context builder the runtime holds (`contextBuilder: ContextBuilder | null`). The
/// original's `SubagentContextBuilder extends ContextBuilder`, so one field holds either; the
/// runtime calls only `build`, `setEnvInfo` and `setToolRegistry` on it, which delegate here.
/// An enum keeps both of the screen's builder types unchanged; both are boxed (each is over
/// 500 bytes and they differ by about as much, clippy `large_enum_variant`).
#[derive(Debug, Clone)]
pub enum RuntimeContextBuilder {
    /// `createContextBuilder(..)`.
    Main(Box<ContextBuilder>),
    /// `createSubagentContextBuilder(..)`.
    Subagent(Box<SubagentContextBuilder>),
}

impl RuntimeContextBuilder {
    /// `build()`. The subagent builder cannot fail.
    pub fn build(&self) -> Result<ContextBuildResult, ContextBuildError> {
        match self {
            RuntimeContextBuilder::Main(builder) => builder.build(),
            RuntimeContextBuilder::Subagent(builder) => Ok(builder.build()),
        }
    }

    /// `setEnvInfo(envInfo)`.
    pub fn set_env_info(&mut self, env_info: EnvInfo) -> &mut Self {
        match self {
            RuntimeContextBuilder::Main(builder) => {
                builder.set_env_info(env_info);
            }
            RuntimeContextBuilder::Subagent(builder) => {
                builder.set_env_info(env_info);
            }
        }
        self
    }

    /// `setToolRegistry(registry)`: inherited unchanged by the subagent builder (a no-op).
    pub fn set_tool_registry(&mut self, registry: Arc<dyn ToolRegistry>) -> &mut Self {
        if let RuntimeContextBuilder::Main(builder) = self {
            builder.set_tool_registry(registry);
        }
        self
    }
}

impl From<ContextBuilder> for RuntimeContextBuilder {
    fn from(builder: ContextBuilder) -> Self {
        RuntimeContextBuilder::Main(Box::new(builder))
    }
}

impl From<SubagentContextBuilder> for RuntimeContextBuilder {
    fn from(builder: SubagentContextBuilder) -> Self {
        RuntimeContextBuilder::Subagent(Box::new(builder))
    }
}

/// The host's Bash background lifecycle port (R-T18-15), carried in the runtime's configuration;
/// its debug form names the type only.
#[derive(Clone)]
pub struct HostBashBackgroundLifecycle(
    pub  Arc<
        dyn crate::tool::handlers::bash_background_lifecycle::BashBackgroundLifecycleExecutionPort,
    >,
);

impl fmt::Debug for HostBashBackgroundLifecycle {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("HostBashBackgroundLifecycle")
    }
}

/// `AgentRuntimeConfig`.
#[derive(Debug, Clone, Default)]
pub struct AgentRuntimeConfig {
    /// `toolSearch`.
    pub tool_search: Option<AgentRuntimeConfigToolSearch>,
    /// Shared-host CUA request routing metadata; desktop is the safe default.
    pub client_mode: Option<RuntimeClientMode>,
    /// `deliveryKind`.
    pub delivery_kind: Option<RuntimeClientMode>,
    /// `remoteSessionId`.
    pub remote_session_id: Option<String>,
    /// `bashTimeoutPolicy`.
    pub bash_timeout_policy: Option<BashTimeoutPolicy>,
    /// `presentationSurface`.
    pub presentation_surface: Option<PresentationSurface>,
    /// Execution Host's output root, independent of the working repository.
    pub gen_ui_output_root: Option<String>,
    /// `mode`.
    pub mode: Option<CollaborationMode>,
    /// `planEnabled`.
    pub plan_enabled: Option<bool>,
    /// `modelStreaming`.
    pub model_streaming: Option<ModelStreamingMode>,
    /// `streamingToolExecution`.
    pub streaming_tool_execution: Option<StreamingToolExecutionMode>,
    /// Fixed when the session is created; the shared default model context budget strategy
    /// when absent.
    pub model_context_budget_strategy: Option<ZCodeModelContextBudgetStrategy>,
    /// `maxTurns`.
    pub max_turns: Option<u64>,
    /// `permissionTimeoutMs`.
    pub permission_timeout_ms: Option<u64>,
    /// `compact`.
    pub compact: Option<AutoCompactPolicyConfig>,
    /// `targetCompletionVerification`.
    pub target_completion_verification: Option<TargetCompletionVerificationConfig>,
    /// `midConversationSystem`.
    pub mid_conversation_system: Option<MidConversationSystemConfig>,
    /// `subagents`.
    pub subagents: Option<AgentRuntimeSubagentsConfig>,
    /// `toolAllowlist`.
    pub tool_allowlist: Option<Vec<String>>,
    /// `toolDisallowlist`.
    pub tool_disallowlist: Option<Vec<String>>,
    /// Defaults to main. Explore child runtimes use the explore toolset to opt into the
    /// read-only exploration tool allowlist; whether it includes direct Glob/Grep is decided by
    /// the embedded search branch. In main mode the allowlist only filters by direct
    /// intersection; the explore child runtime also fills in the default read-only allowlist.
    pub toolset: Option<RuntimeToolset>,
    /// `toolConcurrency`.
    pub tool_concurrency: Option<ToolConcurrencyConfig>,
    /// `runtimeFeatures`.
    pub runtime_features: Option<RuntimeFeatures>,
    /// `modelAnomalyGuard` (`Partial<ModelAnomalyGuardConfig>`).
    pub model_anomaly_guard: Option<ModelAnomalyGuardConfigPatch>,
    /// `mcp`.
    pub mcp: Option<AgentRuntimeMcpConfig>,
    /// The session's frozen plugin identity catalog. Bootstrap builds it from the plugin
    /// loader's result when the App is created; the runtime only reads it, to resolve
    /// `plugin://` references at turn start and intersect them with the live inventory.
    pub plugin_reference_catalog: Option<PluginReferenceCatalog>,
    /// `hooks`.
    pub hooks: Option<HooksRuntimeConfig>,
    /// `bashShellSelection`.
    pub bash_shell_selection: Option<ExecutionShellSelection>,
    /// `embeddedSearchBackend`.
    pub embedded_search_backend: Option<EmbeddedSearchBackend>,
    /// Fixed when the root session runtime is created; false only turns off Bash's bfs/ugrep
    /// prelude.
    pub native_search_enhancements_enabled: Option<bool>,
    /// Not a field of the original (ruling R-T18-7): the embedded-search switch a host states.
    /// `None` is the original's behaviour (the constant `ENABLE_EMBEDDED_SEARCH_BRANCH`
    /// decides, the original passes `embeddedSearchBranchEnabled: undefined`); `Some(false)`
    /// runs the branch off, so Glob and Grep are offered as dedicated tools.
    pub embedded_search_branch_enabled: Option<bool>,
    /// Not a field of the original (R-T18-15): the Bash background lifecycle of the host's
    /// execution port. The original asks the execution port itself
    /// (`supportsBashBackgroundLifecycle(executionPort)`, core/src/tool/handlers/bash.ts); a Rust
    /// trait object cannot be asked that, so a host whose port supports the lifecycle states it
    /// here, as it states `embedded_search_branch_enabled`. `None`: a background Bash call fails
    /// with "ExecutionPort does not support the Bash background lifecycle", as the original's
    /// does on a port without the method (lanes/t18/background_bash_probe.ts, row PLAIN).
    pub bash_background_lifecycle: Option<HostBashBackgroundLifecycle>,
    /// `memory`.
    pub memory: Option<MemoryRuntimeConfig>,
    /// History restore may run unbound; only a complete selection can create this turn's
    /// executing Model.
    pub model_selection: Option<ModelSelection>,
    /// `titleGeneration`.
    pub title_generation: Option<TitleGenerationConfig>,
    /// `parentSessionId`.
    pub parent_session_id: Option<SessionId>,
    /// `taskType`.
    pub task_type: Option<SessionTaskType>,
    /// The dynamic workflow gray-release gate (docs/dynamic-workflow/launch.md "Gray
    /// release"): the Host decides and sends it through the ZCode Protocol; the runtime only
    /// consumes it. **Absent means on** (in-process embedders rely on this polarity); the
    /// standalone CLI's TUI and headless pass true/false explicitly from --workflow-mode
    /// (default disabled, DWG-04); workflow_child inherits the parent's config. false turns
    /// off the ten workflow tools without changing how other tools register.
    pub dynamic_workflow_enabled: Option<bool>,
    /// The gray-release mode `onDemand` (docs/dynamic-workflow/launch.md "On demand:
    /// activation"): the ten workflow tools register only at the session's first `/workflow`
    /// (or the GUI's Resume / configure / direct start of a run of this session, or a cold
    /// resume whose record already has workflows). **Absent means register at once**, the same
    /// polarity as dynamicWorkflowEnabled; only the protocol server writes true when the
    /// Host's mode is onDemand. The activation state belongs to the runtime
    /// (dynamicWorkflowToolsActivated).
    pub dynamic_workflow_tools_on_demand: Option<bool>,
    /// Context Builder config: `systemPrompt`.
    pub system_prompt: Option<String>,
    /// The identity input of a dynamic workflow subagent: when present the context builder
    /// takes the "base + workflow subagent contract + persona overlay" path instead of
    /// replacing the whole `systemPrompt` with the persona. Mutually exclusive with
    /// `systemPrompt` (the builder throws).
    pub workflow_actor: Option<WorkflowActorConfig>,
    /// Selects the subagent-specific context builder for child runtimes. The builder still
    /// receives env/date/model data through the normal runtime context snapshot, but
    /// assembles provider-visible system sections with the subagent prompt shape instead of
    /// the main ContextBuilder stack.
    pub subagent_context: Option<SubagentContextConfig>,
    /// `language`.
    pub language: Option<String>,
    /// `outputStyle`.
    pub output_style: Option<OutputStylePromptConfig>,
    /// Default: "zcode-agent".
    pub agent_name: Option<String>,
    /// Required for context builder.
    pub working_directory: Option<String>,
    /// Additional directories of this run, shown in the environment prompt only; not used for
    /// config discovery or persistence.
    pub additional_directories: Option<Vec<String>>,
    /// The caller's form of the actual workspace path, used for session persistence and local
    /// identity recovery. Files and commands still use only the normalized workingDirectory.
    pub workspace_path: Option<String>,
    /// For persistence isolation only; files and commands still use workingDirectory.
    pub workspace_identity: Option<WorkspaceId>,
    /// Optional, will be auto-detected if not provided.
    pub env_info: Option<EnvInfo>,
    /// YYYY-MM-DD, resolved by adapter when omitted.
    pub current_date: Option<String>,
    /// P1: AGENTS.md.
    pub user_instructions: Option<UserInstructionsOptions>,
    /// P2: auto-detected if not provided.
    pub project_context: Option<ProjectContext>,
    /// `skillMetadataBudget`.
    pub skill_metadata_budget: Option<u64>,
}

/// `ResumeSessionOptions`.
#[derive(Clone, Default)]
pub struct ResumeSessionOptions {
    /// Aborts the cold-resume admission wait; never forges a Workspace Hook review decision.
    pub abort_signal: Option<CancelToken>,
    /// `traceContext`.
    pub trace_context: Option<TraceContext>,
    /// The call-level materialized result the cold-resume caller provides; it does not enter
    /// the lifecycle cache, and after a repair it is read again from the return value.
    pub persisted_messages:
        Option<Vec<zc_contracts::interfaces::session_store_port::MessageWithParts>>,
    /// The mode this invocation already resolved. An explicit --mode and the headless default
    /// yolo are call-level overrides and must win over the session's historical mode; an
    /// interactive resume that names none leaves it undefined so the historical mode applies.
    pub mode_override: Option<CollaborationMode>,
    /// The complete execution state (mode and Plan) the caller already computed; it overrides
    /// the historical mode and the persisted execution state. Passed when a child session
    /// resumes: its mode must be recomputed from the parent's current state, not taken from
    /// what the child persisted.
    pub execution_state_override: Option<ExecutionState>,
}

/// `MainTurnCacheHitAggregate`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MainTurnCacheHitAggregate {
    /// `requestCount`.
    pub request_count: u64,
    /// `totalInputTokens`.
    pub total_input_tokens: u64,
    /// `totalCacheReadTokens`.
    pub total_cache_read_tokens: u64,
    /// `totalCacheWriteTokens`.
    pub total_cache_write_tokens: u64,
}

/// `BackgroundTaskNotificationSealReason`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum BackgroundTaskNotificationSealReason {
    /// `"subagent_terminal"`.
    #[serde(rename = "subagent_terminal")]
    SubagentTerminal,
    /// `"subagent_cancelled"`.
    #[serde(rename = "subagent_cancelled")]
    SubagentCancelled,
}

/// `SealBackgroundTaskNotificationsInput`.
#[derive(Debug, Clone, PartialEq)]
pub struct SealBackgroundTaskNotificationsInput {
    /// `reason`.
    pub reason: BackgroundTaskNotificationSealReason,
    /// `traceContext`.
    pub trace_context: Option<TraceContext>,
}

/// `PendingModelChangeTimeline`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PendingModelChangeTimeline {
    /// `createdAt`.
    pub created_at: i64,
    /// `fromModel`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub from_model: Option<ModelSelection>,
    /// `fromModelLabel`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub from_model_label: Option<String>,
    /// `requestId`.
    pub request_id: String,
    /// `toModel`.
    pub to_model: ModelSelection,
    /// `toModelLabel`.
    pub to_model_label: String,
}

/// `EnqueueSubagentMessageInput`.
#[derive(Debug, Clone, PartialEq)]
pub struct EnqueueSubagentMessageInput {
    /// `responseId`.
    pub response_id: String,
    /// `agentId`.
    pub agent_id: String,
    /// `agentType`.
    pub agent_type: String,
    /// `childSessionId`.
    pub child_session_id: SessionId,
    /// `childToolCallId`.
    pub child_tool_call_id: String,
    /// `parentToolCallId`.
    pub parent_tool_call_id: Option<String>,
    /// `summary`.
    pub summary: String,
    /// `message`.
    pub message: String,
    /// `traceContext`.
    pub trace_context: TraceContext,
}

/// `MemoryRuntimeConfig`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct MemoryRuntimeConfig {
    /// `cliStorageRoot`.
    pub cli_storage_root: Option<String>,
    /// `enabled`.
    pub enabled: Option<bool>,
    /// Whether automatic Extraction is scheduled after a successful Main turn; absent counts
    /// as true.
    pub extraction_enabled: Option<bool>,
    /// `storageRoot`.
    pub storage_root: Option<String>,
    /// `use`.
    pub use_: Option<bool>,
    /// `workspaceIdentity`.
    pub workspace_identity: Option<String>,
}

/// `AgentRuntimeDeps.resolveEffectiveModelSelection`.
pub type ResolveEffectiveModelSelection =
    Arc<dyn Fn(&ModelSelection) -> EffectiveModelSelectionResult + Send + Sync>;

/// `AgentRuntimeDeps.onOffPeakLifecycleEvent`.
pub type OnOffPeakLifecycleEvent = Arc<dyn Fn(&OffPeakLifecycleEvent) + Send + Sync>;

/// `AgentRuntimeDeps`: what the runtime is constructed from (consumed by the constructor).
pub struct AgentRuntimeDeps {
    /// The read-only catalog entry; it must read memory synchronously and does no I/O while
    /// a request is collected.
    pub get_agent_definitions: Option<GetAgentDefinitions>,
    /// Read once by a new parent context; a child execution must not inherit this loader.
    pub load_agent_definitions: Option<LoadAgentDefinitions>,
    /// `agentTelemetry` (types only; telemetry has no behaviour in this port).
    pub agent_telemetry: Option<Arc<dyn AgentExecutionTelemetryPort>>,
    /// `agentTelemetryCausation`.
    pub agent_telemetry_causation: Option<AgentTelemetryCausation>,
    /// `agentTelemetryCausationMode`: `"child" | "linked_root"`.
    pub agent_telemetry_causation_mode: Option<AgentTelemetryCausationMode>,
    /// `appVersion`.
    pub app_version: Option<String>,
    /// `eventStore`.
    pub event_store: Arc<dyn SessionEventStorePort>,
    /// `sessionStore`.
    pub session_store: Option<Arc<dyn SessionStorePort>>,
    /// `sessionMailboxPort`.
    pub session_mailbox_port: Option<Arc<dyn SessionMailboxPort>>,
    /// `modelFactory`.
    pub model_factory: RuntimeModelFactory,
    /// Optional host capability: resolves the explicit intent of a future execution; never
    /// used to change a frozen Model.
    pub resolve_effective_model_selection: Option<ResolveEffectiveModelSelection>,
    /// `modelIoDir`.
    pub model_io_dir: Option<String>,
    /// `providerRuntimeHeadersPort`.
    pub provider_runtime_headers_port: Option<Arc<dyn ProviderRuntimeHeadersPort>>,
    /// `permissionService`.
    pub permission_service: Option<Arc<PermissionService>>,
    /// `permissionBroker`.
    pub permission_broker: Option<Arc<dyn PermissionBrokerPort>>,
    /// `toolScheduler`.
    pub tool_scheduler: Option<Arc<ToolScheduler>>,
    /// `toolRegistry`.
    pub tool_registry: Option<Arc<dyn ToolRegistry>>,
    /// `toolExecutor`.
    pub tool_executor: Option<Arc<dyn ToolExecutor>>,
    /// `hookRunner`.
    pub hook_runner: Option<Arc<dyn HookRunner>>,
    /// `workspaceHookAdmission`.
    pub workspace_hook_admission: Option<Arc<dyn WorkspaceHookRuntimeAdmissionPort>>,
    /// `workspaceHookSnapshot`.
    pub workspace_hook_snapshot: Option<WorkspaceHookBundleSnapshot>,
    /// `executionPort`.
    pub execution_port: Option<Arc<dyn ExecutionPort>>,
    /// The browser-use control port; passed through to
    /// `ToolExecutionContext.browserControlPort` for node_repl.
    pub browser_control_port: Option<Arc<dyn BrowserControlPort>>,
    /// `fileSystemPort`.
    pub file_system_port: Option<Arc<dyn FileSystemPort>>,
    /// `httpClientPort`.
    pub http_client_port: Option<Arc<dyn HttpClientPort>>,
    /// `imageProcessorPort`.
    pub image_processor_port: Option<Arc<dyn ImageProcessorPort>>,
    /// `pdfDocumentPort`.
    pub pdf_document_port: Option<Arc<dyn PdfDocumentPort>>,
    /// `skillPort`.
    pub skill_port: Option<Arc<dyn SkillPort>>,
    /// `mcpPort`.
    pub mcp_port: Option<Arc<dyn McpPort>>,
    /// `subagentPort`.
    pub subagent_port: Option<Arc<dyn SubagentPort>>,
    /// `coordinatorResponsePort`.
    pub coordinator_response_port: Option<Arc<dyn CoordinatorResponsePort>>,
    /// The port a workflow actor submits its final result through; when present it is the
    /// registration gate of the submit_result tool.
    pub workflow_submit_port: Option<Arc<dyn WorkflowSubmitPort>>,
    /// The typed `submit_result` of a mono subagent: when present, the registered tool
    /// declaration is `{ result: <this schema> }` instead of any JSON. It changes only the
    /// provider-visible declaration and the strict eligibility; the handler, permission and
    /// termination are those of workflowSubmitPort alone. Ignored without the port (the port
    /// is the registration gate).
    pub workflow_submit_schema: Option<JsonSchema>,
    /// The port a workflow actor escalates a blocking question through; when present it is
    /// the registration gate of the escalate tool, injected like workflowSubmitPort.
    pub workflow_escalate_port: Option<Arc<dyn WorkflowEscalatePort>>,
    /// The process-wide admission of model requests: when present, every model request
    /// attempt takes a ticket from it first, along the call context down to the adapter. A
    /// dwf actor runtime gets the driver's per-actor wrapper (gated), the main runtime the
    /// governor's observer (signals only); absent, there is no gate.
    pub model_request_admission: Option<Arc<dyn ModelRequestAdmission>>,
    /// `onOffPeakLifecycleEvent`.
    pub on_off_peak_lifecycle_event: Option<OnOffPeakLifecycleEvent>,
    /// `workflowPort`.
    pub workflow_port: Option<Arc<dyn WorkflowPort>>,
    /// The submit, observe and cancel port of workflow runs; when present CreateWorkflow
    /// really starts, absent it answers the placeholder diagnosis.
    pub dynamic_workflow_run_port: Option<Arc<dyn DynamicWorkflowRunPort>>,
    /// `dynamicWorkflowSnippetPort`.
    pub dynamic_workflow_snippet_port: Option<Arc<dyn DynamicWorkflowSnippetPort>>,
    /// The model catalog; absent, ListModels reports the capability missing and
    /// CreateWorkflow rejects `subagent_model`.
    pub model_catalog_port: Option<Arc<dyn ModelCatalogPort>>,
    /// `runtimeTaskRegistry`.
    pub runtime_task_registry: Option<Arc<dyn RuntimeTaskRegistry>>,
    /// `artifactStore`.
    pub artifact_store: Option<Arc<dyn ToolArtifactStorePort>>,
    /// `automationPort`.
    pub automation_port: Option<Arc<dyn AutomationPort>>,
    /// `offPeakPort`.
    pub off_peak_port: Option<Arc<dyn OffPeakPort>>,
    /// `topicResourcePort`.
    pub topic_resource_port: Option<Arc<dyn TopicResourcePort>>,
    /// `contextSourcePort`.
    pub context_source_port:
        Option<Arc<dyn zc_contracts::interfaces::context_source_port::ContextSourcePort>>,
    /// `eventSink`.
    pub event_sink: Option<Arc<dyn SessionEventSink>>,
    /// `logger`.
    pub logger: Option<Arc<dyn Logger>>,
    /// `traceContext`.
    pub trace_context: Option<TraceContext>,
    /// Optional; created from the config otherwise.
    pub context_builder: Option<RuntimeContextBuilder>,
    /// `now`: the current time (`Date`, as epoch milliseconds).
    pub now: Option<Arc<dyn Fn() -> i64 + Send + Sync>>,
    /// `isRemoteWorkspace`.
    pub is_remote_workspace: Option<Arc<dyn Fn() -> bool + Send + Sync>>,
    /// `memoryRoot`.
    pub memory_root: Option<String>,
}

/// `RuntimeModelFactoryInput`.
#[derive(Clone)]
pub struct RuntimeModelFactoryInput {
    /// `selection`.
    pub selection: ModelSelection,
    /// Bound only to the Model created by this call; never enters the public ModelRequest or
    /// session persistence.
    pub request_dependencies: Option<ModelRequestDependencies>,
}

/// `RuntimeModelFactory`: creates the Model of a selection; the original's factory may throw.
pub type RuntimeModelFactory =
    Arc<dyn Fn(RuntimeModelFactoryInput) -> Result<Arc<dyn Model>, RuntimeError> + Send + Sync>;

/// The input of [`ProviderRuntimeHeadersPort::should_refresh_before_model_request`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProviderRuntimeHeadersShouldRefreshInput {
    /// `providerId`.
    pub provider_id: String,
    /// `modelId`.
    pub model_id: String,
}

/// The input of [`ProviderRuntimeHeadersPort::refresh_before_model_request`].
#[derive(Clone)]
pub struct ProviderRuntimeHeadersRefreshInput {
    /// `accountAccess`.
    pub account_access: Option<ZCodeProviderAccountAccess>,
    /// `expectedAccountScope`.
    pub expected_account_scope: Option<String>,
    /// `rejectedProjectTokenFingerprint`.
    pub rejected_project_token_fingerprint: Option<String>,
    /// `abortSignal`.
    pub abort_signal: Option<CancelToken>,
    /// `modelId`.
    pub model_id: String,
    /// `providerId`.
    pub provider_id: String,
    /// `reason`.
    pub reason: RequestVerificationReason,
    /// `sessionId`.
    pub session_id: SessionId,
    /// `traceContext`.
    pub trace_context: TraceContext,
    /// `turnId`.
    pub turn_id: Option<TurnId>,
}

/// The result of [`ProviderRuntimeHeadersPort::refresh_before_model_request`].
#[derive(Clone)]
pub struct ProviderRuntimeHeadersRefreshResult {
    /// `headersApplied`.
    pub headers_applied: bool,
    /// `requestAuth`.
    pub request_auth: Option<ModelRequestAuth>,
}

/// The provider runtime headers port facing protocol clients.
///
/// The input's sessionId must route to a session the client holds. A child runtime's ledger
/// identity cannot be used for client requests directly, or the client cannot find the session
/// to answer and the first model request waits forever. A child runtime derives its port with
/// deriveChildClientPorts, which routes the request to the client session bound to the
/// parent's port.
pub trait ProviderRuntimeHeadersPort: Send + Sync {
    /// `shouldRefreshBeforeModelRequest?`: `None` when the port does not have the method.
    fn should_refresh_before_model_request(
        &self,
        _input: &ProviderRuntimeHeadersShouldRefreshInput,
    ) -> Option<bool> {
        None
    }
    /// `refreshBeforeModelRequest`.
    fn refresh_before_model_request(
        &self,
        input: ProviderRuntimeHeadersRefreshInput,
    ) -> Result<ProviderRuntimeHeadersRefreshResult, RuntimeError>;
}

/// `TurnResult`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TurnResult {
    /// `response`.
    pub response: String,
    /// `turnId`.
    pub turn_id: TurnId,
    /// `traceId`.
    pub trace_id: TraceId,
    /// `usage`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub usage: Option<ModelUsageSummary>,
    /// `events`.
    pub events: Vec<SessionEvent>,
    /// `projection`.
    pub projection: SessionProjection,
}

/// `ModelExecutionContext.offPeak`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ModelExecutionOffPeak {
    /// `executionId`.
    pub execution_id: String,
    /// `ticketId`.
    pub ticket_id: String,
    /// `providerErrorCode`.
    pub provider_error_code: String,
}

/// `ModelExecutionContext.memoryExtraction`: `"skip"`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ModelExecutionMemoryExtraction {
    /// `"skip"`.
    Skip,
}

/// `ModelExecutionContext.selectionScope`: `"execution"`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ModelExecutionSelectionScope {
    /// `"execution"`.
    #[default]
    Execution,
}

/// `ModelExecutionContext.subagents.foregroundModel`: `"submission"`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ModelExecutionSubagentForegroundModel {
    /// `"submission"`.
    Submission,
}

/// `ModelExecutionContext.subagents.background`: `"deny" | "allow"`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ModelExecutionSubagentBackground {
    /// `"deny"`.
    Deny,
    /// `"allow"`.
    Allow,
}

/// `ModelExecutionContext.subagents`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ModelExecutionSubagents {
    /// `foregroundModel`.
    pub foreground_model: ModelExecutionSubagentForegroundModel,
    /// `background`.
    pub background: ModelExecutionSubagentBackground,
}

/// One rule of `ModelExecutionContext.selectionFallback.rules`.
#[derive(Debug, Clone, PartialEq)]
pub struct ModelExecutionSelectionFallbackRule {
    /// `reason`.
    pub reason: TurnExecutionModelFallbackReason,
    /// `providerErrorCode`.
    pub provider_error_code: Option<String>,
}

/// `ModelExecutionContext.selectionFallback`.
#[derive(Debug, Clone, PartialEq)]
pub struct ModelExecutionSelectionFallback {
    /// `providerId`.
    pub provider_id: String,
    /// `rules`.
    pub rules: Vec<ModelExecutionSelectionFallbackRule>,
    /// `target`.
    pub target: Option<ModelSelection>,
}

/// The execution-time constraints of a standard Submission Selection. It carries no static
/// Provider/Model facts and never becomes a second source of the Session Selection.
#[derive(Debug, Clone, Default)]
pub struct ModelExecutionContext {
    /// `offPeak`.
    pub off_peak: Option<ModelExecutionOffPeak>,
    /// Skips automatic Project Memory Extraction for this Turn only; does not change the
    /// session's Memory config.
    pub memory_extraction: Option<ModelExecutionMemoryExtraction>,
    /// `selectionScope?` (R-T10-2: optional as in the original).
    pub selection_scope: Option<ModelExecutionSelectionScope>,
    /// The Session candidate fixed before a highspeed input is admitted; passed in memory with
    /// this one command only.
    pub highspeed_fallback_selection: Option<ModelSelection>,
    /// `requestDependencies`.
    pub request_dependencies: Option<ModelRequestDependencies>,
    /// `subagents`.
    pub subagents: Option<ModelExecutionSubagents>,
    /// When this execution's Selection fails, the same Turn falls back to the original model
    /// and finishes (keeping committed history, replacing the model of later requests only)
    /// instead of failing the whole turn. The initiator must declare the trigger:
    /// `providerId` matches only the provider of this turn's execution Selection, `rules`
    /// match in declared order and the first hit decides the fallback reason, an absent
    /// `providerErrorCode` means any failure of that provider. core never hard-codes provider
    /// ids, model names or error texts. The fallback target is `target` first (the
    /// initiator's submitted selection, the session's original model), then the resident
    /// Session Selection copied before this turn's admission; when neither resolves there is
    /// nowhere to fall back and the turn fails with the real error.
    pub selection_fallback: Option<ModelExecutionSelectionFallback>,
}

/// `ExecuteTurnOptionsBase.browserAmbientContext`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BrowserAmbientContext {
    /// `tabCount`.
    pub tab_count: u64,
    /// `currentUrl`.
    pub current_url: Option<String>,
}

/// `ExecuteTurnOptionsBase`.
#[derive(Clone, Default)]
pub struct ExecuteTurnOptionsBase {
    /// Ownership of an in-memory background command; never enters the canonical intent or the
    /// persisted model defaults.
    pub off_peak_execution_id: Option<String>,
    /// `executionSelection`.
    pub execution_selection: Option<ModelSelection>,
    /// `abortSignal`.
    pub abort_signal: Option<CancelToken>,
    /// `browserAmbientContext`.
    pub browser_ambient_context: Option<BrowserAmbientContext>,
    /// `continueActiveTargetAfterTurn`.
    pub continue_active_target_after_turn: Option<bool>,
    /// `displayInput`.
    pub display_input: Option<String>,
    /// From this index on, `input` is engine text the caller appended (a dwf ask epilogue or
    /// nudge). It only enters TurnStarted and the user message metadata so the GUI can fold
    /// it; the model history and the persisted text part keep the full text (the transcript
    /// copy of amend-resume needs it whole).
    pub epilogue_start: Option<u64>,
    /// `inputId`.
    pub input_id: Option<String>,
    /// `intent`.
    pub intent: Option<TurnInputIntentMetadata>,
    /// `sharedContextRefs` (`TurnInputIntentMetadata["sharedContextRefs"]`).
    pub shared_context_refs: Option<Vec<SharedContextRef>>,
    /// `queryId`.
    pub query_id: Option<QueryId>,
    /// `inputSource`.
    pub input_source: Option<SyntheticUserMessageSource>,
    /// `inputPresentation`.
    pub input_presentation: Option<RuntimeInputPresentation>,
    /// `inputVisibility`.
    pub input_visibility: Option<MessageVisibility>,
    /// `originMeta`.
    pub origin_meta: Option<BackgroundResultOriginMeta>,
    /// Only freezes the causal source of a whole background notification batch; never shown.
    pub background_source: Option<BackgroundResultSource>,
    /// Computed by the runtime command drain: this turn consumed a subagent background result.
    pub background_subagent_result_consumed: Option<bool>,
    /// Computed by the runtime command drain: this turn consumed a notification of a
    /// dynamic-workflow run (completion / question).
    pub workflow_result_consumed: Option<bool>,
    /// `recordedInputMessageId`.
    pub recorded_input_message_id: Option<MessageId>,
    /// `skipInputRecord`.
    pub skip_input_record: Option<bool>,
    /// `skipUserPromptSubmitHooks`.
    pub skip_user_prompt_submit_hooks: Option<bool>,
    /// `targetId`.
    pub target_id: Option<String>,
    /// Tools hidden from the provider for this turn only; does not change the session
    /// runtime's persistent tool surface.
    pub tool_disallowlist: Option<Vec<String>>,
    /// `traceContext`.
    pub trace_context: Option<TraceContext>,
    /// The current Submission's Selection, used for this execution only, which may bind
    /// per-request dependencies.
    pub model_execution: Option<ModelExecutionContext>,
}

/// `ExecuteTurnOptions = ExecuteTurnOptionsBase & TurnBackgroundAttribution`: the
/// attribution union (an automation, an off-peak task, or neither) is its three optional
/// fields.
#[derive(Clone, Default)]
pub struct ExecuteTurnOptions {
    /// The `ExecuteTurnOptionsBase` part.
    pub base: ExecuteTurnOptionsBase,
    /// `automationId` (never together with `offPeakTaskId`).
    pub automation_id: Option<String>,
    /// `offPeakTaskId`.
    pub off_peak_task_id: Option<String>,
    /// `offPeakRunType` (only with `offPeakTaskId`).
    pub off_peak_run_type: Option<OffPeakRunType>,
}

impl Deref for ExecuteTurnOptions {
    type Target = ExecuteTurnOptionsBase;
    fn deref(&self) -> &ExecuteTurnOptionsBase {
        &self.base
    }
}

impl DerefMut for ExecuteTurnOptions {
    fn deref_mut(&mut self) -> &mut ExecuteTurnOptionsBase {
        &mut self.base
    }
}

/// `PromptAdmissionOptions.commandKind`: `"sendText" | "sendGoalCommand" | "compact"`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PromptAdmissionCommandKind {
    /// `"sendText"`.
    SendText,
    /// `"sendGoalCommand"`.
    SendGoalCommand,
    /// `"compact"`.
    Compact,
}

/// `PromptAdmissionOptions.delivery`: `"auto" | "start_turn" | "steer_active_turn"`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PromptAdmissionDelivery {
    /// `"auto"`.
    Auto,
    /// `"start_turn"`.
    StartTurn,
    /// `"steer_active_turn"`.
    SteerActiveTurn,
}

/// `PromptAdmissionOptions.queueDelivery`: `"guide" | "queue"`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PromptAdmissionQueueDelivery {
    /// `"guide"`.
    Guide,
    /// `"queue"`.
    Queue,
}

/// The call parameters of Core prompt admission. Bootstrap provides only the input facts and
/// the desired delivery semantics; the AgentRuntime that holds the session state chooses
/// start or queue atomically.
#[derive(Clone, Default)]
pub struct PromptAdmissionOptions {
    /// The `ExecuteTurnOptions` part.
    pub base: ExecuteTurnOptions,
    /// `commandKind`.
    pub command_kind: Option<PromptAdmissionCommandKind>,
    /// `delivery`.
    pub delivery: Option<PromptAdmissionDelivery>,
    /// `expectedTurnId`.
    pub expected_turn_id: Option<TurnId>,
    /// The product queue semantics while busy; with attachments or when steering is not
    /// possible Core falls back to queue.
    pub queue_delivery: Option<PromptAdmissionQueueDelivery>,
    /// Forces the FIFO; used to carry a temporary run model that can only be installed in a
    /// future, separate turn.
    pub require_queue: Option<bool>,
    /// Internal calls such as queue promotion require admission to be idle, else it rejects at
    /// once.
    pub require_idle: Option<bool>,
}

impl Deref for PromptAdmissionOptions {
    type Target = ExecuteTurnOptions;
    fn deref(&self) -> &ExecuteTurnOptions {
        &self.base
    }
}

impl DerefMut for PromptAdmissionOptions {
    fn deref_mut(&mut self) -> &mut ExecuteTurnOptions {
        &mut self.base
    }
}

/// `PromptAdmissionReceipt`: a started turn with its completion, or the steer result.
pub enum PromptAdmissionReceipt {
    /// `{ kind: "started", completion, turnId }`.
    Started {
        /// `completion`.
        completion: Deferred<Result<TurnResult, RuntimeError>>,
        /// `turnId`.
        turn_id: TurnId,
    },
    /// A `TurnSteerResult`.
    Steer(TurnSteerResult),
}

/// `ActiveTargetLoopTrigger`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ActiveTargetLoopTrigger {
    /// `"manual"`.
    Manual,
    /// `"user-prompt"`.
    UserPrompt,
    /// `"task-notification"`.
    TaskNotification,
}

/// `ContinueActiveTargetLoopOptions`.
#[derive(Clone)]
pub struct ContinueActiveTargetLoopOptions {
    /// `abortSignal`.
    pub abort_signal: Option<CancelToken>,
    /// `inputId`.
    pub input_id: Option<String>,
    /// `intent`.
    pub intent: Option<TurnInputIntentMetadata>,
    /// `traceContext`.
    pub trace_context: Option<TraceContext>,
    /// `trigger`.
    pub trigger: ActiveTargetLoopTrigger,
    /// `verifyBeforeFirstContinue`.
    pub verify_before_first_continue: Option<bool>,
}

/// `ActiveForegroundExecutionState`.
pub struct ActiveForegroundExecutionState {
    /// `controller` (an `AbortController`).
    pub controller: CancelToken,
    /// `disposeParentAbort`.
    pub dispose_parent_abort: Box<dyn FnMut() + Send>,
    /// `foregroundExecutionId`.
    pub foreground_execution_id: String,
    /// `preserveQueueAutoDrainOnCancel`.
    pub preserve_queue_auto_drain_on_cancel: bool,
}

/// `StopActiveForegroundExecutionOptions`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct StopActiveForegroundExecutionOptions {
    /// `expectedForegroundExecutionId`.
    pub expected_foreground_execution_id: Option<String>,
    /// `preserveQueueAutoDrainOnCancel`.
    pub preserve_queue_auto_drain_on_cancel: Option<bool>,
    /// `reason`.
    pub reason: Option<String>,
}

/// `StopActiveForegroundExecutionResult`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind")]
pub enum StopActiveForegroundExecutionResult {
    /// `{ kind: "stopped"; foregroundExecutionId }`.
    #[serde(rename = "stopped", rename_all = "camelCase")]
    Stopped {
        /// `foregroundExecutionId`.
        foreground_execution_id: String,
    },
    /// `{ kind: "idle" }`.
    #[serde(rename = "idle")]
    Idle,
    /// `{ kind: "mismatch"; activeForegroundExecutionId }`.
    #[serde(rename = "mismatch", rename_all = "camelCase")]
    Mismatch {
        /// `activeForegroundExecutionId`.
        active_foreground_execution_id: String,
    },
}

/// `ForegroundPromotionLeaseMode`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum ForegroundPromotionLeaseMode {
    /// `"after-current"`.
    #[serde(rename = "after-current")]
    AfterCurrent,
    /// `"idle-only"`.
    #[serde(rename = "idle-only")]
    IdleOnly,
}

/// `ForegroundPromotionLeaseState`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ForegroundPromotionLeaseState {
    /// `leaseId`.
    pub lease_id: String,
    /// `promotedInputId`.
    pub promoted_input_id: String,
}

/// `AcquireForegroundPromotionLeaseResult`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind")]
pub enum AcquireForegroundPromotionLeaseResult {
    /// `{ kind: "acquired"; leaseId }`.
    #[serde(rename = "acquired", rename_all = "camelCase")]
    Acquired {
        /// `leaseId`.
        lease_id: String,
    },
    /// `{ kind: "busy" }`.
    #[serde(rename = "busy")]
    Busy,
    /// `{ kind: "conflict"; leaseId }`.
    #[serde(rename = "conflict", rename_all = "camelCase")]
    Conflict {
        /// `leaseId`.
        lease_id: String,
    },
}

/// `ActiveTurnInfo`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ActiveTurnInfo {
    /// `kind`.
    pub kind: ActiveTurnKind,
    /// This turn's inputId (the same value as TurnStarted.inputId); a workflow run takes its
    /// launch anchor from here.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub input_id: Option<String>,
    /// `queueLength`.
    pub queue_length: usize,
    /// `steerable`.
    pub steerable: bool,
    /// `turnId`.
    pub turn_id: TurnId,
}

/// `WorkspaceRewindRestoredFile.action` / `WorkspaceFileRewindAction`:
/// `"restore" | "delete"`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum WorkspaceFileRewindAction {
    /// `"restore"`.
    #[serde(rename = "restore")]
    Restore,
    /// `"delete"`.
    #[serde(rename = "delete")]
    Delete,
}

/// `WorkspaceRewindRestoredFile`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkspaceRewindRestoredFile {
    /// `action` (`"delete" | "restore"`).
    pub action: WorkspaceFileRewindAction,
    /// `bytesWritten`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bytes_written: Option<u64>,
    /// `path`.
    pub path: String,
}

/// `WorkspaceRewindResult`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkspaceRewindResult {
    /// `checkpoint`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub checkpoint: Option<CheckpointCreatedPayload>,
    /// `evaluation`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub evaluation: Option<RewindTargetEvaluation>,
    /// `restoredFiles`.
    pub restored_files: Vec<WorkspaceRewindRestoredFile>,
    /// `response`.
    pub response: String,
    /// `rewindId`.
    pub rewind_id: String,
    /// `strategy`.
    pub strategy: RewindStrategy,
}

/// `WorkspaceFileRewindUnsafeReason`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum WorkspaceFileRewindUnsafeReason {
    /// `"checkpoint_missing"`.
    #[serde(rename = "checkpoint_missing")]
    CheckpointMissing,
    /// `"checkpoint_unreadable"`.
    #[serde(rename = "checkpoint_unreadable")]
    CheckpointUnreadable,
    /// `"external_modified"`.
    #[serde(rename = "external_modified")]
    ExternalModified,
    /// `"file_read_failed"`.
    #[serde(rename = "file_read_failed")]
    FileReadFailed,
    /// `"unsupported_checkpoint"`.
    #[serde(rename = "unsupported_checkpoint")]
    UnsupportedCheckpoint,
}

/// `WorkspaceFileRewindSafeFile`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkspaceFileRewindSafeFile {
    /// `action`.
    pub action: WorkspaceFileRewindAction,
    /// `operationCount`.
    pub operation_count: u64,
    /// `path`.
    pub path: String,
    /// `toolNames`.
    pub tool_names: Vec<String>,
}

/// `WorkspaceFileRewindUnsafeFile`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkspaceFileRewindUnsafeFile {
    /// `currentHash`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub current_hash: Option<String>,
    /// `expectedHash`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub expected_hash: Option<String>,
    /// `message`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub message: Option<String>,
    /// `operationCount`.
    pub operation_count: u64,
    /// `path`.
    pub path: String,
    /// `reason`.
    pub reason: WorkspaceFileRewindUnsafeReason,
    /// `toolNames`.
    pub tool_names: Vec<String>,
}

/// `WorkspaceFileRewindIgnoredFile.reason`: `"bash_ignored"`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum WorkspaceFileRewindIgnoredReason {
    /// `"bash_ignored"`.
    #[serde(rename = "bash_ignored")]
    BashIgnored,
}

/// `WorkspaceFileRewindIgnoredFile`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkspaceFileRewindIgnoredFile {
    /// `operationCount`.
    pub operation_count: u64,
    /// `path`.
    pub path: String,
    /// `reason`.
    pub reason: WorkspaceFileRewindIgnoredReason,
    /// `toolNames`.
    pub tool_names: Vec<String>,
}

/// `WorkspaceFileRewindPreview`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkspaceFileRewindPreview {
    /// `canApply`.
    pub can_apply: bool,
    /// `ignoredFiles`.
    pub ignored_files: Vec<WorkspaceFileRewindIgnoredFile>,
    /// `safeFiles`.
    pub safe_files: Vec<WorkspaceFileRewindSafeFile>,
    /// `unsafeFiles`.
    pub unsafe_files: Vec<WorkspaceFileRewindUnsafeFile>,
}

/// `WorkspaceFileRewindApplyResult`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkspaceFileRewindApplyResult {
    /// `applied`.
    pub applied: bool,
    /// `preview`.
    pub preview: WorkspaceFileRewindPreview,
    /// `response`.
    pub response: String,
}

/// `ConversationRewindResult`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ConversationRewindResult {
    /// `branchGeneration`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub branch_generation: Option<u64>,
    /// `evaluation`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub evaluation: Option<RewindTargetEvaluation>,
    /// `keptMessageCount`.
    pub kept_message_count: u64,
    /// `response`.
    pub response: String,
    /// `rewindId`.
    pub rewind_id: String,
    /// `strategy`.
    pub strategy: RewindStrategy,
    /// `targetMessageId`.
    pub target_message_id: MessageId,
}

/// `WorkspaceForkResult`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkspaceForkResult {
    /// `checkpoint`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub checkpoint: Option<CheckpointCreatedPayload>,
    /// `copiedMessageCount`.
    pub copied_message_count: u64,
    /// `forkedSessionId`.
    pub forked_session_id: SessionId,
    /// `parentSessionId`.
    pub parent_session_id: SessionId,
    /// `targetMessageId`.
    pub target_message_id: MessageId,
    /// `targetCheckpointId`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub target_checkpoint_id: Option<String>,
    /// `restoredFiles`.
    pub restored_files: Vec<WorkspaceRewindRestoredFile>,
    /// `response`.
    pub response: String,
}

/// The raw transcript segment of the target product turn that the V4 resolver fixed.
pub type StableConversationForkTarget = StableForkTargetMetadata;

/// An explicit none or the complete goal/verifier snapshot at the fork point; undefined is
/// not new data.
pub type StableConversationForkGoalBoundary = StableForkGoalBoundaryMetadata;

/// `StableConversationForkChildMetadata`.
pub type StableConversationForkChildMetadata = ForkChildSessionMetadata;

/// `StableConversationForkOptions`.
#[derive(Debug, Clone)]
pub struct StableConversationForkOptions {
    /// `forkedSessionId`.
    pub forked_session_id: Option<SessionId>,
    /// `modelSelection`.
    pub model_selection: Option<ModelSelection>,
    /// `goalBoundary`.
    pub goal_boundary: StableConversationForkGoalBoundary,
    /// `sourceCommandId`.
    pub source_command_id: String,
    /// `revisionAtDecision`.
    pub revision_at_decision: Option<u64>,
    /// `target`.
    pub target: StableConversationForkTarget,
    /// `traceContext`.
    pub trace_context: Option<TraceContext>,
}

/// Creates a hidden side-screen child from the parent session's stable persisted boundary;
/// copies no goal, queue or blocking run state.
#[derive(Debug, Clone)]
pub struct SelectionSideChatCreateOptions {
    /// `modelSelection`.
    pub model_selection: Option<ModelSelection>,
    /// `sourceCommandId`.
    pub source_command_id: String,
    /// `revisionAtDecision`.
    pub revision_at_decision: Option<u64>,
    /// `traceContext`.
    pub trace_context: Option<TraceContext>,
}

/// `ConversationBeforeInputForkOptions`.
#[derive(Debug, Clone)]
pub struct ConversationBeforeInputForkOptions {
    /// `modelSelection`.
    pub model_selection: Option<ModelSelection>,
    /// `forkedSessionId`.
    pub forked_session_id: Option<SessionId>,
    /// `goalBoundary`.
    pub goal_boundary: StableConversationForkGoalBoundary,
    /// `sourceCommandId`.
    pub source_command_id: String,
    /// `targetMessageId`.
    pub target_message_id: MessageId,
    /// `targetProductTurnId`.
    pub target_product_turn_id: String,
    /// `targetTranscriptTurnId`.
    pub target_transcript_turn_id: String,
    /// `initialInput` (`ForkCommitBundle["initialInput"]`).
    pub initial_input: Option<ForkInitialInput>,
    /// `commandFact` (`ForkCommitBundle["commandFact"]`).
    pub command_fact: ForkCommandFact,
    /// `traceContext`.
    pub trace_context: Option<TraceContext>,
}

/// `WorkspaceCheckpointSummary`.
#[derive(Debug, Clone, PartialEq)]
pub struct WorkspaceCheckpointSummary {
    /// `checkpointId`.
    pub checkpoint_id: String,
    /// `compactBoundaryId`.
    pub compact_boundary_id: Option<String>,
    /// `coveredByCompact`.
    pub covered_by_compact: Option<bool>,
    /// `createdAt` (a `Date`, as milliseconds).
    pub created_at: i64,
    /// `diffRef`.
    pub diff_ref: Option<String>,
    /// `fileCount`.
    pub file_count: Option<u64>,
    /// `messageId`.
    pub message_id: MessageId,
    /// `targetMessageId`.
    pub target_message_id: Option<MessageId>,
    /// `toolMessageId`.
    pub tool_message_id: Option<MessageId>,
    /// `preview`.
    pub preview: Option<String>,
    /// `scope`.
    pub scope: RewindScope,
    /// `snapshotRef`.
    pub snapshot_ref: String,
}

/// `RuntimeTurnFileChangeEntry`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RuntimeTurnFileChangeEntry {
    /// `afterContent`.
    pub after_content: Option<String>,
    /// `beforeContent` (`string | null`).
    pub before_content: Option<String>,
    /// `fallbackAdditions`.
    pub fallback_additions: u64,
    /// `fallbackDeletions`.
    pub fallback_deletions: u64,
    /// `path`.
    pub path: String,
    /// `toolNames` (a `Set`, in insertion order).
    pub tool_names: Vec<String>,
    /// `writeCount`.
    pub write_count: u64,
}

/// `RuntimeTurnFileChangeMap`: a `Map<string, RuntimeTurnFileChangeEntry>` in insertion order.
pub type RuntimeTurnFileChangeMap = Vec<(String, RuntimeTurnFileChangeEntry)>;

/// `CompactTimelineContext`.
#[derive(Debug, Clone, PartialEq)]
pub struct CompactTimelineContext {
    /// `operationId`.
    pub operation_id: String,
    /// `messageId`.
    pub message_id: MessageId,
    /// `partId`.
    pub part_id: PartId,
    /// `trigger`.
    pub trigger: CompactTrigger,
    /// `phase`.
    pub phase: CompactPhase,
    /// `compactReason`.
    pub compact_reason: CompactReason,
    /// `sourceCommandId`.
    pub source_command_id: Option<String>,
    /// `startedAt`.
    pub started_at: i64,
    /// `preCompactTokenCount`.
    pub pre_compact_token_count: Option<u64>,
}

/// `PermissionDecisionResult`.
#[derive(Debug, Clone, PartialEq)]
pub struct PermissionDecisionResult {
    /// `allowed`.
    pub allowed: bool,
    /// `reason`.
    pub reason: Option<String>,
    /// `modifiedInput`.
    pub modified_input: Option<Value>,
    /// `permissionUpdates`.
    pub permission_updates: Option<Vec<PermissionUpdate>>,
}

/// `ExecuteToolsOptions.onBatchStart`.
pub type ExecuteToolsBatchStart = Arc<dyn Fn(&[String]) -> Result<(), RuntimeError> + Send + Sync>;

/// `ExecuteToolsOptions`.
#[derive(Clone, Default)]
pub struct ExecuteToolsOptions {
    /// `toolSearch`.
    pub tool_search: Option<ToolSearchExecutionContext>,
    /// `automationTurn`.
    pub automation_turn: Option<bool>,
    /// `offPeakTurn`.
    pub off_peak_turn: Option<bool>,
    /// `signal`.
    pub signal: Option<CancelToken>,
    /// `traceContext`.
    pub trace_context: Option<TraceContext>,
    /// Passed only to an Agent child the current turn waits for synchronously.
    pub subagent_model_override: Option<SubagentModelOverride>,
    /// `model`.
    pub model: Option<Arc<dyn Model>>,
    /// `onBatchStart`.
    pub on_batch_start: Option<ExecuteToolsBatchStart>,
}

/// `ExecuteToolsResult`.
#[derive(Debug, Clone)]
pub struct ExecuteToolsResult {
    /// `results`.
    pub results: Vec<ToolExecutionResult>,
    /// `events`.
    pub events: Vec<SessionEvent>,
}

/// `ActiveTurnKind`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ActiveTurnKind {
    /// `"regular"`.
    Regular,
    /// `"compact"`.
    Compact,
    /// `"rewind"`.
    Rewind,
}

/// `INLINE_TEXT_ATTACHMENT_MAX_BYTES` (64 KiB).
pub const INLINE_TEXT_ATTACHMENT_MAX_BYTES: u64 = 64 * 1024;

/// `INLINE_MEDIA_ATTACHMENT_MAX_BYTES` (20 MiB).
pub const INLINE_MEDIA_ATTACHMENT_MAX_BYTES: u64 = 20 * 1024 * 1024;

/// `MAX_IMAGE_ATTACHMENT_DIMENSION`.
pub const MAX_IMAGE_ATTACHMENT_DIMENSION: u32 = 2000;

/// `ResolvedTurnAttachment`.
#[derive(Debug, Clone, PartialEq)]
pub struct ResolvedTurnAttachment {
    /// `contentBlock`.
    pub content_block: ModelMessageContentBlock,
    /// `filename`.
    pub filename: Option<String>,
    /// `metadata`.
    pub metadata: AttachmentStorageMetadata,
    /// `mime`.
    pub mime: String,
    /// `source`.
    pub source: Option<FilePartSource>,
    /// `url`.
    pub url: String,
}

/// `PreparedImageData`.
#[derive(Debug, Clone, PartialEq)]
pub struct PreparedImageData {
    /// `dataUrl`.
    pub data_url: String,
    /// `mediaType`.
    pub media_type: String,
    /// `metadata` (`AttachmentStorageMetadata["image"]`).
    pub metadata: Option<AttachmentImageMetadata>,
}

/// `ActiveTurnSteeringState.pendingGoalStateChangeReminder`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PendingGoalStateChangeReminder {
    /// `text`.
    pub text: String,
}

/// `ActiveTurnSteeringState`.
#[derive(Debug, Clone, PartialEq)]
pub struct ActiveTurnSteeringState {
    /// `kind`.
    pub kind: ActiveTurnKind,
    /// When the active turn is stopped, a goal reminder must not be inserted into tool results
    /// that are not closed yet. The deferral opens only inside the regular model/tool loop; on
    /// leaving the loop it closes first, then the pending reminder materializes.
    pub goal_state_change_reminder_deferral_open: bool,
    /// `pendingGoalStateChangeReminder`.
    pub pending_goal_state_change_reminder: Option<PendingGoalStateChangeReminder>,
    /// `pendingInputs`.
    pub pending_inputs: Vec<PendingTurnInput>,
    /// `steerable`.
    pub steerable: bool,
    /// `traceContext`.
    pub trace_context: TraceContext,
    /// `turnId`.
    pub turn_id: TurnId,
    /// This turn's inputId (the same source as TurnStarted.inputId); a regular turn records
    /// it in beginActiveTurn.
    pub input_id: Option<String>,
}

/// `ResumeSessionResult extends SessionHistoryHydrationResult`.
#[derive(Debug, Clone, PartialEq)]
pub struct ResumeSessionResult {
    /// The `SessionHistoryHydrationResult` part.
    pub base: SessionHistoryHydrationResult,
    /// `directory`.
    pub directory: String,
    /// The current restore candidate: may hold only a valid model identity so that the UI can
    /// complete the tier; it does not mean the runtime is bound.
    pub model_selection: Option<ModelSelection>,
    /// Whether resume wrote back compaction repair facts that the current materialization
    /// cannot fully reflect.
    pub persisted_messages_reload_required: bool,
    /// `readFileStateRestoredCount`.
    pub read_file_state_restored_count: usize,
    /// `readFileStateSkippedRangeReadCount`.
    pub read_file_state_skipped_range_read_count: usize,
    /// `readFileStateSkippedUnreadableEditCount`.
    pub read_file_state_skipped_unreadable_edit_count: usize,
    /// `traceId`.
    pub trace_id: TraceId,
}

impl Deref for ResumeSessionResult {
    type Target = SessionHistoryHydrationResult;

    fn deref(&self) -> &SessionHistoryHydrationResult {
        &self.base
    }
}

/// `ActiveTurnStartReservation`.
#[derive(Debug, Clone, PartialEq)]
pub struct ActiveTurnStartReservation {
    /// `kind`.
    pub kind: ActiveTurnKind,
    /// `traceContext`.
    pub trace_context: TraceContext,
    /// `turnId`.
    pub turn_id: TurnId,
}

/// `DrainedPendingInputDiagnostics`.
#[derive(Debug, Clone, PartialEq)]
pub struct DrainedPendingInputDiagnostics {
    /// `injectedMessageIds`.
    pub injected_message_ids: Vec<MessageId>,
    /// The atomic Submission configuration an inline Guide carries itself; consumed by the
    /// next model-step boundary.
    pub intent: Option<TurnInputIntentMetadata>,
    /// `latestMessageId`.
    pub latest_message_id: Option<MessageId>,
    /// `pendingInputIds`.
    pub pending_input_ids: Vec<String>,
    /// `queryIds`.
    pub query_ids: Option<Vec<QueryId>>,
    /// The immutable entries this drain committed to the canonical history, so that the
    /// turn-local query advances with them.
    pub runtime_entries: Vec<RuntimeMessageEntry>,
    /// The tool hide list the inputs of this drain carry; the next provider request must keep
    /// applying it.
    pub tool_disallowlist: Option<Vec<String>>,
}

/// `ProviderContextUsageSnapshot.model`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProviderContextUsageSnapshotModel {
    /// `providerId`.
    pub provider_id: ModelProviderId,
    /// `modelId`.
    pub model_id: ModelId,
}

/// `ProviderContextUsageSnapshot`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProviderContextUsageSnapshot {
    /// `cacheReadTokens`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cache_read_tokens: Option<u64>,
    /// `cacheWriteTokens`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cache_write_tokens: Option<u64>,
    /// `contextUsageTokens`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub context_usage_tokens: Option<u64>,
    /// `inputTokens`.
    pub input_tokens: u64,
    /// `messageCount`.
    pub message_count: u64,
    /// `model`.
    pub model: ProviderContextUsageSnapshotModel,
    /// `outputTokens`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub output_tokens: Option<u64>,
    /// `recordedAt`.
    pub recorded_at: i64,
    /// `traceId`.
    pub trace_id: TraceId,
    /// `turnId`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub turn_id: Option<TurnId>,
}

/// A stream callback of [`RunModelTextRequestOptions`] taking a text delta.
pub type OnStreamTextDelta = Arc<dyn Fn(&str) + Send + Sync>;

/// `RunModelTextRequestOptions.onStreamSnapshot`.
pub type OnStreamSnapshot = Arc<dyn Fn(&RuntimeModelStreamSnapshot) + Send + Sync>;

/// `RunModelTextRequestOptions.onStreamToolCall`.
pub type OnStreamToolCall = Arc<dyn Fn(&ModelToolCall) + Send + Sync>;

/// `RunModelTextRequestOptions.onModelNetworkStatus`.
pub type OnModelNetworkStatus = Arc<dyn Fn(&ModelNetworkStatusEvent) + Send + Sync>;

/// `RunModelTextRequestOptions`.
#[derive(Clone)]
pub struct RunModelTextRequestOptions {
    /// `toolSearchEnabled`.
    pub tool_search_enabled: Option<bool>,
    /// `abortSignal`.
    pub abort_signal: Option<CancelToken>,
    /// `assistantMessageId`.
    pub assistant_message_id: MessageId,
    /// `events`: shared, the status sink and the streaming queue push into the caller's list
    /// after the call returns control to the stream (R-T10-5).
    pub events: Arc<std::sync::Mutex<Vec<SessionEvent>>>,
    /// `maxOutputTokens`.
    pub max_output_tokens: Option<u64>,
    /// `latestRealUserMessageIndex`.
    pub latest_real_user_message_index: Option<usize>,
    /// `messages`.
    pub messages: Vec<ModelInputMessage>,
    /// The canonical source of each message by index, for local usage accounting only.
    pub source_entries: Option<Vec<Option<RuntimeMessageEntry>>>,
    /// `model`.
    pub model: Arc<dyn Model>,
    /// `onStreamSnapshot`.
    pub on_stream_snapshot: Option<OnStreamSnapshot>,
    /// `onStreamReasoningDelta`.
    pub on_stream_reasoning_delta: Option<OnStreamTextDelta>,
    /// `onStreamTextDelta`.
    pub on_stream_text_delta: Option<OnStreamTextDelta>,
    /// `onStreamToolCall`.
    pub on_stream_tool_call: Option<OnStreamToolCall>,
    /// `onModelNetworkStatus`.
    pub on_model_network_status: Option<OnModelNetworkStatus>,
    /// `streamRecovery`.
    pub stream_recovery: Option<ModelStreamRecoveryStatus>,
    /// `tools`.
    pub tools: Vec<ModelToolContract>,
    /// `traceContext`.
    pub trace_context: TraceContext,
}

/// `RuntimeModelStreamSnapshot`.
#[derive(Debug, Clone, PartialEq)]
pub struct RuntimeModelStreamSnapshot {
    /// `reasoning`.
    pub reasoning: Vec<ModelReasoningContentBlock>,
    /// `text`.
    pub text: String,
}

/// `StreamedToolExecutionResult`.
#[derive(Debug, Clone)]
pub struct StreamedToolExecutionResult {
    /// `input`.
    pub input: Map<String, Value>,
    /// `ledgerRecorded`.
    pub ledger_recorded: Option<bool>,
    /// `partID`.
    pub part_id: PartId,
    /// `result`.
    pub result: ToolExecutionResult,
    /// `toolCallId`.
    pub tool_call_id: ToolCallId,
}

/// `RuntimeModelTextResult`.
#[derive(Debug, Clone, PartialEq)]
pub struct RuntimeModelTextResult {
    /// `contextUsageBreakdown`.
    pub context_usage_breakdown: Option<Vec<ContextUsageBreakdownItem>>,
    /// `finishReason`.
    pub finish_reason: String,
    /// `providerMetadata`.
    pub provider_metadata: Option<Map<String, Value>>,
    /// `reasoning`.
    pub reasoning: Option<Vec<ModelReasoningContentBlock>>,
    /// `text`.
    pub text: String,
    /// `toolCalls`.
    pub tool_calls: Option<Vec<ModelToolCall>>,
    /// `usage`.
    pub usage: ModelUsage,
}

/// `ParsedRewindCommand`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "action")]
pub enum ParsedRewindCommand {
    /// `{ action: "apply"; targetCheckpointId? }`.
    #[serde(rename = "apply", rename_all = "camelCase")]
    Apply {
        /// `targetCheckpointId`.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        target_checkpoint_id: Option<String>,
    },
    /// `{ action: "fork"; targetCheckpointId? }`.
    #[serde(rename = "fork", rename_all = "camelCase")]
    Fork {
        /// `targetCheckpointId`.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        target_checkpoint_id: Option<String>,
    },
    /// `{ action: "cascade-message"; scope; targetMessageId }`.
    #[serde(rename = "cascade-message", rename_all = "camelCase")]
    CascadeMessage {
        /// `scope`.
        scope: RewindScope,
        /// `targetMessageId`.
        target_message_id: MessageId,
    },
    /// `{ action: "message"; scope; targetMessageId }`.
    #[serde(rename = "message", rename_all = "camelCase")]
    Message {
        /// `scope`.
        scope: RewindScope,
        /// `targetMessageId`.
        target_message_id: MessageId,
    },
    /// `{ action: "status" }`.
    #[serde(rename = "status")]
    Status,
}

/// `ContextUsageTokenMethod`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum ContextUsageTokenMethod {
    /// `"estimated"`.
    #[serde(rename = "estimated")]
    Estimated,
    /// `"provider_count"`.
    #[serde(rename = "provider_count")]
    ProviderCount,
    /// `"proportional_estimate"`.
    #[serde(rename = "proportional_estimate")]
    ProportionalEstimate,
}

/// `ContextUsageConfidence`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ContextUsageConfidence {
    /// `"high"`.
    High,
    /// `"medium"`.
    Medium,
    /// `"low"`.
    Low,
}

/// `ContextUsageMetric`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ContextUsageMetric {
    /// `chars`.
    pub chars: u64,
    /// `confidence`.
    pub confidence: ContextUsageConfidence,
    /// `tokenMethod`.
    pub token_method: ContextUsageTokenMethod,
    /// `tokenizer`.
    pub tokenizer: String,
    /// `tokens`.
    pub tokens: u64,
}

/// `ContextUsageCategory.source`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ContextUsageCategorySource {
    /// `"system_prompt"`.
    SystemPrompt,
    /// `"meta_user_context"`.
    MetaUserContext,
    /// `"skills"`.
    Skills,
    /// `"tool_prompt"`.
    ToolPrompt,
    /// `"system_tool_schemas"`.
    SystemToolSchemas,
    /// `"mcp_tool_schemas"`.
    McpToolSchemas,
    /// `"messages"`.
    Messages,
}

/// `ContextUsageCategory extends ContextUsageMetric`. The key order of the JSON is the one
/// the building site writes (methods/context-usage.ts); the metric is embedded as `metric`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ContextUsageCategory {
    /// The `ContextUsageMetric` part.
    #[serde(flatten)]
    pub metric: ContextUsageMetric,
    /// `name`.
    pub name: String,
    /// `percentTokens`.
    pub percent_tokens: f64,
    /// `source`.
    pub source: ContextUsageCategorySource,
}

/// `ContextUsageToolDetail.source`: `"system_tool" | "mcp_tool"`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ContextUsageToolDetailSource {
    /// `"system_tool"`.
    SystemTool,
    /// `"mcp_tool"`.
    McpTool,
}

/// `ContextUsageToolDetail extends ContextUsageMetric`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ContextUsageToolDetail {
    /// The `ContextUsageMetric` part.
    #[serde(flatten)]
    pub metric: ContextUsageMetric,
    /// `name`.
    pub name: String,
    /// `readOnly`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub read_only: Option<bool>,
    /// `serverName`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub server_name: Option<String>,
    /// `sideEffectScope`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub side_effect_scope: Option<String>,
    /// `source`.
    pub source: ContextUsageToolDetailSource,
}

/// `ContextUsageSkillDetail extends ContextUsageMetric`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ContextUsageSkillDetail {
    /// The `ContextUsageMetric` part.
    #[serde(flatten)]
    pub metric: ContextUsageMetric,
    /// `name`.
    pub name: String,
    /// `path`.
    pub path: String,
    /// `scope`.
    pub scope: String,
    /// `source`.
    pub source: String,
}

/// `ContextUsageMessageRoleBreakdown extends ContextUsageMetric`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ContextUsageMessageRoleBreakdown {
    /// The `ContextUsageMetric` part.
    #[serde(flatten)]
    pub metric: ContextUsageMetric,
    /// `count`.
    pub count: u64,
    /// `role`.
    pub role: String,
}

// -----------------------------------------------
// The runtime's error enum (Rust addition, see the module text)
// -----------------------------------------------

/// A thrown JavaScript `Error` as the runtime reads it: `name` (`"Error"` unless the thrower
/// set another, such as `"AbortError"`), `message`, an optional `code`, the `CoreError` when
/// `isCoreError(error)` holds, and `cause`. `Default` lets a literal end in
/// `..ThrownError::default()`, so a field added later (R-T10-7: `context`) breaks no literal.
#[derive(Debug, Clone, Default)]
pub struct ThrownError {
    /// `error.name`.
    pub name: String,
    /// `error.message`.
    pub message: String,
    /// `error.code`.
    pub code: Option<String>,
    /// The `CoreError` the value is, when it is one.
    pub core: Option<Box<CoreError>>,
    /// `error.cause`.
    pub cause: Option<Box<RuntimeError>>,
    /// The own property `zcodeTurnFault: "zcode.externalTurnFault"` that
    /// `createExternalTurnFaultError` sets and `findExternalTurnFault` looks for along the cause
    /// chain.
    pub turn_fault: bool,
    /// `error.context`: the object some throwers attach to the error (the original reads it by
    /// property access, for instance on the error of an exhausted automatic retry).
    /// Boxed: with the map inline, `RuntimeError` grows past the size at which clippy rejects
    /// it as an `Err` variant (measured: 292 `result_large_err` findings in the workspace).
    pub context: Option<Box<Map<String, Value>>>,
}

/// An error the runtime throws, rejects with or catches.
#[derive(Debug, Clone)]
pub enum RuntimeError {
    /// The work was cancelled; never logged or shown as a failure.
    Cancelled(CancelReason),
    /// Any other thrown value.
    Thrown(ThrownError),
}

impl RuntimeError {
    /// `new Error(message)`.
    pub fn new(message: impl Into<String>) -> RuntimeError {
        RuntimeError::named("Error", message)
    }

    /// An `Error` whose `name` is `name`.
    pub fn named(name: impl Into<String>, message: impl Into<String>) -> RuntimeError {
        RuntimeError::Thrown(ThrownError {
            name: name.into(),
            message: message.into(),
            code: None,
            core: None,
            cause: None,
            turn_fault: false,
            context: None,
        })
    }

    /// `error.name`: `"AbortError"` for a cancellation, the thrower's name otherwise.
    pub fn name(&self) -> &str {
        match self {
            RuntimeError::Cancelled(_) => "AbortError",
            RuntimeError::Thrown(thrown) => &thrown.name,
        }
    }

    /// `error.message`.
    pub fn message(&self) -> String {
        match self {
            RuntimeError::Cancelled(reason) => reason.to_string(),
            RuntimeError::Thrown(thrown) => thrown.message.clone(),
        }
    }

    /// `error.code`.
    pub fn code(&self) -> Option<&str> {
        match self {
            RuntimeError::Cancelled(_) => None,
            RuntimeError::Thrown(thrown) => thrown.code.as_deref(),
        }
    }
}

impl fmt::Display for RuntimeError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            RuntimeError::Cancelled(reason) => write!(f, "{reason}"),
            RuntimeError::Thrown(thrown) => f.write_str(&thrown.message),
        }
    }
}

impl std::error::Error for RuntimeError {}

impl From<RtError> for RuntimeError {
    fn from(error: RtError) -> RuntimeError {
        match error {
            RtError::Cancelled(reason) => RuntimeError::Cancelled(reason),
            other => RuntimeError::new(other.to_string()),
        }
    }
}

/// A rejected port promise as the runtime sees it: a cancelled port is the abort, a failed one
/// keeps its error's name and message, and an absent optional method called without `?.` is
/// the `TypeError` JavaScript throws for it.
impl From<PortError> for RuntimeError {
    fn from(error: PortError) -> RuntimeError {
        match error {
            PortError::Cancelled(reason) => RuntimeError::Cancelled(reason),
            PortError::Failed { name, message } => RuntimeError::named(name, message),
            PortError::Unsupported { method } => {
                RuntimeError::named("TypeError", format!("{method} is not a function"))
            }
        }
    }
}

/// A rejected model promise as the runtime sees it: the original rethrows the
/// `ModelProtocolError` instance, so its name, message, code, context and cause travel on.
impl From<zc_contracts::model::index::ModelProtocolError> for RuntimeError {
    fn from(error: zc_contracts::model::index::ModelProtocolError) -> RuntimeError {
        RuntimeError::Thrown(ThrownError {
            name: zc_contracts::model::index::ModelProtocolError::NAME.to_string(),
            message: error.message,
            code: Some(error.code.as_str().to_string()),
            core: None,
            cause: error
                .cause
                .as_deref()
                .and_then(|cause| thrown_cause(cause, 0)),
            turn_fault: false,
            context: error.context.map(Box::new),
        })
    }
}

/// How many links of a recorded cause chain are kept (`collectErrorPayloadFrames` reads 12
/// records, the error itself included).
const MAX_RECORDED_CAUSES: usize = 11;

/// The JSON record of a cause as a thrown error, with its own causes. The next link is the one
/// core/src/errors/error-payload.ts follows (`cause ?? lastError ?? error`), and `code` is the
/// record's `providerCode` when it has one, as that file reads it. Other own properties of the
/// record (`url`, `responseBody`, `detail`, ...) have no place in a [`ThrownError`].
fn thrown_cause(record: &Value, depth: usize) -> Option<Box<RuntimeError>> {
    let record = record.as_object().filter(|_| depth < MAX_RECORDED_CAUSES)?;
    let text = |key: &str| record.get(key).and_then(Value::as_str).map(str::to_string);
    let code = |key: &str| match record.get(key) {
        Some(Value::String(code)) if !code.trim().is_empty() => Some(code.clone()),
        Some(Value::Number(code)) => Some(code.to_string()),
        _ => None,
    };
    let next = ["cause", "lastError", "error"]
        .iter()
        .filter_map(|key| record.get(*key))
        .find(|value| !value.is_null());
    Some(Box::new(RuntimeError::Thrown(ThrownError {
        name: text("name").unwrap_or_else(|| "Error".to_string()),
        message: text("message").unwrap_or_default(),
        code: code("providerCode").or_else(|| code("code")),
        cause: next.and_then(|next| thrown_cause(next, depth + 1)),
        context: record
            .get("context")
            .and_then(Value::as_object)
            .map(|context| Box::new(context.clone())),
        ..ThrownError::default()
    })))
}

impl From<CoreError> for RuntimeError {
    fn from(error: CoreError) -> RuntimeError {
        RuntimeError::Thrown(ThrownError {
            name: "Error".to_string(),
            message: error.message.clone(),
            code: Some(error.code.clone()),
            core: Some(Box::new(error)),
            cause: None,
            turn_fault: false,
            context: None,
        })
    }
}

// -----------------------------------------------
// A stored promise with several waiters (Rust addition, see the module text)
// -----------------------------------------------

/// The shared state of a [`SharedPromise`].
#[derive(Debug)]
struct SharedPromiseState<T> {
    settled: Latch,
    value: std::sync::Mutex<Option<T>>,
}

/// A promise stored by the runtime and awaited by any number of callers: settled once (the
/// first `resolve` wins), and every `wait` returns a clone of the value. Clones share the
/// promise, as JavaScript references to one `Promise` do.
#[derive(Debug)]
pub struct SharedPromise<T> {
    state: Arc<SharedPromiseState<T>>,
}

impl<T> Clone for SharedPromise<T> {
    fn clone(&self) -> Self {
        SharedPromise {
            state: Arc::clone(&self.state),
        }
    }
}

impl<T: Clone> Default for SharedPromise<T> {
    fn default() -> Self {
        SharedPromise::new()
    }
}

impl<T: Clone> SharedPromise<T> {
    /// A pending promise.
    pub fn new() -> SharedPromise<T> {
        SharedPromise {
            state: Arc::new(SharedPromiseState {
                settled: Latch::new(),
                value: std::sync::Mutex::new(None),
            }),
        }
    }

    /// `Promise.resolve(value)`: a promise that is already settled.
    pub fn resolved(value: T) -> SharedPromise<T> {
        let promise = SharedPromise::new();
        promise.resolve(value);
        promise
    }

    /// Settles the promise; true when this call settled it, false when it was already settled
    /// (the value is then dropped, as a second `resolve` of a JavaScript promise is ignored).
    pub fn resolve(&self, value: T) -> bool {
        let mut slot = self
            .state
            .value
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        if slot.is_some() {
            return false;
        }
        *slot = Some(value);
        drop(slot);
        self.state.settled.set();
        true
    }

    /// True once the promise is settled.
    pub fn is_settled(&self) -> bool {
        self.state.settled.is_set()
    }

    /// Blocks until the promise is settled and returns a clone of its value; `Err(Cancelled)`
    /// when `cancel` fires first.
    pub fn wait(&self, cancel: &CancelToken) -> Result<T, RtError> {
        self.state.settled.wait(cancel)?;
        let slot = self
            .state
            .value
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        Ok(slot
            .clone()
            .expect("a set latch means the value was stored before it"))
    }

    /// Whether two handles are the same promise (`===` of two promise references).
    pub fn ptr_eq(&self, other: &SharedPromise<T>) -> bool {
        Arc::ptr_eq(&self.state, &other.state)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The cause of a model error survives the conversion, so the projected payload names the
    /// provider's own text (recorded: lanes/t23/http_errors.out, the MESSAGE rows).
    #[test]
    fn a_model_errors_cause_names_the_providers_text() {
        let mut rows = 0;
        for line in include_str!("../../../../lanes/t23/http_errors.out").lines() {
            let row: Value = serde_json::from_str(line).expect("a recorded row");
            if row[1] != "MESSAGE" {
                continue;
            }
            rows += 1;
            let error = zc_contracts::model::index::ModelProtocolError {
                cause: Some(Box::new(serde_json::json!({
                    "name": "AI_RetryError",
                    "message": "",
                    "lastError": { "name": "AI_APICallError", "message": "scripted text" },
                }))),
                ..zc_contracts::model::index::ModelProtocolError::new(
                    zc_contracts::model::index::ModelErrorCode::InvalidModelRequest,
                    row[2]["message"].as_str().expect("a message"),
                    None,
                )
            };
            let record =
                crate::runtime::helpers::turn_errors::error_record(&RuntimeError::from(error));
            let payload =
                crate::errors::error_payload::project_execution_error_payload(&record, None);
            assert_eq!(payload.message, row[2]["message"]);
            assert_eq!(
                serde_json::json!(payload.underlying_error_message),
                row[2]["underlyingErrorMessage"]
            );
        }
        assert_eq!(rows, 6);
    }

    /// A stored promise: the first resolve wins, every waiter (on any thread) gets the value,
    /// a cancelled wait on a pending promise reports the cancellation; the waiter thread is
    /// joined.
    #[test]
    fn a_shared_promise_settles_once_for_every_waiter() {
        let promise: SharedPromise<Result<i64, RuntimeError>> = SharedPromise::new();
        assert!(!promise.is_settled());
        let cancelled = CancelToken::new();
        cancelled.cancel(CancelReason::User);
        assert!(promise.wait(&cancelled).is_err());
        let waiter = {
            let promise = promise.clone();
            std::thread::spawn(move || promise.wait(&CancelToken::new()))
        };
        assert!(promise.resolve(Ok(7)));
        assert!(!promise.resolve(Ok(8)));
        let waited = waiter.join().expect("the waiter thread ends");
        assert_eq!(
            waited
                .expect("not cancelled")
                .expect("resolved with a value"),
            7
        );
        assert_eq!(
            promise
                .wait(&CancelToken::new())
                .expect("not cancelled")
                .expect("resolved with a value"),
            7
        );
        assert!(promise.ptr_eq(&promise.clone()));
        assert!(SharedPromise::resolved(1).is_settled());
    }

    /// The constants, pinned by `lanes/t5/foundation_probe.ts` (section `constants`).
    #[test]
    fn the_attachment_limits_are_the_originals() {
        assert_eq!(INLINE_TEXT_ATTACHMENT_MAX_BYTES, 65536);
        assert_eq!(INLINE_MEDIA_ATTACHMENT_MAX_BYTES, 20971520);
        assert_eq!(MAX_IMAGE_ATTACHMENT_DIMENSION, 2000);
    }

    /// The JSON of the tagged results, pinned by `lanes/t5/foundation_probe.ts` (lines
    /// `lease.*`, `stop.*`, `activeTurnInfo*`, printed from the original's
    /// `acquireForegroundPromotionLease`, `stopActiveForegroundExecution`,
    /// `getActiveTurnInfo`): the keys the original builds, in its order.
    #[test]
    fn the_tagged_results_serialize_as_the_original_builds_them() {
        let stop = [
            (
                StopActiveForegroundExecutionResult::Stopped {
                    foreground_execution_id: "fg_1".into(),
                },
                r#"{"kind":"stopped","foregroundExecutionId":"fg_1"}"#,
            ),
            (
                StopActiveForegroundExecutionResult::Idle,
                r#"{"kind":"idle"}"#,
            ),
            (
                StopActiveForegroundExecutionResult::Mismatch {
                    active_foreground_execution_id: "fg_2".into(),
                },
                r#"{"kind":"mismatch","activeForegroundExecutionId":"fg_2"}"#,
            ),
        ];
        for (value, expected) in stop {
            let json = serde_json::to_value(&value).expect("serializes");
            assert_eq!(zc_json::stringify::to_string(&json), expected);
        }
        let lease = [
            (
                AcquireForegroundPromotionLeaseResult::Acquired {
                    lease_id: "lease_1".into(),
                },
                r#"{"kind":"acquired","leaseId":"lease_1"}"#,
            ),
            (
                AcquireForegroundPromotionLeaseResult::Busy,
                r#"{"kind":"busy"}"#,
            ),
            (
                AcquireForegroundPromotionLeaseResult::Conflict {
                    lease_id: "lease_2".into(),
                },
                r#"{"kind":"conflict","leaseId":"lease_2"}"#,
            ),
        ];
        for (value, expected) in lease {
            let json = serde_json::to_value(&value).expect("serializes");
            assert_eq!(zc_json::stringify::to_string(&json), expected);
        }
        let info = ActiveTurnInfo {
            kind: ActiveTurnKind::Compact,
            input_id: Some("input_1".into()),
            queue_length: 2,
            steerable: false,
            turn_id: "turn_1".into(),
        };
        let json = serde_json::to_value(&info).expect("serializes");
        assert_eq!(
            zc_json::stringify::to_string(&json),
            r#"{"kind":"compact","inputId":"input_1","queueLength":2,"steerable":false,"turnId":"turn_1"}"#
        );
        let info = ActiveTurnInfo {
            kind: ActiveTurnKind::Regular,
            input_id: None,
            queue_length: 0,
            steerable: true,
            turn_id: "turn_2".into(),
        };
        let json = serde_json::to_value(&info).expect("serializes");
        assert_eq!(
            zc_json::stringify::to_string(&json),
            r#"{"kind":"regular","queueLength":0,"steerable":true,"turnId":"turn_2"}"#
        );
    }

    #[test]
    fn a_cancellation_reads_as_an_abort_error_and_a_thrown_error_keeps_its_fields() {
        let cancelled = RuntimeError::from(RtError::Cancelled(CancelReason::User));
        assert_eq!(cancelled.name(), "AbortError");
        assert!(matches!(
            cancelled,
            RuntimeError::Cancelled(CancelReason::User)
        ));
        let thrown = RuntimeError::new("Plan and Goal cannot be active at the same time.");
        assert_eq!(thrown.name(), "Error");
        assert_eq!(thrown.code(), None);
        assert_eq!(
            thrown.to_string(),
            "Plan and Goal cannot be active at the same time."
        );
    }
}
