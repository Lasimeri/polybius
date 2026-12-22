//! Port of `apps/zcode-cli/packages/bootstrap/src/app/types.ts` (861 lines): the types of the
//! application facade, written for the runtime configuration, the runtime construction and
//! the turn driver of lane t17 (run 1).
//!
//! Differences from the TypeScript:
//! - Callbacks are `Arc<dyn Fn ..>`; `AbortSignal` is a [`CancelToken`]; `NodeJS.ProcessEnv` is
//!   an [`EnvRecord`]; `Promise<T>` completions are `Deferred` values.
//! - `ZCodeAppOptions` leaves out the fields whose types are not in the workspace or are not
//!   ported: `readSubagentRuntimeConfig`, `modelAdapter` (`AiSdkModelAdapter`, WAITS ON
//!   crates/zc-adapters/src/model/runner.rs), `telemetryOwner` and `onToolExecResource` (no
//!   telemetry, docs/PORTING.md section 7), `loggerFactory` (no logger factory in the
//!   workspace), `nodeReplBrowserBroker` (app/node_repl_browser_broker.rs is not ported),
//!   `mcpPortFactory`, `onOffPeakLifecycleEvent` and `offPeakPort` (account features, section
//!   7), `uiLocale`, `onWorkflowEvent`, `resolveInitialBashShellSelection`,
//!   `workspaceHookPolicy`, `workspaceHookPolicyProvider`, `workspaceHookReviewHost`.
//!
//! Not written in this run (original line ranges): the imports and re-exports (1 to 112), the
//! workspace hook review inputs (114 to 133), `ZCodePluginSetResult`,
//! `ZCodePluginUninstallResult`, `SetLocaleResult` (302 to 319), the `ZCodeApp` interface (321
//! to 828; its input methods are the methods of
//! [`super::input_facade::InputFacade`]), `ResolveLatestSessionOptions`,
//! `RunZCodeProtocolAgentOptions`, `ListZCodeSessionsOptions` (830 to 861).

use std::sync::Arc;

use zc_contracts::events::session_events::{OffPeakRunType, SessionEvent};
use zc_contracts::interfaces::automation_port::AutomationPort;
use zc_contracts::interfaces::browser_control_port::BrowserControlPort;
use zc_contracts::interfaces::context_source_port::ContextSourcePort;
use zc_contracts::interfaces::execution_port::ExecutionPort;
use zc_contracts::interfaces::file_system_port::FileSystemPort;
use zc_contracts::interfaces::http_client_port::HttpClientPort;
use zc_contracts::interfaces::image_processor_port::ImageProcessorPort;
use zc_contracts::interfaces::input_history_port::InputHistoryStorePort;
use zc_contracts::interfaces::mcp_port::McpPort;
use zc_contracts::interfaces::pdf_document_port::PdfDocumentPort;
use zc_contracts::interfaces::permission_port::PermissionBrokerPort;
use zc_contracts::interfaces::provider_endpoint_routing_port::ProviderEndpointRoutingPort;
use zc_contracts::interfaces::runtime_input_presentation::RuntimeInputPresentation;
use zc_contracts::interfaces::session_mailbox_port::SessionMailboxPort;
use zc_contracts::interfaces::session_port::{
    InputDelivery, SessionEventSink, SessionEventStorePort, SharedContextRef,
    TurnInputIntentMetadata, TurnSteerCommandKind, TurnSteerDeliveryMode, TurnSteerResult,
};
use zc_contracts::interfaces::session_store_port::{MessageWithParts, SessionStorePort};
use zc_contracts::interfaces::shared::{QueryId, SessionId, TurnId};
use zc_contracts::interfaces::tool_artifact_store_port::ToolArtifactStorePort;
use zc_contracts::interfaces::topic_resource_port::TopicResourcePort;
use zc_contracts::model::model::ModelSelection;
use zc_contracts::skills::index::SkillPort;
use zc_contracts::tracing::tracer::TraceContext;
use zc_core::agent::turn_state::TurnAttachment;
use zc_core::runtime::types::{
    AgentRuntimeConfig, BrowserAmbientContext, ModelExecutionContext, PromptAdmissionQueueDelivery,
    ProviderRuntimeHeadersPort, ResolveEffectiveModelSelection, RuntimeError, TurnResult,
};
use zc_rt::CancelToken;
use zc_rt::latch::Deferred;
use zc_shared::runtime_env::EnvRecord;

use super::cli_default_selection::CliPreparableInput;
use super::provider_registry_model_runtime::ProviderRegistryModelSource;
use crate::model_config::ModelProviderSourceTitle;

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

/// `ZCodeAppOptions` (the fields this run uses; see the module header for the rest).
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
    /// `eventStore`.
    pub event_store: Option<Arc<dyn SessionEventStorePort>>,
    /// `sessionStore`.
    pub session_store: Option<Arc<dyn SessionStorePort>>,
    /// `sessionMailboxPort`.
    pub session_mailbox_port: Option<Arc<dyn SessionMailboxPort>>,
    /// `inputHistoryStore`.
    pub input_history_store: Option<Arc<dyn InputHistoryStorePort>>,
    /// The registry owned by the worker process; the app borrows it and never releases it.
    pub provider_registry: Arc<dyn ProviderRegistryModelSource>,
    /// `resolveEffectiveModelSelection`.
    pub resolve_effective_model_selection: Option<ResolveEffectiveModelSelection>,
    /// The environment default selection of new sessions; used only when no explicit runtime
    /// `modelSelection` is given.
    pub configured_default_model_selection: Option<ModelSelection>,
    /// `modelIoFullRetentionEnabled`.
    pub model_io_full_retention_enabled: Option<bool>,
    /// `providerEndpointRoutingPort`.
    pub provider_endpoint_routing_port: Option<Arc<dyn ProviderEndpointRoutingPort>>,
    /// The provider runtime headers port: the main runtime reports its own session on every
    /// call; a child runtime always derives an instance from its parent.
    pub provider_runtime_headers_port: Option<Arc<dyn ProviderRuntimeHeadersPort>>,
    /// `officialPluginRoots`.
    pub official_plugin_roots: Option<Vec<String>>,
    /// `pluginStorageRoot`.
    pub plugin_storage_root: Option<String>,
    /// `executionPort`.
    pub execution_port: Option<Arc<dyn ExecutionPort>>,
    /// The browser-use control port; when present `agent.browsers.*` of node_repl works.
    pub browser_control_port: Option<Arc<dyn BrowserControlPort>>,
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
    /// `permissionBroker`.
    pub permission_broker: Option<Arc<dyn PermissionBrokerPort>>,
    /// `eventSink`.
    pub event_sink: Option<Arc<dyn SessionEventSink>>,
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
    /// `uiDetectedLocale` (`null` and absent are both `None`).
    pub ui_detected_locale: Option<String>,
    /// `automationPort`.
    pub automation_port: Option<Arc<dyn AutomationPort>>,
    /// `topicResourcePort`.
    pub topic_resource_port: Option<Arc<dyn TopicResourcePort>>,
    /// Rollout gate; false keeps project hooks hard-blocked and reads no trust records.
    pub workspace_hook_trust_enabled: Option<bool>,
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
