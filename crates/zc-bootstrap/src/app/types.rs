//! Port of `apps/zcode-cli/packages/bootstrap/src/app/types.ts` (861 lines): the types of the
//! application facade.
//!
//! Differences from the TypeScript:
//! - Callbacks are `Arc<dyn Fn ..>`; `AbortSignal` is a [`CancelToken`]; `NodeJS.ProcessEnv` is
//!   an [`EnvRecord`]; `Promise<T>` completions are `Deferred` values.
//! - The interface `ZCodeApp` is a trait. Its members have the signatures of the ported facades
//!   (session, input, workflow and plugin facade), so that the app hands its calls on. Members
//!   the interface marks as optional are of two kinds: those `createZCodeApp` always gives are
//!   plain members; the 11 that need the port of the workflow runs answer `None` when the
//!   session does not have the ability.
//! - `resumeWorkflowRun` and the others of these 11 return the page and query types of the port
//!   where the original writes the same members out.
//! - The streams of `RunZCodeProtocolAgentOptions` are `Read` and `Write` objects.
//!
//! Written elsewhere and exported here: `ZCodePluginSetResult` is
//! [`SetZCodePluginEnabledResult`](crate::plugins::SetZCodePluginEnabledResult), which has the
//! same members; `ZCodePluginUninstallResult` is
//! [`super::plugin_facade::ZCodePluginUninstallResult`].

use std::collections::HashSet;
use std::io::{Read, Write};
use std::sync::Arc;

use serde_json::{Map, Value};
use zc_adapters::model::runner::AiSdkModelAdapter;
use zc_adapters::plugins::source_errors::PluginError;
use zc_contracts::config::index::{SupportedLocale, UiLocale, UiThemePreference};
use zc_contracts::events::session_events::{
    DynamicWorkflowRunProgressPayload, OffPeakRunType, SessionEvent,
};
use zc_contracts::hooks::workspace_hook_trust_store::WorkspaceHookPolicy;
use zc_contracts::interfaces::automation_port::AutomationPort;
use zc_contracts::interfaces::browser_control_port::BrowserControlPort;
use zc_contracts::interfaces::context_source_port::ContextSourcePort;
use zc_contracts::interfaces::dynamic_workflow_run_port::{
    DynamicWorkflowRunArtifact, DynamicWorkflowRunArtifactBytes,
    DynamicWorkflowRunArtifactItemPage, DynamicWorkflowRunArtifactItemsResult,
    DynamicWorkflowRunEventPage, DynamicWorkflowRunEventsResult, DynamicWorkflowRunResumeResult,
    DynamicWorkflowRunSessionSummary,
};
use zc_contracts::interfaces::dynamic_workflow_run_workspace_port::{
    DynamicWorkflowRunWorkspaceNode, DynamicWorkflowRunWorkspaceNodeResult,
    DynamicWorkflowRunWorkspaceNodeResultQuery,
};
use zc_contracts::interfaces::execution_port::{ExecutionPort, ExecutionShellSelection};
use zc_contracts::interfaces::file_system_port::FileSystemPort;
use zc_contracts::interfaces::http_client_port::HttpClientPort;
use zc_contracts::interfaces::image_processor_port::ImageProcessorPort;
use zc_contracts::interfaces::input_history_port::{
    InputHistoryEntry, InputHistoryKind, InputHistoryStorePort,
};
use zc_contracts::interfaces::mcp_port::{
    McpAppConnection, McpAppConnectionListener, McpListResourceTemplatesResult,
    McpListResourcesResult, McpPort, McpReadResourceResult, McpServerStatus, McpToolCallResult,
    McpUnsubscribe,
};
use zc_contracts::interfaces::off_peak_port::OffPeakPort;
use zc_contracts::interfaces::pdf_document_port::PdfDocumentPort;
use zc_contracts::interfaces::permission_port::PermissionBrokerPort;
use zc_contracts::interfaces::provider_endpoint_routing_port::ProviderEndpointRoutingPort;
use zc_contracts::interfaces::runtime_input_presentation::RuntimeInputPresentation;
use zc_contracts::interfaces::session_mailbox_port::SessionMailboxPort;
use zc_contracts::interfaces::session_port::{
    BackgroundTaskCancelResult, CollaborationMode, InputDelivery, PortError, SessionEventSink,
    SessionEventStorePort, SharedContextRef, TurnInputIntentMetadata, TurnSteerCommandKind,
    TurnSteerDeliveryMode, TurnSteerResult,
};
use zc_contracts::interfaces::session_store_port::{MessageWithParts, SessionStorePort};
use zc_contracts::interfaces::shared::{JsRecord, MessageId, QueryId, SessionId, TurnId};
use zc_contracts::interfaces::tool_artifact_store_port::{
    ToolArtifactReadResult, ToolArtifactStorePort,
};
use zc_contracts::interfaces::topic_resource_port::TopicResourcePort;
use zc_contracts::logging::logger::LoggerFactory;
use zc_contracts::model::model::ModelSelection;
use zc_contracts::plugins::index::{PluginLoadOutcome, PluginReferenceCatalog};
use zc_contracts::skills::index::{SkillLoadOutcome, SkillPort};
use zc_contracts::telemetry::index::AgentTelemetryRuntimeOwner;
use zc_contracts::tools::saved_workflow::SavedWorkflowScope;
use zc_contracts::tools::target::{GoalStatus, SessionGoal};
use zc_contracts::tools::todo::TodoItem;
use zc_contracts::tracing::tracer::TraceContext;
use zc_contracts::workflow::index::{WorkflowEvent, WorkflowRunListItem};
use zc_core::agent::turn_state::TurnAttachment;
use zc_core::context::types::PresentationSurface;
use zc_core::hooks::workspace_hook_policy::WorkspaceHookPolicyProvider;
use zc_core::hooks::workspace_hook_review_flow::WorkspaceHookReviewTarget;
use zc_core::mcp::app_tools::{McpAppProvidedToolDefinition, McpAppProvidedToolExecutor};
use zc_core::runtime::agent_runtime::AgentRuntime;
use zc_core::runtime::internal_methods::FollowupMode;
use zc_core::runtime::internal_turn_methods::ListWorkspaceCheckpointsOptions;
use zc_core::runtime::methods::dynamic_workflow_run_settings::{
    AmendWorkflowRunSettingsInput, AmendWorkflowRunSettingsResult,
};
use zc_core::runtime::methods::dynamic_workflow_run_start::StartSavedWorkflowRunResult;
use zc_core::runtime::methods::sample_model::{SampleModelInput, SampleModelOptions};
use zc_core::runtime::methods::workspace_generate_text::{
    ModelConnectivityTestInput, WorkspaceGenerateTextInput, WorkspaceGenerateTextResult,
    WorkspaceModelCallOptions,
};
use zc_core::runtime::types::{
    AgentRuntimeConfig, BrowserAmbientContext, ModelExecutionContext, PromptAdmissionQueueDelivery,
    ProviderRuntimeHeadersPort, ResolveEffectiveModelSelection, ResumeSessionResult, RuntimeError,
    TurnResult, WorkspaceCheckpointSummary, WorkspaceForkResult,
};
use zc_core::workflow::expert::types::ExpertWorkflowCommandResult;
use zc_core::workflow::scheduler::types::WorkflowEventSink;
use zc_rt::CancelToken;
use zc_rt::latch::Deferred;
use zc_shared::background_bash_output::BackgroundBashOutputResult;
use zc_shared::mcp_apps::contract::McpAppsToolVisibility;
use zc_shared::mcp_apps::sampling::McpAppsSamplingResult;
use zc_shared::off_peak_execution::OffPeakLifecycleNotification;
use zc_shared::runtime_env::EnvRecord;
use zc_shared::subagent_runtime_config::SubagentRuntimeConfig;
use zc_shared::zcode_protocol::index::{ZCodeSessionSubagentsResult, ZCodeToolExecResource};
use zc_shared::zcode_protocol_v4::workspace_hook_review::{
    WorkspaceHookReviewDecision, WorkspaceHookTrustRevokeTarget,
};

use super::cli_default_selection::CliPreparableInput;
use super::input_facade::RemoveQueueItemOptions;
use super::node_repl_browser_broker::NodeReplBrowserBroker;
use super::provider_registry_model_runtime::ProviderRegistryModelSource;
use super::session_facade::{
    ModelRequest, SetModeResult, SetModelResult, SetTargetOptions, SetThoughtLevelResult,
};
use super::subagent_observation::SubagentTranscriptSnapshot;
use super::workflow_methods::{WorkflowOptions, WorkflowRetryOptions, WorkflowStartInput};
use super::workspace_hook_review_types::WorkspaceHookReviewCommandResult;
use crate::model_config::ModelProviderSourceTitle;
use crate::session_transcript::SessionTranscriptMessage;

pub use super::plugin_facade::ZCodePluginUninstallResult;
pub use crate::plugins::SetZCodePluginEnabledResult as ZCodePluginSetResult;
pub use zc_core::workflow::expert::types::WorkflowAgentRunner;

pub use zc_shared::zcode_protocol::index::ZCodeModelOption;

/// `ZCodeAppRuntimeConfigInput`.
pub type ZCodeAppRuntimeConfigInput = AgentRuntimeConfig;

/// `modelSelectionMode`: `"cli-default"`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ModelSelectionMode {
    /// `"cli-default"`.
    CliDefault,
}

/// A session event callback (`onEvent`).
pub type SessionEventCallback = Arc<dyn Fn(&SessionEvent) + Send + Sync>;

/// `WorkspaceHookReviewHostContext`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WorkspaceHookReviewHostContext {
    /// `taskId`.
    pub task_id: String,
    /// `runId`.
    pub run_id: String,
    /// `workspaceLabel`.
    pub workspace_label: String,
    /// `remoteSessionId`.
    pub remote_session_id: Option<String>,
}

/// The input of [`ReadSubagentRuntimeConfig`].
#[derive(Clone)]
pub struct ReadSubagentRuntimeConfigInput {
    /// `signal`.
    pub signal: CancelToken,
    /// `traceContext`.
    pub trace_context: TraceContext,
}

/// `readSubagentRuntimeConfig`.
pub type ReadSubagentRuntimeConfig = Arc<
    dyn Fn(ReadSubagentRuntimeConfigInput) -> Result<SubagentRuntimeConfig, RuntimeError>
        + Send
        + Sync,
>;

/// `onToolExecResource`.
pub type ToolExecResourceCallback = Arc<dyn Fn(&ZCodeToolExecResource) + Send + Sync>;

/// `mcpPortFactory`; its argument is `input.workingDirectory`.
pub type McpPortFactory = Arc<dyn Fn(Option<&str>) -> Arc<dyn McpPort> + Send + Sync>;

/// `onOffPeakLifecycleEvent`.
pub type OffPeakLifecycleCallback = Arc<dyn Fn(&OffPeakLifecycleNotification) + Send + Sync>;

/// `resolveInitialBashShellSelection`.
pub type ResolveInitialBashShellSelection =
    Arc<dyn Fn() -> Result<Option<ExecutionShellSelection>, RuntimeError> + Send + Sync>;

/// `ZCodeAppOptions` (see the module header for the one field that is missing).
#[derive(Clone)]
pub struct ZCodeAppOptions {
    /// The default of the standalone CLI configuration menu; other assemblies keep explicit
    /// session configuration semantics.
    pub model_selection_mode: Option<ModelSelectionMode>,
    /// Given by the host when the instance is created; not refreshed while running.
    pub additional_directories: Option<Vec<String>>,
    /// `sessionId`.
    pub session_id: Option<SessionId>,
    /// `resume`.
    pub resume: Option<bool>,
    /// `version`.
    pub version: Option<String>,
    /// `traceContext`.
    pub trace_context: Option<TraceContext>,
    /// `runtimeConfig`.
    pub runtime_config: Option<ZCodeAppRuntimeConfigInput>,
    /// The agent process of the stdio protocol mode is started by the Electron host and the
    /// model service must see the electron source. The plain CLI leaves it unset.
    pub source_title: Option<ModelProviderSourceTitle>,
    /// Reads the source document of the local host; without this ability the configuration of
    /// the start stays.
    pub read_subagent_runtime_config: Option<ReadSubagentRuntimeConfig>,
    /// `eventStore`.
    pub event_store: Option<Arc<dyn SessionEventStorePort>>,
    /// `sessionStore`.
    pub session_store: Option<Arc<dyn SessionStorePort>>,
    /// `sessionMailboxPort`.
    pub session_mailbox_port: Option<Arc<dyn SessionMailboxPort>>,
    /// `inputHistoryStore`.
    pub input_history_store: Option<Arc<dyn InputHistoryStorePort>>,
    /// `modelAdapter`.
    pub model_adapter: Option<Arc<AiSdkModelAdapter>>,
    /// The registry owned by the worker process; the app borrows it and never releases it.
    pub provider_registry: Arc<dyn ProviderRegistryModelSource>,
    /// `resolveEffectiveModelSelection`.
    pub resolve_effective_model_selection: Option<ResolveEffectiveModelSelection>,
    /// The environment default selection of new sessions; used only when no explicit runtime
    /// `modelSelection` is given.
    pub configured_default_model_selection: Option<ModelSelection>,
    /// `modelIoFullRetentionEnabled`.
    pub model_io_full_retention_enabled: Option<bool>,
    /// A host that embeds the app in its own process may hand in a complete borrowed owner of
    /// the process; the endpoint configuration must not replace it.
    pub telemetry_owner: Option<Arc<dyn AgentTelemetryRuntimeOwner>>,
    /// `providerEndpointRoutingPort`.
    pub provider_endpoint_routing_port: Option<Arc<dyn ProviderEndpointRoutingPort>>,
    /// The provider runtime headers port: the main runtime reports its own session on every
    /// call; a child runtime always derives an instance from its parent.
    pub provider_runtime_headers_port: Option<Arc<dyn ProviderRuntimeHeadersPort>>,
    /// `loggerFactory`.
    pub logger_factory: Option<Arc<dyn LoggerFactory>>,
    /// `officialPluginRoots`.
    pub official_plugin_roots: Option<Vec<String>>,
    /// `pluginStorageRoot`.
    pub plugin_storage_root: Option<String>,
    /// `executionPort`.
    pub execution_port: Option<Arc<dyn ExecutionPort>>,
    /// The side channel of resource samples, handed in by the protocol host; the execution
    /// adapters of the main task and of the workflows share it.
    pub on_tool_exec_resource: Option<ToolExecResourceCallback>,
    /// The browser-use control port; when present `agent.browsers.*` of node_repl works.
    pub browser_control_port: Option<Arc<dyn BrowserControlPort>>,
    /// The broker of node_repl that the host keeps for several sessions; without it the app makes
    /// one of its own.
    pub node_repl_browser_broker: Option<Arc<NodeReplBrowserBroker>>,
    /// `fileSystemPort`.
    pub file_system_port: Option<Arc<dyn FileSystemPort>>,
    /// `httpClientPort`.
    pub http_client_port: Option<Arc<dyn HttpClientPort>>,
    /// `imageProcessorPort`.
    pub image_processor_port: Option<Arc<dyn ImageProcessorPort>>,
    /// `pdfDocumentPort`.
    pub pdf_document_port: Option<Arc<dyn PdfDocumentPort>>,
    /// `artifactStore`.
    pub artifact_store: Option<Arc<dyn ToolArtifactStorePort>>,
    /// `contextSourcePort`.
    pub context_source_port: Option<Arc<dyn ContextSourcePort>>,
    /// Injected only by the protocol host; the plain CLI does not load the built-in visualize
    /// skill.
    pub include_visualize: Option<bool>,
    /// `skillPort`.
    pub skill_port: Option<Arc<dyn SkillPort>>,
    /// `mcpPort`.
    pub mcp_port: Option<Arc<dyn McpPort>>,
    /// The host gives a lease per app; the app owns the port it produces.
    pub mcp_port_factory: Option<McpPortFactory>,
    /// `permissionBroker`.
    pub permission_broker: Option<Arc<dyn PermissionBrokerPort>>,
    /// `eventSink`.
    pub event_sink: Option<Arc<dyn SessionEventSink>>,
    /// `onOffPeakLifecycleEvent`.
    pub on_off_peak_lifecycle_event: Option<OffPeakLifecycleCallback>,
    /// `env` (required here: the original falls back to `process.env`).
    pub env: EnvRecord,
    /// `platform`.
    pub platform: Option<String>,
    /// `projectConfigPath`.
    pub project_config_path: Option<String>,
    /// `skipUserConfig`.
    pub skip_user_config: Option<bool>,
    /// `userConfigPath`.
    pub user_config_path: Option<String>,
    /// `uiDetectedLocale`: absent is `None`, and `null` is `Some(None)`, a host that detected
    /// nothing. Only an absent one lets the environment decide.
    pub ui_detected_locale: Option<Option<String>>,
    /// `uiLocale`.
    pub ui_locale: Option<UiLocale>,
    /// `onWorkflowEvent`.
    pub on_workflow_event: Option<WorkflowEventSink>,
    /// `automationPort`.
    pub automation_port: Option<Arc<dyn AutomationPort>>,
    /// `offPeakPort`.
    pub off_peak_port: Option<Arc<dyn OffPeakPort>>,
    /// `topicResourcePort`.
    pub topic_resource_port: Option<Arc<dyn TopicResourcePort>>,
    /// Resolved once, at the first real execution for the user or the fallback of a cold
    /// resume; the app lifecycle caches it from then on.
    pub resolve_initial_bash_shell_selection: Option<ResolveInitialBashShellSelection>,
    /// Trusted embedder policy; workspace and project files cannot populate this field.
    pub workspace_hook_policy: Option<WorkspaceHookPolicy>,
    /// The provider owned by the protocol host, shared by the session runtime and the pretrust
    /// of the settings without a session.
    pub workspace_hook_policy_provider: Option<Arc<dyn WorkspaceHookPolicyProvider>>,
    /// Rollout gate; false keeps project hooks hard-blocked and reads no trust records.
    pub workspace_hook_trust_enabled: Option<bool>,
    /// Presence means this owner host supports the dedicated workspace hook review route.
    pub workspace_hook_review_host: Option<WorkspaceHookReviewHostContext>,
}

impl ZCodeAppOptions {
    /// The options that hold the two required members only; every other member is absent.
    pub fn new(provider_registry: Arc<dyn ProviderRegistryModelSource>, env: EnvRecord) -> Self {
        Self {
            model_selection_mode: None,
            additional_directories: None,
            session_id: None,
            resume: None,
            version: None,
            trace_context: None,
            runtime_config: None,
            source_title: None,
            read_subagent_runtime_config: None,
            event_store: None,
            session_store: None,
            session_mailbox_port: None,
            input_history_store: None,
            model_adapter: None,
            provider_registry,
            resolve_effective_model_selection: None,
            configured_default_model_selection: None,
            model_io_full_retention_enabled: None,
            telemetry_owner: None,
            provider_endpoint_routing_port: None,
            provider_runtime_headers_port: None,
            logger_factory: None,
            official_plugin_roots: None,
            plugin_storage_root: None,
            execution_port: None,
            on_tool_exec_resource: None,
            browser_control_port: None,
            node_repl_browser_broker: None,
            file_system_port: None,
            http_client_port: None,
            image_processor_port: None,
            pdf_document_port: None,
            artifact_store: None,
            context_source_port: None,
            include_visualize: None,
            skill_port: None,
            mcp_port: None,
            mcp_port_factory: None,
            permission_broker: None,
            event_sink: None,
            on_off_peak_lifecycle_event: None,
            env,
            platform: None,
            project_config_path: None,
            skip_user_config: None,
            user_config_path: None,
            ui_detected_locale: None,
            ui_locale: None,
            on_workflow_event: None,
            automation_port: None,
            off_peak_port: None,
            topic_resource_port: None,
            resolve_initial_bash_shell_selection: None,
            workspace_hook_policy: None,
            workspace_hook_policy_provider: None,
            workspace_hook_trust_enabled: None,
            workspace_hook_review_host: None,
        }
    }
}

/// `SubmitPromptOptionsBase & TurnBackgroundAttribution`.
#[derive(Clone, Default)]
pub struct SubmitPromptOptions {
    /// `traceContext`.
    pub trace_context: Option<TraceContext>,
    /// `abortSignal`.
    pub abort_signal: Option<CancelToken>,
    /// `inputId`.
    pub input_id: Option<String>,
    /// `queryId`.
    pub query_id: Option<QueryId>,
    /// `intent`.
    pub intent: Option<TurnInputIntentMetadata>,
    /// `sharedContextRefs`.
    pub shared_context_refs: Option<Vec<SharedContextRef>>,
    /// `onEvent`.
    pub on_event: Option<SessionEventCallback>,
    /// Internal admission observation point: the runtime sink saw TurnStarted; it does not
    /// mean the projection was applied.
    pub on_turn_started_observed: Option<SessionEventCallback>,
    /// Removed from the provider tool list for the current turn only.
    pub tool_disallowlist: Option<Vec<String>>,
    /// Provider-only IAB environment state the app gives read-only; never in the transcript.
    pub browser_ambient_context: Option<BrowserAmbientContext>,
    /// A one-execution constraint of the standard selection; never persisted.
    pub model_execution: Option<ModelExecutionContext>,
    /// `automationId` (`TurnBackgroundAttribution`).
    pub automation_id: Option<String>,
    /// `offPeakTaskId` (`TurnBackgroundAttribution`).
    pub off_peak_task_id: Option<String>,
    /// `offPeakRunType` (`TurnBackgroundAttribution`).
    pub off_peak_run_type: Option<OffPeakRunType>,
}

impl CliPreparableInput for SubmitPromptOptions {
    fn input_id(&self) -> Option<&str> {
        self.input_id.as_deref()
    }
    fn set_input_id(&mut self, input_id: String) {
        self.input_id = Some(input_id);
    }
    fn intent(&self) -> Option<&TurnInputIntentMetadata> {
        self.intent.as_ref()
    }
    fn set_intent(&mut self, intent: TurnInputIntentMetadata) {
        self.intent = Some(intent);
    }
    fn has_model_execution(&self) -> bool {
        self.model_execution.is_some()
    }
    fn off_peak_task_id(&self) -> Option<&str> {
        self.off_peak_task_id.as_deref()
    }
    fn automation_id(&self) -> Option<&str> {
        self.automation_id.as_deref()
    }
}

/// `Pick<SubmitPromptOptions, "abortSignal" | "traceContext">`.
#[derive(Clone, Default)]
pub struct PromptBoundaryOptions {
    /// `abortSignal`.
    pub abort_signal: Option<CancelToken>,
    /// `traceContext`.
    pub trace_context: Option<TraceContext>,
}

/// `PrepareUserExecutionBoundary`.
pub type PrepareUserExecutionBoundary =
    Arc<dyn Fn(Option<&PromptBoundaryOptions>) -> Result<(), RuntimeError> + Send + Sync>;

/// `SteerTurnOptions`.
#[derive(Clone, Default)]
pub struct SteerTurnOptions {
    /// `inputId`.
    pub input_id: Option<String>,
    /// `queryId`.
    pub query_id: Option<QueryId>,
    /// `expectedTurnId`.
    pub expected_turn_id: Option<TurnId>,
    /// `commandKind`.
    pub command_kind: Option<TurnSteerCommandKind>,
    /// Delivery: queue starts a new turn when consumed, guide goes inline into the current
    /// turn. Absent means queue.
    pub delivery: Option<TurnSteerDeliveryMode>,
    /// `intent`.
    pub intent: Option<TurnInputIntentMetadata>,
    /// `attachments`.
    pub attachments: Option<Vec<TurnAttachment>>,
    /// Tool names hidden from the provider when the queued or guide input is consumed.
    pub tool_disallowlist: Option<Vec<String>>,
    /// `onEvent`.
    pub on_event: Option<SessionEventCallback>,
    /// `traceContext`.
    pub trace_context: Option<TraceContext>,
}

impl CliPreparableInput for SteerTurnOptions {
    fn input_id(&self) -> Option<&str> {
        self.input_id.as_deref()
    }
    fn set_input_id(&mut self, input_id: String) {
        self.input_id = Some(input_id);
    }
    fn intent(&self) -> Option<&TurnInputIntentMetadata> {
        self.intent.as_ref()
    }
    fn set_intent(&mut self, intent: TurnInputIntentMetadata) {
        self.intent = Some(intent);
    }
    fn has_model_execution(&self) -> bool {
        false
    }
    fn off_peak_task_id(&self) -> Option<&str> {
        None
    }
    fn automation_id(&self) -> Option<&str> {
        None
    }
}

/// `SendInputOptions`.
#[derive(Clone, Default)]
pub struct SendInputOptions {
    /// The options shared with `submitPrompt`.
    pub base: SubmitPromptOptions,
    /// The presentation marker chosen by the trusted consumer entry; it changes neither the
    /// user content nor the scheduling.
    pub input_presentation: Option<RuntimeInputPresentation>,
    /// `delivery`.
    pub delivery: Option<InputDelivery>,
    /// The product guide or queue intent of sendText; core admission still decides busy.
    pub queue_delivery: Option<PromptAdmissionQueueDelivery>,
    /// Input that must wait for its own turn stays queued even when the session is idle.
    pub require_queue: Option<bool>,
    /// `requireIdle`.
    pub require_idle: Option<bool>,
    /// `expectedTurnId`.
    pub expected_turn_id: Option<TurnId>,
    /// `commandKind`.
    pub command_kind: Option<TurnSteerCommandKind>,
}

impl CliPreparableInput for SendInputOptions {
    fn input_id(&self) -> Option<&str> {
        self.base.input_id()
    }
    fn set_input_id(&mut self, input_id: String) {
        self.base.set_input_id(input_id);
    }
    fn intent(&self) -> Option<&TurnInputIntentMetadata> {
        self.base.intent()
    }
    fn set_intent(&mut self, intent: TurnInputIntentMetadata) {
        self.base.set_intent(intent);
    }
    fn has_model_execution(&self) -> bool {
        self.base.has_model_execution()
    }
    fn off_peak_task_id(&self) -> Option<&str> {
        self.base.off_peak_task_id()
    }
    fn automation_id(&self) -> Option<&str> {
        self.base.automation_id()
    }
}

/// `UserPromptInput`.
#[derive(Debug, Clone, PartialEq)]
pub struct UserPromptInput {
    /// `text`.
    pub text: String,
    /// `attachments`.
    pub attachments: Option<Vec<TurnAttachment>>,
}

/// `PromptInput = string | UserPromptInput`.
#[derive(Debug, Clone, PartialEq)]
pub enum PromptInput {
    /// A plain string.
    Text(String),
    /// Text with attachments.
    User(UserPromptInput),
}

/// `SendInputResult`.
pub enum SendInputResult {
    /// `kind: "started_turn"`: core finished admission; `completion` only serves lifecycle
    /// cleanup, it is not the ACK boundary.
    StartedTurn {
        /// `completion`.
        completion: Deferred<Result<TurnResult, RuntimeError>>,
        /// `turnId`.
        turn_id: TurnId,
    },
    /// A `TurnSteerResult`.
    Steer(TurnSteerResult),
}

/// `ResumeOptions`.
#[derive(Clone, Default)]
pub struct ResumeOptions {
    /// `abortSignal`.
    pub abort_signal: Option<CancelToken>,
    /// `traceContext`.
    pub trace_context: Option<TraceContext>,
    /// `onEvent`.
    pub on_event: Option<SessionEventCallback>,
    /// The call-level materialized result of one cold resume; never cached for the app
    /// lifecycle.
    pub persisted_messages: Option<Vec<MessageWithParts>>,
}

/// `SetLocaleResult`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SetLocaleResult {
    /// `configPath`.
    pub config_path: String,
    /// `locale`.
    pub locale: SupportedLocale,
    /// `previousLocale`.
    pub previous_locale: SupportedLocale,
    /// `requestedLocale`.
    pub requested_locale: UiLocale,
    /// `traceId`.
    pub trace_id: String,
}

/// `RespondWorkspaceHookReviewInput`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RespondWorkspaceHookReviewInput {
    /// The review the answer is addressed to.
    pub target: WorkspaceHookReviewTarget,
    /// `decision`.
    pub decision: WorkspaceHookReviewDecision,
}

/// `ToggleWorkspaceHookReviewItemInput`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ToggleWorkspaceHookReviewItemInput {
    /// The review the item belongs to.
    pub target: WorkspaceHookReviewTarget,
    /// `reviewItemId`.
    pub review_item_id: String,
    /// `enabled`.
    pub enabled: bool,
}

/// `RevokeWorkspaceHookTrustInput`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RevokeWorkspaceHookTrustInput {
    /// Items of a review.
    Review {
        /// The review.
        target: WorkspaceHookReviewTarget,
        /// `reviewItemIds`.
        review_item_ids: Vec<String>,
    },
    /// Declarations of the current snapshot, without a review.
    Current(WorkspaceHookTrustRevokeTarget),
}

/// `WorkspaceHookReviewCommandResult & { request?: unknown }`.
#[derive(Debug, Clone, PartialEq)]
pub struct ToggleWorkspaceHookReviewItemResult {
    /// The result of the command.
    pub result: WorkspaceHookReviewCommandResult,
    /// `request`.
    pub request: Option<Value>,
}

/// Which attachment of the conversation is meant.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PromptAttachmentInput {
    /// `ref`.
    pub ref_: String,
    /// `mime`.
    pub mime: String,
    /// `messageId`.
    pub message_id: Option<String>,
    /// `attachmentIndex`.
    pub attachment_index: Option<usize>,
}

/// What `readPromptAttachment` answers.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PromptAttachmentContent {
    /// `bytes`.
    pub bytes: Vec<u8>,
    /// `mediaType`.
    pub media_type: String,
}

/// What `statPromptAttachment` answers.
#[derive(Debug, Clone, PartialEq)]
pub struct PromptAttachmentStat {
    /// `totalBytes`.
    pub total_bytes: i64,
    /// `mediaType`.
    pub media_type: String,
    /// `mtimeMs`.
    pub mtime_ms: Option<f64>,
}

/// What `resolvePromptAttachmentPreviewSource` answers.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PromptAttachmentPreviewSource {
    /// `kind: "local_path"`.
    LocalPath {
        /// `path`.
        path: String,
        /// `mediaType`.
        media_type: String,
    },
    /// `kind: "chunked"`.
    Chunked,
}

/// The input of `runWorkflowScript`.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct RunWorkflowScriptInput {
    /// `args`.
    pub args: Option<Value>,
    /// `resumeFromRunId`.
    pub resume_from_run_id: Option<String>,
    /// `scriptPath`.
    pub script_path: String,
}

/// `Promise<ExpertWorkflowCommandResult>`.
pub type WorkflowCommandOutcome = Result<ExpertWorkflowCommandResult, RuntimeError>;

/// `ZCodeApp`, in the original's order; see the module header for the optional members.
pub trait ZCodeApp: Send + Sync {
    /// `sessionId`.
    fn session_id(&self) -> &SessionId;
    /// The directories given to this instance, only inherited by derived sessions; a cold
    /// resume has the host resolve them again.
    fn additional_directories(&self) -> Option<&[String]>;
    /// `traceId`.
    fn trace_id(&self) -> &str;
    /// `runtime`.
    fn runtime(&self) -> &Arc<AgentRuntime>;
    /// `respondWorkspaceHookReview(input)`.
    fn respond_workspace_hook_review(
        &self,
        input: &RespondWorkspaceHookReviewInput,
    ) -> Result<WorkspaceHookReviewCommandResult, RuntimeError>;
    /// `toggleWorkspaceHookReviewItem(input)`.
    fn toggle_workspace_hook_review_item(
        &self,
        input: &ToggleWorkspaceHookReviewItemInput,
    ) -> Result<ToggleWorkspaceHookReviewItemResult, RuntimeError>;
    /// `revokeWorkspaceHookTrust(input)`.
    fn revoke_workspace_hook_trust(
        &self,
        input: &RevokeWorkspaceHookTrustInput,
    ) -> Result<WorkspaceHookReviewCommandResult, RuntimeError>;
    /// Soft gate: opens a review flow on demand; a safe no-op without a pending item.
    fn request_workspace_hook_review(
        &self,
        workspace_identity: &str,
        bundle_digest: &str,
    ) -> Result<WorkspaceHookReviewCommandResult, RuntimeError>;
    /// The coordinator of a session loads the trust store once, when it is created. After the
    /// settings granted trust without a task, the server calls this for each session of the
    /// workspace: it reloads the file and sends the admission state again, else a trusted hook
    /// stays refused and the banner stays.
    fn reload_workspace_hook_trust(&self) -> Result<(), RuntimeError>;
    /// `close()`.
    fn close(&self);
    /// `getMode()`.
    fn get_mode(&self) -> CollaborationMode;
    /// `getModel()`.
    fn get_model(&self) -> String;
    /// Reads the current model of the registry without listing the whole catalog.
    fn get_current_model_option(&self) -> Option<ZCodeModelOption>;
    /// Registry metadata only: the options need not be complete and no model is bound.
    fn get_model_option(&self, selection: &ModelSelection) -> Option<ZCodeModelOption>;
    /// `getLocale()`.
    fn get_locale(&self) -> SupportedLocale;
    /// `getTheme()`.
    fn get_theme(&self) -> UiThemePreference;
    /// `getDefaultThoughtLevel()`.
    fn get_default_thought_level(&self) -> Option<String>;
    /// `getThoughtLevel()`.
    fn get_thought_level(&self) -> Option<String>;
    /// `loadSessionTranscript()`.
    fn load_session_transcript(&self) -> Result<Vec<SessionTranscriptMessage>, RuntimeError>;
    /// `readSubagents({ endedCursor?, endedLimit? })`.
    fn read_subagents(
        &self,
        ended_cursor: Option<&str>,
        ended_limit: Option<i64>,
    ) -> Result<ZCodeSessionSubagentsResult, PortError>;
    /// `readSubagentTranscript(childSessionId)`.
    fn read_subagent_transcript(
        &self,
        child_session_id: &str,
    ) -> Result<SubagentTranscriptSnapshot, PortError>;
    /// `readTodos()`.
    fn read_todos(&self) -> Result<Vec<TodoItem>, RuntimeError>;
    /// `readTarget()`.
    fn read_target(&self) -> Result<Option<SessionGoal>, RuntimeError>;
    /// `setCustomSessionTitle({ title, traceContext? })`.
    fn set_custom_session_title(
        &self,
        title: String,
        trace_context: Option<TraceContext>,
    ) -> Result<(), RuntimeError>;
    /// `readToolResultArtifact(uri)`.
    fn read_tool_result_artifact(&self, uri: &str) -> Result<ToolArtifactReadResult, RuntimeError>;
    /// Stores the whole binary content in the artifact store of the session once the chunk
    /// transaction is committed; the answer is `ref`.
    fn write_prompt_attachment(
        &self,
        file_name: &str,
        mime: &str,
        bytes: &[u8],
    ) -> Result<String, RuntimeError>;
    /// The preview of a sent image or video: reads the artifact or the real path inside the
    /// runtime that owns the session.
    fn read_prompt_attachment(
        &self,
        input: &PromptAttachmentInput,
        max_bytes: i64,
    ) -> Result<PromptAttachmentContent, RuntimeError>;
    /// The selection of a share reads the metadata of an attachment only, never its content.
    fn stat_prompt_attachment(
        &self,
        input: &PromptAttachmentInput,
    ) -> Result<PromptAttachmentStat, RuntimeError>;
    /// A sent video on the local desktop: a local source to play, the artifact first; else the
    /// read by chunks stays.
    fn resolve_prompt_attachment_preview_source(
        &self,
        input: &PromptAttachmentInput,
    ) -> Result<PromptAttachmentPreviewSource, RuntimeError>;
    /// `setTarget(input)`.
    fn set_target(&self, input: SetTargetOptions) -> Result<SessionGoal, RuntimeError>;
    /// `updateTargetStatus(status)`.
    fn update_target_status(&self, status: GoalStatus)
    -> Result<Option<SessionGoal>, RuntimeError>;
    /// `clearTarget()`.
    fn clear_target(&self) -> Result<bool, RuntimeError>;
    /// `continueActiveTarget(options?)`.
    fn continue_active_target(
        &self,
        options: Option<SubmitPromptOptions>,
    ) -> Result<Option<TurnResult>, RuntimeError>;
    /// `recordInputHistory(input, kind?)`.
    fn record_input_history(
        &self,
        input: &PromptInput,
        kind: Option<InputHistoryKind>,
    ) -> Option<InputHistoryEntry>;
    /// `recallPreviousInputHistory(skip?)`.
    fn recall_previous_input_history(
        &self,
        skip: Option<i64>,
    ) -> Result<Option<InputHistoryEntry>, RuntimeError>;
    /// `listModels()`.
    fn list_models(&self) -> Vec<ZCodeModelOption>;
    /// `listThoughtLevels()`.
    fn list_thought_levels(&self) -> Vec<String>;
    /// `listPlugins()`.
    fn list_plugins(&self) -> Result<PluginLoadOutcome, PluginError>;
    /// `setPluginEnabled(plugin, enabled)`.
    fn set_plugin_enabled(
        &self,
        plugin: &str,
        enabled: bool,
    ) -> Result<ZCodePluginSetResult, PluginError>;
    /// `uninstallPlugin(plugin)`.
    fn uninstall_plugin(&self, plugin: &str) -> Result<ZCodePluginUninstallResult, PluginError>;
    /// The plugin identities frozen for the session: built once from the plugins of the start,
    /// read only from then on; `plugins/referenceCatalog` with a session id answers from it.
    fn get_plugin_reference_catalog(&self) -> &PluginReferenceCatalog;
    /// The skills the runtime of this session discovered; a cold resume builds a new runtime,
    /// which discovers them again.
    fn get_skill_catalog(&self) -> Result<SkillLoadOutcome, RuntimeError>;
    /// `listMcpServers()`.
    fn list_mcp_servers(&self) -> Result<JsRecord<McpServerStatus>, RuntimeError>;
    /// `connectMcpServer(name)`.
    fn connect_mcp_server(
        &self,
        name: &str,
        cancel: &CancelToken,
    ) -> Result<McpServerStatus, RuntimeError>;
    /// A plugin page reads a resource through the MCP port of the session; the ownership is
    /// checked in the mcp-ui handler, not here again.
    fn read_mcp_resource(
        &self,
        server_name: &str,
        uri: &str,
        cancel: &CancelToken,
    ) -> Result<McpReadResourceResult, RuntimeError>;
    /// `onMcpAppConnectionInvalidated(serverName, listener)`.
    fn on_mcp_app_connection_invalidated(
        &self,
        server_name: &str,
        listener: McpAppConnectionListener,
    ) -> Result<Option<McpUnsubscribe>, RuntimeError>;
    /// `getMcpAppConnectionSnapshot(serverName)`.
    fn get_mcp_app_connection_snapshot(
        &self,
        server_name: &str,
    ) -> Result<Option<McpAppConnection>, RuntimeError>;
    /// `waitForMcpAppConnection(serverName)`.
    fn wait_for_mcp_app_connection(
        &self,
        server_name: &str,
        cancel: &CancelToken,
    ) -> Result<Option<McpAppConnection>, RuntimeError>;
    /// `callMcpToolForUi(serverName, toolName, args, options?)`.
    fn call_mcp_tool_for_ui(
        &self,
        server_name: &str,
        tool_name: &str,
        arguments: Option<Map<String, Value>>,
        cancel: &CancelToken,
    ) -> Result<McpToolCallResult, RuntimeError>;
    /// The visibility the descriptor of `tools/list` gives; `None` when there is no such tool.
    /// The mcp-ui refuses with it a page's call of a tool for the model only.
    fn get_mcp_tool_visibility(
        &self,
        server_name: &str,
        tool_name: &str,
    ) -> Result<Option<Vec<McpAppsToolVisibility>>, RuntimeError>;
    /// Replaces all tools the app provided to this session and drops the tool cache, so that
    /// the next model request sees them. A definition named like another tool is skipped; the
    /// answer holds the names registered for the model.
    fn replace_mcp_app_provided_tools(
        &self,
        definitions: Vec<McpAppProvidedToolDefinition>,
        execute: McpAppProvidedToolExecutor,
    ) -> Vec<String>;
    /// `resources/list` for a page.
    fn list_mcp_resources_for_ui(
        &self,
        server_name: &str,
        cursor: Option<&str>,
        cancel: &CancelToken,
    ) -> Result<McpListResourcesResult, RuntimeError>;
    /// `resources/templates/list` for a page.
    fn list_mcp_resource_templates_for_ui(
        &self,
        server_name: &str,
        cursor: Option<&str>,
        cancel: &CancelToken,
    ) -> Result<McpListResourceTemplatesResult, RuntimeError>;
    /// A page's subscription; the caller says who subscribes.
    fn subscribe_mcp_resource_for_ui(
        &self,
        server_name: &str,
        uri: &str,
        subscriber_key: &str,
        cancel: &CancelToken,
    ) -> Result<(), RuntimeError>;
    /// `unsubscribeMcpResourceForUi(serverName, uri, subscriberKey, options?)`.
    fn unsubscribe_mcp_resource_for_ui(
        &self,
        server_name: &str,
        uri: &str,
        subscriber_key: &str,
        cancel: &CancelToken,
    ) -> Result<(), RuntimeError>;
    /// The session closes: removes every subscription whose key starts with the prefix.
    fn unsubscribe_mcp_resources_for_ui(
        &self,
        subscriber_key_prefix: &str,
    ) -> Result<i64, RuntimeError>;
    /// `resources/read` for a page: the port of `read_mcp_resource`, with an entry of its own
    /// for auditing and rate limits.
    fn read_mcp_resource_for_ui(
        &self,
        server_name: &str,
        uri: &str,
        cancel: &CancelToken,
    ) -> Result<McpReadResourceResult, RuntimeError>;
    /// `readBackgroundBashOutput(workId, sessionId?)`.
    fn read_background_bash_output(
        &self,
        work_id: &str,
        session_id: Option<&SessionId>,
    ) -> Result<BackgroundBashOutputResult, RuntimeError>;
    /// `cancelBackgroundTask(taskId, options?)`.
    fn cancel_background_task(
        &self,
        task_id: &str,
        trace_context: Option<TraceContext>,
    ) -> Result<BackgroundTaskCancelResult, RuntimeError>;
    /// One page of the event log of a workflow run; `None` when the session has no workflow
    /// journal ("no events" and "no such ability" are different answers). The cursor is the
    /// sequence of the journal; one beyond the end gives an empty page.
    fn list_dynamic_workflow_run_events(
        &self,
        run_id: &str,
        page: &DynamicWorkflowRunEventPage,
    ) -> Option<Result<DynamicWorkflowRunEventsResult, PortError>> {
        let _ = (run_id, page);
        None
    }
    /// Resumes a workflow run and tracks it again: without the tracking it could not be
    /// cancelled, its end would not be reported and the session would count as idle. A failure
    /// the caller can expect is a reason in the result, not an error.
    fn resume_workflow_run(
        &self,
        work_id: &str,
        name: Option<&str>,
    ) -> Option<Result<DynamicWorkflowRunResumeResult, RuntimeError>> {
        let _ = (work_id, name);
        None
    }
    /// Starts a saved workflow without a turn of the model and without the confirmation window:
    /// the user's click is the consent. A failure before the start leaves nothing persisted, so
    /// the caller can delete the empty session.
    fn start_saved_workflow(
        &self,
        name: &str,
        scope: Option<SavedWorkflowScope>,
        args: Option<Map<String, Value>>,
    ) -> Option<Result<StartSavedWorkflowRunResult, RuntimeError>> {
        let _ = (name, scope, args);
        None
    }
    /// Changes the subagent model and the concurrency limit of a run: a new run of the same
    /// script, without a turn of the model. `input.trace_context` is not read here. Every
    /// refusal happens before anything is stopped or created.
    fn amend_workflow_run_settings(
        &self,
        input: AmendWorkflowRunSettingsInput,
    ) -> Option<Result<AmendWorkflowRunSettingsResult, RuntimeError>> {
        let _ = input;
        None
    }
    /// The workflow runs of the session, for the time after a restart; empty when the journal
    /// cannot list them.
    fn list_dynamic_workflow_runs(
        &self,
        limit: Option<i64>,
    ) -> Option<Result<Vec<DynamicWorkflowRunSessionSummary>, PortError>> {
        let _ = limit;
        None
    }
    /// The cold replay: the runs of this session outside `exclude_run_ids`, from the journal as
    /// progress payloads for the reducer of the live events.
    fn replay_dynamic_workflow_runs(
        &self,
        exclude_run_ids: &HashSet<String>,
    ) -> Option<Result<Vec<DynamicWorkflowRunProgressPayload>, PortError>> {
        let _ = exclude_run_ids;
        None
    }
    /// What the script of a run published for the user (not the return value of the script);
    /// the inner `None` is an unknown run. This member and the two that follow are present or
    /// absent together.
    fn list_dynamic_workflow_run_artifacts(
        &self,
        run_id: &str,
    ) -> Option<Result<Option<Vec<DynamicWorkflowRunArtifact>>, PortError>> {
        let _ = run_id;
        None
    }
    /// One page of the report entries of an artifact, after a sequence of the journal; the
    /// limits of the page are kept exactly.
    fn list_dynamic_workflow_run_artifact_items(
        &self,
        run_id: &str,
        artifact_id: &str,
        page: &DynamicWorkflowRunArtifactItemPage,
    ) -> Option<Result<DynamicWorkflowRunArtifactItemsResult, PortError>> {
        let _ = (run_id, artifact_id, page);
        None
    }
    /// All bytes of one version of an artifact. The port checks the owner of the run and reads
    /// the address of the journal's row: an id of the caller never becomes a path.
    fn read_dynamic_workflow_run_artifact(
        &self,
        run_id: &str,
        artifact_id: &str,
        version: i64,
    ) -> Option<Result<Option<DynamicWorkflowRunArtifactBytes>, PortError>> {
        let _ = (run_id, artifact_id, version);
        None
    }
    /// The workspace steps of a run (files, git, commands); the inner `None` is a run that is
    /// unknown or of another session. Present or absent together with the next member.
    fn list_dynamic_workflow_run_workspace_nodes(
        &self,
        run_id: &str,
    ) -> Option<Result<Option<Vec<DynamicWorkflowRunWorkspaceNode>>, PortError>> {
        let _ = run_id;
        None
    }
    /// The bounded text of one workspace step.
    fn read_dynamic_workflow_run_node_result(
        &self,
        run_id: &str,
        site_id: &str,
        ordinal: i64,
        query: &DynamicWorkflowRunWorkspaceNodeResultQuery,
    ) -> Option<Result<Option<DynamicWorkflowRunWorkspaceNodeResult>, PortError>> {
        let _ = (run_id, site_id, ordinal, query);
        None
    }
    /// `disconnectMcpServer(name)`.
    fn disconnect_mcp_server(&self, name: &str) -> Result<Option<McpServerStatus>, RuntimeError>;
    /// `listCheckpoints(options?)`.
    fn list_checkpoints(
        &self,
        options: Option<ListWorkspaceCheckpointsOptions>,
    ) -> Result<Vec<WorkspaceCheckpointSummary>, RuntimeError>;
    /// `forkFromCheckpoint(options?)`.
    fn fork_from_checkpoint(
        &self,
        target_checkpoint_id: Option<String>,
        target_message_id: Option<MessageId>,
        trace_context: Option<TraceContext>,
    ) -> Result<WorkspaceForkResult, RuntimeError>;
    /// `sampleModel(input, options)`.
    fn sample_model(
        &self,
        input: SampleModelInput,
        options: SampleModelOptions,
    ) -> Result<McpAppsSamplingResult, RuntimeError>;
    /// `generateWorkspaceText(input, options?)`.
    fn generate_workspace_text(
        &self,
        input: WorkspaceGenerateTextInput,
        options: WorkspaceModelCallOptions,
    ) -> Result<WorkspaceGenerateTextResult, RuntimeError>;
    /// `testModelConnectivity(input, options?)`.
    fn test_model_connectivity(
        &self,
        input: ModelConnectivityTestInput,
        options: WorkspaceModelCallOptions,
    ) -> Result<(), RuntimeError>;
    /// `expertWorkflowStatus(options?)`.
    fn expert_workflow_status(&self, options: &WorkflowOptions) -> WorkflowCommandOutcome;
    /// `workflowStatus(options?)`.
    fn workflow_status(&self, options: &WorkflowOptions) -> WorkflowCommandOutcome;
    /// `validateWorkflowScript({ scriptPath })`. The token is the port's: the original's call
    /// takes no signal.
    fn validate_workflow_script(
        &self,
        script_path: &str,
        cancel: &CancelToken,
    ) -> WorkflowCommandOutcome;
    /// `runWorkflowScript(input, options?)`.
    fn run_workflow_script(
        &self,
        input: &RunWorkflowScriptInput,
        options: Option<&SubmitPromptOptions>,
    ) -> WorkflowCommandOutcome;
    /// `resumeWorkflowScript({ runId }, options?)`.
    fn resume_workflow_script(
        &self,
        run_id: &str,
        options: Option<&SubmitPromptOptions>,
    ) -> WorkflowCommandOutcome;
    /// `scriptWorkflowStatus({ runId? })`.
    fn script_workflow_status(&self, run_id: Option<&str>) -> WorkflowCommandOutcome;
    /// `listScriptWorkflows({ limit? })`.
    fn list_script_workflows(&self, limit: Option<i64>) -> WorkflowCommandOutcome;
    /// `retryWorkflow(options?)`.
    fn retry_workflow(&self, options: &WorkflowRetryOptions) -> WorkflowCommandOutcome;
    /// `listExpertWorkflows(options?)`.
    fn list_expert_workflows(
        &self,
        options: &WorkflowOptions,
    ) -> Result<Vec<WorkflowRunListItem>, RuntimeError>;
    /// `listWorkflows(options?)`.
    fn list_workflows(
        &self,
        options: &WorkflowOptions,
    ) -> Result<Vec<WorkflowRunListItem>, RuntimeError>;
    /// `readExpertWorkflowEvents(options)`.
    fn read_expert_workflow_events(
        &self,
        run_id: &str,
        limit: Option<i64>,
        abort_signal: Option<&CancelToken>,
    ) -> Result<Vec<WorkflowEvent>, RuntimeError>;
    /// `readWorkflowEvents(options)`.
    fn read_workflow_events(
        &self,
        run_id: &str,
        limit: Option<i64>,
        abort_signal: Option<&CancelToken>,
    ) -> Result<Vec<WorkflowEvent>, RuntimeError>;
    /// `resume(options?)`.
    fn resume(&self, options: Option<ResumeOptions>) -> Result<ResumeSessionResult, RuntimeError>;
    /// `resumeExpertWorkflow(options?)`.
    fn resume_expert_workflow(&self, options: &WorkflowOptions) -> WorkflowCommandOutcome;
    /// `resumeWorkflow(options?)`.
    fn resume_workflow(&self, options: &WorkflowOptions) -> WorkflowCommandOutcome;
    /// `sendInput(input, options?)`.
    fn send_input(
        &self,
        input: &PromptInput,
        options: Option<SendInputOptions>,
    ) -> Result<SendInputResult, RuntimeError>;
    /// `setMode(mode)`.
    fn set_mode(&self, mode: CollaborationMode) -> Result<SetModeResult, RuntimeError>;
    /// `setModelIoFullRetentionEnabled(enabled)`.
    fn set_model_io_full_retention_enabled(&self, enabled: bool);
    /// `setModel(modelId, { transient? })`: `transient` changes the running state only; it
    /// writes no selection and reports no change of the model.
    fn set_model(
        &self,
        request: &ModelRequest,
        transient: bool,
    ) -> Result<SetModelResult, RuntimeError>;
    /// `setThoughtLevel(level)`.
    fn set_thought_level(&self, level: &str) -> Result<SetThoughtLevelResult, RuntimeError>;
    /// `setLocale(locale)`.
    fn set_locale(&self, locale: UiLocale) -> Result<SetLocaleResult, RuntimeError>;
    /// `stopExpertWorkflow(options?)`.
    fn stop_expert_workflow(&self, options: &WorkflowOptions) -> WorkflowCommandOutcome;
    /// `stopWorkflow(options?)`.
    fn stop_workflow(&self, options: &WorkflowOptions) -> WorkflowCommandOutcome;
    /// `runExpertWorkflowBackground(input, options?)`.
    fn run_expert_workflow_background(
        &self,
        input: &WorkflowStartInput,
        options: &WorkflowOptions,
    ) -> WorkflowCommandOutcome;
    /// `runWorkflowBackground(input, options?)`.
    fn run_workflow_background(
        &self,
        input: &WorkflowStartInput,
        options: &WorkflowOptions,
    ) -> WorkflowCommandOutcome;
    /// Busy without an active turn that can be steered (compaction, the goal verifier, the
    /// goal continuation): ordinary input is recorded as queued first, so that it does not
    /// disappear from the composer.
    fn enqueue_deferred_input(
        &self,
        input: &str,
        options: Option<SteerTurnOptions>,
    ) -> Result<TurnSteerResult, RuntimeError>;
    /// `steerTurn(input, options?)`.
    fn steer_turn(
        &self,
        input: &str,
        options: Option<SteerTurnOptions>,
    ) -> Result<TurnSteerResult, RuntimeError>;
    /// Removes one queued input; the answer says whether it was there.
    fn remove_queue_item(
        &self,
        pending_input_id: &str,
        options: Option<RemoveQueueItemOptions>,
    ) -> Result<bool, RuntimeError>;
    /// Once an item is reserved, the ordinary drain and the removal must not consume it.
    fn reserve_queue_item(
        &self,
        pending_input_id: &str,
        reservation_id: &str,
        trace_context: Option<&TraceContext>,
    ) -> Result<bool, RuntimeError>;
    /// `markQueueItemPromoting(pendingInputId, reservationId, options?)`.
    fn mark_queue_item_promoting(
        &self,
        pending_input_id: &str,
        reservation_id: &str,
        trace_context: Option<&TraceContext>,
    ) -> Result<bool, RuntimeError>;
    /// `releaseQueueItemReservation(pendingInputId, reservationId, options?)`.
    fn release_queue_item_reservation(
        &self,
        pending_input_id: &str,
        reservation_id: &str,
        trace_context: Option<&TraceContext>,
    ) -> Result<bool, RuntimeError>;
    /// Replaces the text of a queued input, which keeps its place.
    fn edit_queue_item(
        &self,
        pending_input_id: &str,
        new_text: &str,
        trace_context: Option<&TraceContext>,
    ) -> Result<bool, RuntimeError>;
    /// Moves a queued input before another one; `None` is the end of the queue.
    fn reorder_queue_item(
        &self,
        pending_input_id: &str,
        before_pending_input_id: Option<&str>,
        trace_context: Option<&TraceContext>,
    ) -> Result<bool, RuntimeError>;
    /// Empties the queue; the answer is the number of inputs dropped.
    fn clear_queue_items(
        &self,
        trace_context: Option<&TraceContext>,
    ) -> Result<usize, RuntimeError>;
    /// Turns the automatic drain of the queue on or off, for the session.
    fn set_queue_auto_drain(
        &self,
        auto_drain: bool,
        trace_context: Option<&TraceContext>,
    ) -> Result<(), RuntimeError>;
    /// The command line consumed a paused queue to its end: the core drains again inside a
    /// running turn.
    fn complete_external_queue_drain(&self);
    /// Chooses queue or guide for follow-up input, for the session.
    fn set_followup_mode(
        &self,
        mode: FollowupMode,
        trace_context: Option<&TraceContext>,
    ) -> Result<(), RuntimeError>;
    /// `runExpertWorkflow(input, options?)`.
    fn run_expert_workflow(
        &self,
        input: &WorkflowStartInput,
        options: &WorkflowOptions,
    ) -> WorkflowCommandOutcome;
    /// `runWorkflow(input, options?)`.
    fn run_workflow(
        &self,
        input: &WorkflowStartInput,
        options: &WorkflowOptions,
    ) -> WorkflowCommandOutcome;
    /// `submitPrompt(prompt, options?)`.
    fn submit_prompt(
        &self,
        prompt: &PromptInput,
        options: Option<SubmitPromptOptions>,
    ) -> Result<TurnResult, RuntimeError>;
}

/// `ResolveLatestSessionOptions`.
#[derive(Clone)]
pub struct ResolveLatestSessionOptions {
    /// `directory`.
    pub directory: String,
    /// `env`.
    pub env: Option<EnvRecord>,
    /// `sessionStore`.
    pub session_store: Option<Arc<dyn SessionStorePort>>,
}

/// `RunZCodeProtocolAgentOptions.lifecycle`: the entry owns the time limit of the exit; the
/// bootstrap only arranges the cancellation and the release, it never ends the process.
pub trait ProtocolAgentLifecycle: Send + Sync {
    /// `signal`.
    fn signal(&self) -> &CancelToken;
    /// `deadlineAt`.
    fn deadline_at(&self) -> Option<i64>;
    /// `requestShutdown(error?)`.
    fn request_shutdown(&self, error: Option<RuntimeError>);
}

/// `RunZCodeProtocolAgentOptions`.
#[derive(Default)]
pub struct RunZCodeProtocolAgentOptions {
    /// `lifecycle`.
    pub lifecycle: Option<Arc<dyn ProtocolAgentLifecycle>>,
    /// An internal command of the desktop: prepares the storage and ends.
    pub prepare_storage_only: Option<bool>,
    /// `cwd`.
    pub cwd: Option<String>,
    /// `env`.
    pub env: Option<EnvRecord>,
    /// `input`.
    pub input: Option<Box<dyn Read + Send>>,
    /// `output`.
    pub output: Option<Box<dyn Write + Send>>,
    /// `presentationSurface`.
    pub presentation_surface: Option<PresentationSurface>,
    /// `providerEndpointRoutingPort`.
    pub provider_endpoint_routing_port: Option<Arc<dyn ProviderEndpointRoutingPort>>,
    /// `version`.
    pub version: Option<String>,
}

/// `ListZCodeSessionsOptions`.
#[derive(Clone, Default)]
pub struct ListZCodeSessionsOptions {
    /// `directory`.
    pub directory: Option<String>,
    /// `env`.
    pub env: Option<EnvRecord>,
    /// `limit`.
    pub limit: Option<i64>,
    /// `sessionStore`.
    pub session_store: Option<Arc<dyn SessionStorePort>>,
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The compiler checks that a trait can be used as an object only where one is named.
    #[test]
    fn the_app_and_the_lifecycle_are_shared_objects() {
        fn shared<T: ?Sized + Send + Sync>() -> usize {
            std::mem::size_of::<Arc<T>>()
        }
        let pointer_and_table = 2 * std::mem::size_of::<usize>();
        assert_eq!(shared::<dyn ZCodeApp>(), pointer_and_table);
        assert_eq!(shared::<dyn ProtocolAgentLifecycle>(), pointer_and_table);
    }
}
