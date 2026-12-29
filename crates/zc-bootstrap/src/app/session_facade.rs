//! Port of `apps/zcode-cli/packages/bootstrap/src/app/session-facade.ts` (909 lines): what an
//! application does with its session beside the turns: the goal, the mode, the model, the locale,
//! the MCP servers, the checkpoints and the close.
//!
//! Differences from the TypeScript:
//! - The object of closures is the struct [`SessionFacade`]; a promise is a `Result`, an
//!   `AbortSignal` a `CancelToken`.
//! - `...createSubagentObservation(deps)` is [`SessionFacade::subagents`].
//! - `configResult.config.ui.locale` is not written back: the configuration is shared and constant
//!   here, and the facade's own current locale is what `getLocale` answers in the original too.
//! - Closing a resource with a deadline runs it on a thread; one that never ends is left behind,
//!   as the original leaves its promise. Where the system starts no thread, the resource is closed
//!   on the caller's thread, without the deadline.
//!
//! MISSING: the resource `browser_session` of the close:
//! `AgentRuntime::close_browser_session` is compiled out until the node REPL is ported.

use std::collections::BTreeSet;
use std::sync::{Arc, Mutex, MutexGuard, Once, mpsc};
use std::time::Duration;

use serde_json::{Map, Value, json};
use zc_adapters::config::config_factory::ConfigResult;
use zc_adapters::config::file_config_adapter::update_ui_locale_in_file_config;
use zc_contracts::config::index::{SupportedLocale, UiLocale, UiThemePreference};
use zc_contracts::events::session_events::{
    TargetChangedAction, TargetChangedPayload, TargetChangedSource, random_uuid,
};
use zc_contracts::interfaces::execution_port::ExecutionPort;
use zc_contracts::interfaces::mcp_port::*;
use zc_contracts::interfaces::permission_port::PermissionRulesetScope;
use zc_contracts::interfaces::session_port::{
    BackgroundTaskCancelResult, CollaborationMode, PortError, TurnInputIntentMetadata,
};
use zc_contracts::interfaces::session_store_port::{
    EntryTime, LocalSettingStorePort, SESSION_ENTRY_MODEL_SELECTION, SessionEntryInfo,
    SessionStoreOptionalMethod, SessionStorePort, SetTargetInput, UpdateSessionInput,
};
use zc_contracts::interfaces::shared::{JsRecord, MessageId, ProjectId, SessionId};
use zc_contracts::logging::logger::Logger;
use zc_contracts::tools::target::{GoalStatus, SessionGoal};
use zc_contracts::tools::todo::TodoItem;
use zc_contracts::tracing::tracer::TraceContext;
use zc_core::mcp::app_tools::{
    McpAppProvidedToolDefinition, McpAppProvidedToolExecutor, create_mcp_app_provided_tool_entry,
};
use zc_core::mcp::index::create_mcp_tool_entry;
use zc_core::mcp::name::to_mcp_tool_name;
use zc_core::runtime::agent_runtime::AgentRuntime;
use zc_core::runtime::deps::trace_log_context;
use zc_core::runtime::helpers::project_memory_extraction::drain_memory_extractions;
use zc_core::runtime::internal_methods::*;
use zc_core::runtime::internal_turn_methods::*;
use zc_core::runtime::methods::sample_model::{SampleModelInput, SampleModelOptions, sample_model};
use zc_core::runtime::methods::workspace_generate_text::{
    ModelConnectivityTestInput, WorkspaceGenerateTextInput, WorkspaceGenerateTextResult,
    WorkspaceModelCallOptions, generate_workspace_text, test_model_connectivity,
};
use zc_core::runtime::types::{RuntimeError, WorkspaceCheckpointSummary, WorkspaceForkResult};
use zc_core::tool::executor::types::ToolExecuteOptions;
use zc_core::tool::registry::ToolRegistryRegisterOptions;
use zc_core::tool::types::ExecutableToolCall;
use zc_i18n::locale::resolve_locale;
use zc_json::Maybe;
use zc_provider::model_selection_config::normalize_model_selection;
use zc_rt::{CancelToken, Clock, SystemClock};
use zc_shared::background_bash_output::BackgroundBashOutputResult;
use zc_shared::mcp_apps::contract::McpAppsToolVisibility;
use zc_shared::mcp_apps::sampling::McpAppsSamplingResult;
use zc_shared::model_selection::{ModelSelection, ModelSelectionOptions};
use zc_shared::zcode_protocol::index::ZCodeModelOption;

use crate::app::cli_default_selection::CliDefaultSelection;
use crate::app::locale_selection::get_locale_config_path;
use crate::app::provider_registry_model_runtime::ProviderRegistryModelSource;
use crate::app::provider_registry_selection::{
    ResolvedRegistrySelection, complete_auxiliary_registry_model_selection,
    get_registry_backed_model, list_registry_backed_models, require_registry_thought_level,
    resolve_registry_model_selection, resolve_registry_owned_model_selection,
    resolve_registry_owned_selection, resolve_registry_thought_level,
};
use crate::app::subagent_observation::{
    ObservationDeps, SubagentObservation, create_subagent_observation,
};
use crate::app::types::{PrepareUserExecutionBoundary, PromptBoundaryOptions, SetLocaleResult};
use crate::mcp_config::list_mcp_server_statuses;
use crate::session_transcript::{SessionTranscriptMessage, load_session_transcript_from_store};

/// `DEFAULT_SESSION_RESOURCE_CLOSE_TIMEOUT_MS`.
const DEFAULT_SESSION_RESOURCE_CLOSE_TIMEOUT_MS: i64 = 6_000;
/// How long the close waits for the memory extractions.
const CLOSE_MEMORY_EXTRACTION_TIMEOUT_MS: i64 = 60_000;
const MCP_DISABLED: &str = "MCP is disabled";

/// Closes one resource.
pub type CloseResource = Box<dyn FnOnce() -> Result<(), String> + Send>;
/// `closeDynamicWorkflowRuns`, `closeNodeReplBrowserBroker`.
pub type CloseHook = Arc<dyn Fn() -> Result<(), String> + Send + Sync>;
/// Ends the script workflows, waits for them up to the limit and answers how many had not ended.
pub type CloseScriptWorkflows = Arc<dyn Fn(Duration) -> usize + Send + Sync>;

/// `SessionResourceCloseInput`.
pub struct SessionResourceCloseInput {
    /// `beginShutdown`.
    pub begin_shutdown: CloseResource,
    /// The resources in their order, by name.
    pub resources: Vec<(&'static str, CloseResource)>,
    /// `closeSessionStore`.
    pub close_session_store: Option<CloseResource>,
    /// `logger`.
    pub logger: Arc<dyn Logger>,
    /// `timeoutMs`.
    pub timeout_ms: Option<i64>,
}

/// `CreateSessionFacadeDeps`.
#[derive(Clone)]
pub struct CreateSessionFacadeDeps {
    /// `cliDefaultSelection`.
    pub cli_default_selection: Option<Arc<CliDefaultSelection>>,
    /// `closeDynamicWorkflowRuns`: stops the workflow runs of this session. Absent when the
    /// application has no workflow service.
    pub close_dynamic_workflow_runs: Option<CloseHook>,
    /// The close of the script workflows' bridge, of the port alone: the original leaves the runs
    /// that the model's tool started to the end of its process. Absent without a bridge.
    pub close_script_workflows: Option<CloseScriptWorkflows>,
    /// `closeNodeReplBrowserBroker`.
    pub close_node_repl_browser_broker: Option<CloseHook>,
    /// `closeSessionStore`: given when the application owns a store that can be closed
    /// (`ownsSessionStore` and `isClosableSessionStore`).
    pub close_session_store: Option<CloseHook>,
    /// `configResult`.
    pub config_result: Arc<ConfigResult>,
    /// `configuredMcpServers`.
    pub configured_mcp_servers: JsRecord<McpServerConfig>,
    /// `configuredDefaultModelSelection`.
    pub configured_default_model_selection: Option<ModelSelection>,
    /// `executionPort`.
    pub execution_port: Option<Arc<dyn ExecutionPort>>,
    /// The home directory a configuration path may start with.
    pub home: String,
    /// `localSettingStore`.
    pub local_setting_store: Option<Arc<dyn LocalSettingStorePort>>,
    /// `logger`.
    pub logger: Arc<dyn Logger>,
    /// `mcpPort`.
    pub mcp_port: Option<Arc<dyn McpPort>>,
    /// `ownsExecutionPort`.
    pub owns_execution_port: bool,
    /// `ownsMcpPort`.
    pub owns_mcp_port: bool,
    /// `prepareUserExecutionBoundary`.
    pub prepare_user_execution_boundary: PrepareUserExecutionBoundary,
    /// `prepareResume`.
    pub prepare_resume: PrepareUserExecutionBoundary,
    /// `projectID`.
    pub project_id: ProjectId,
    /// `providerRegistry`.
    pub provider_registry: Arc<dyn ProviderRegistryModelSource>,
    /// `resolveUiLocale`.
    pub resolve_ui_locale: Arc<dyn Fn(UiLocale) -> SupportedLocale + Send + Sync>,
    /// `runtime`.
    pub runtime: Arc<AgentRuntime>,
    /// `sessionId`.
    pub session_id: SessionId,
    /// `sessionStore`.
    pub session_store: Arc<dyn SessionStorePort>,
    /// `traceContext`.
    pub trace_context: TraceContext,
    /// `untrustedProjectMcpServers`.
    pub untrusted_project_mcp_servers: BTreeSet<String>,
    /// `workingDirectory`.
    pub working_directory: String,
}

/// The parameter of `setTarget`.
#[derive(Debug, Clone, Default)]
pub struct SetTargetOptions {
    /// `objective`.
    pub objective: String,
    /// `displayText`: the command as the user wrote it.
    pub display_text: Option<String>,
    /// `status`.
    pub status: Option<GoalStatus>,
    /// `tokenBudget`.
    pub token_budget: Maybe<i64>,
    /// `intent`.
    pub intent: Option<TurnInputIntentMetadata>,
}

/// What a command changes in the goal.
enum GoalChange {
    Set(Box<SetTargetOptions>),
    Status(GoalStatus),
    Clear,
}

/// What `setMode` answers.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SetModeResult {
    /// `mode`.
    pub mode: CollaborationMode,
    /// `previousMode`.
    pub previous_mode: CollaborationMode,
    /// `traceId`.
    pub trace_id: String,
}

/// The model `setModel` is given.
#[derive(Debug, Clone)]
pub enum ModelRequest {
    /// `provider/model`: changes the identity only.
    Name(String),
    /// A whole selection with its reasoning level.
    Selection(ModelSelection),
}

/// What `setModel` answers.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SetModelResult {
    /// `model`.
    pub model: String,
    /// `previousModel`.
    pub previous_model: String,
    /// `traceId`.
    pub trace_id: String,
}

/// What `setThoughtLevel` answers.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SetThoughtLevelResult {
    /// `previousThoughtLevel`.
    pub previous_thought_level: Option<String>,
    /// `thoughtLevel`.
    pub thought_level: String,
    /// `traceId`.
    pub trace_id: String,
}

/// The object `createSessionFacade` returns.
pub struct SessionFacade {
    deps: CreateSessionFacadeDeps,
    closed: Once,
    current_locale: Mutex<SupportedLocale>,
    /// The model-side names of the tools an App registered: a replacement removes them first.
    app_provided_tool_names: Mutex<Vec<String>>,
    /// `readSubagents`, `readSubagentTranscript` and the others of subagent_observation.rs.
    pub subagents: SubagentObservation,
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

/// `createSessionFacade(deps)`.
pub fn create_session_facade(deps: CreateSessionFacadeDeps) -> SessionFacade {
    let locale = serde_json::to_value(deps.config_result.config.ui.locale).unwrap_or_default();
    SessionFacade {
        closed: Once::new(),
        current_locale: Mutex::new(resolve_locale(locale.as_str(), None)),
        app_provided_tool_names: Mutex::default(),
        subagents: create_subagent_observation(ObservationDeps {
            session_id: deps.session_id.clone(),
            session_store: deps.session_store.clone(),
            runtime: deps.runtime.clone(),
        }),
        deps,
    }
}

impl SessionFacade {
    /// `close()`: a second caller waits for the first.
    pub fn close(&self) {
        self.closed.call_once(|| self.close_once());
    }

    fn close_once(&self) {
        let deps = &self.deps;
        // No new work first, then the running memory extraction is waited for.
        deps.runtime.begin_shutdown();
        drain_memory_extractions(
            &deps.runtime,
            Some(Some(CLOSE_MEMORY_EXTRACTION_TIMEOUT_MS)),
        );
        // The workflow engine is stopped after the shutdown began, so that its closing notices
        // wake no model, and before the resources go, so that its children can end cleanly and
        // the journal can write their stop.
        if let Some(Err(message)) = deps.close_dynamic_workflow_runs.as_ref().map(|stop| stop()) {
            deps.logger.warn(
                "Closing dynamic workflow runs failed; continuing to close resources",
                Some(&log_context(json!({
                    "errorMessage": message,
                    "event": "dynamic_workflow.service.close_failed",
                    "module": "bootstrap.app",
                }))),
            );
        }
        // Of the port alone: the runs that the model's script workflow tool started, for the same
        // reasons at the same place, with the limit of a resource.
        if let Some(close) = &deps.close_script_workflows {
            let limit = DEFAULT_SESSION_RESOURCE_CLOSE_TIMEOUT_MS.unsigned_abs();
            let left = close(Duration::from_millis(limit));
            if left > 0 {
                deps.logger.warn(
                    "Script workflow runs had not ended; continuing to close resources",
                    Some(&log_context(json!({
                        "event": "script_workflow.close_incomplete",
                        "module": "bootstrap.app",
                        "runCount": left,
                    }))),
                );
            }
        }
        let mut resources: Vec<(&'static str, CloseResource)> = Vec::new();
        if let Some(port) = deps
            .execution_port
            .clone()
            .filter(|_| deps.owns_execution_port)
        {
            resources.push(("execution", Box::new(move || done(port.close()))));
        }
        if let Some(port) = deps.mcp_port.clone().filter(|_| deps.owns_mcp_port) {
            resources.push(("mcp", Box::new(move || done(port.close()))));
        }
        if let Some(close) = deps.close_node_repl_browser_broker.clone() {
            resources.push(("node_repl_browser_broker", Box::new(move || close())));
        }
        let runtime = deps.runtime.clone();
        close_session_resources(SessionResourceCloseInput {
            begin_shutdown: Box::new(move || {
                runtime.begin_shutdown();
                Ok(())
            }),
            resources,
            close_session_store: deps
                .close_session_store
                .clone()
                .map(|close| Box::new(move || close()) as CloseResource),
            logger: deps.logger.clone(),
            timeout_ms: None,
        });
    }

    /// `getMode()`.
    pub fn get_mode(&self) -> CollaborationMode {
        AgentRuntimeCoreMethods::get_mode(&*self.deps.runtime)
    }

    /// `getModel()`: `provider/model`, empty without a selection.
    pub fn get_model(&self) -> String {
        format_legacy_runtime_model_value(self.user_model_selection().as_ref())
    }

    /// `getLocale()`.
    pub fn get_locale(&self) -> SupportedLocale {
        *lock(&self.current_locale)
    }

    /// `getTheme()`.
    pub fn get_theme(&self) -> UiThemePreference {
        self.deps.config_result.config.ui.theme
    }

    /// `getDefaultThoughtLevel()`.
    pub fn get_default_thought_level(&self) -> Option<String> {
        match self.current_registry_selection() {
            Some(selection) => resolve_registry_thought_level(selection.as_ref(), None),
            None => self.get_thought_level(),
        }
    }

    /// `getThoughtLevel()`: what the session has; a missing level is not made up from a default.
    pub fn get_thought_level(&self) -> Option<String> {
        self.user_model_selection()?.options?.reasoning_level
    }

    /// `loadSessionTranscript()`.
    pub fn load_session_transcript(&self) -> Result<Vec<SessionTranscriptMessage>, RuntimeError> {
        Ok(load_session_transcript_from_store(
            &self.deps.session_id,
            Some(self.deps.session_store.as_ref()),
        )?)
    }

    /// `readTodos()`.
    pub fn read_todos(&self) -> Result<Vec<TodoItem>, RuntimeError> {
        Ok(self.deps.session_store.read_todos(&self.deps.session_id)?)
    }

    /// `readTarget()`: a run the last exit left open is closed first, with the time it was last
    /// seen, so that the time the program was off does not count as the goal's.
    pub fn read_target(&self) -> Result<Option<SessionGoal>, RuntimeError> {
        let deps = &self.deps;
        let target = deps.session_store.read_target(&deps.session_id)?;
        let interrupted = target.as_ref().is_some_and(|target| {
            matches!(&target.active_input_id, Maybe::Value(id) if !id.is_empty())
                && matches!(target.active_run_started_at_ms, Maybe::Value(_))
        });
        if interrupted && AgentRuntimeCoreMethods::get_active_turn_info(&*deps.runtime).is_none() {
            match deps
                .session_store
                .recover_interrupted_target_run(&deps.session_id)
            {
                // A store without the method: the goal as it is.
                Err(PortError::Unsupported { .. }) => {}
                recovered => return Ok(recovered?),
            }
        }
        Ok(target)
    }

    /// `setCustomSessionTitle(input)`.
    pub fn set_custom_session_title(
        &self,
        title: String,
        trace_context: Option<TraceContext>,
    ) -> Result<(), RuntimeError> {
        AgentRuntimeCoreMethods::set_custom_session_title(
            &*self.deps.runtime,
            SetCustomSessionTitleInput {
                title,
                trace_context: self.trace(trace_context),
            },
        )
    }

    /// `setTarget(input)`.
    pub fn set_target(&self, input: SetTargetOptions) -> Result<SessionGoal, RuntimeError> {
        self.change_target(GoalChange::Set(Box::new(input)))?
            .0
            .ok_or_else(|| RuntimeError::new("The session store returned no goal"))
    }

    /// `updateTargetStatus(status)`.
    pub fn update_target_status(
        &self,
        status: GoalStatus,
    ) -> Result<Option<SessionGoal>, RuntimeError> {
        Ok(self.change_target(GoalChange::Status(status))?.0)
    }

    /// `clearTarget()`: whether there was a goal.
    pub fn clear_target(&self) -> Result<bool, RuntimeError> {
        Ok(self.change_target(GoalChange::Clear)?.1)
    }

    /// `setTargetStatus(action, input)`: the goal afterwards and whether a clear removed one.
    fn change_target(
        &self,
        change: GoalChange,
    ) -> Result<(Option<SessionGoal>, bool), RuntimeError> {
        let deps = &self.deps;
        let runtime = &*deps.runtime;
        let trace = || Some(deps.trace_context.clone());
        // `/goal` does not go through the prompt path but persists the session: the shell of the
        // session has to be settled before that, or a later resume finds none.
        (deps.prepare_user_execution_boundary)(Some(&PromptBoundaryOptions {
            trace_context: trace(),
            ..PromptBoundaryOptions::default()
        }))?;
        let activity = match &change {
            GoalChange::Set(input) => js_trim(&input.objective).to_string(),
            GoalChange::Status(status) => format!("/goal {}", status.as_str()),
            GoalChange::Clear => "/goal clear".to_string(),
        };
        AgentRuntimeCoreMethods::ensure_session_persisted_for_external_activity(
            runtime,
            &activity,
            Some(EnsureSessionPersistedOptions {
                trace_context: trace(),
            }),
        )?;
        let previous = deps.session_store.read_target(&deps.session_id)?;
        let changed = |action: TargetChangedAction, target: Option<SessionGoal>| {
            AgentRuntimeCoreMethods::record_target_changed(
                runtime,
                RecordTargetChangedInput {
                    base: TargetChangedPayload {
                        action,
                        source: TargetChangedSource::Command,
                        target,
                        previous_target: previous.clone().map_or(Maybe::Null, Maybe::Value),
                    },
                    trace_context: deps.trace_context.clone(),
                },
            )
        };
        let remind = |text: &str| {
            AgentRuntimeCoreMethods::record_goal_state_change_reminder(
                runtime,
                GoalStateChangeReminderInput {
                    text: text.to_string(),
                    trace_context: trace(),
                },
            )
        };
        let (action, status, target) = match &change {
            GoalChange::Clear => {
                let cleared = deps.session_store.clear_target(&deps.session_id)?;
                if cleared {
                    remind(GOAL_CLEARED)?;
                }
                // A client may still show an old goal after a reconnect: an explicit clear says
                // "no goal" even when the store had none.
                changed(TargetChangedAction::Cleared, None)?;
                return Ok((None, cleared));
            }
            GoalChange::Set(input) => (
                TargetChangedAction::Set,
                input.status,
                Some(deps.session_store.set_target(&SetTargetInput {
                    objective: activity.clone(),
                    session_id: deps.session_id.clone(),
                    status: input.status,
                    token_budget: input.token_budget,
                })?),
            ),
            GoalChange::Status(status) => (
                TargetChangedAction::StatusUpdated,
                Some(*status),
                deps.session_store
                    .update_target_status(&deps.session_id, *status)?,
            ),
        };
        let Some(target) = target else {
            return Ok((None, false));
        };
        if let GoalChange::Set(input) = &change {
            // The goal keeps the objective, the transcript keeps what the user wrote.
            let shown = input
                .display_text
                .as_deref()
                .map(js_trim)
                .filter(|text| !text.is_empty())
                .unwrap_or(&activity);
            AgentRuntimeCoreMethods::record_external_user_prompt(
                runtime,
                shown,
                Some(RecordExternalUserPromptOptions {
                    goal_summary_target_id: Some(target.target_id.clone()),
                    trace_context: trace(),
                    intent: input.intent.clone(),
                }),
            )?;
        }
        let before = previous.as_ref().map(|target| target.status);
        match status {
            Some(GoalStatus::Paused) if before != Some(GoalStatus::Paused) => remind(GOAL_PAUSED)?,
            Some(GoalStatus::Active) if before == Some(GoalStatus::Paused) => {
                remind(GOAL_RESUMED)?;
            }
            _ => {}
        }
        changed(action, Some(target.clone()))?;
        Ok((Some(target), false))
    }

    /// `listModels()`.
    pub fn list_models(&self) -> Vec<ZCodeModelOption> {
        list_registry_backed_models(self.deps.provider_registry.as_ref())
    }

    /// `getCurrentModelOption()`.
    pub fn get_current_model_option(&self) -> Option<ZCodeModelOption> {
        self.get_model_option(&self.user_model_selection()?)
    }

    /// `getModelOption(selection)`.
    pub fn get_model_option(&self, selection: &ModelSelection) -> Option<ZCodeModelOption> {
        get_registry_backed_model(self.deps.provider_registry.as_ref(), selection)
    }

    /// `listThoughtLevels()`.
    pub fn list_thought_levels(&self) -> Vec<String> {
        self.current_registry_selection()
            .flatten()
            .map(|selection| {
                selection
                    .model
                    .config
                    .complete()
                    .option_specs
                    .reasoning_level
                    .values
                    .clone()
            })
            .unwrap_or_default()
    }

    /// `listMcpServers()`: the servers in the order of the configuration, then those only the port
    /// knows.
    pub fn list_mcp_servers(&self) -> Result<JsRecord<McpServerStatus>, RuntimeError> {
        Ok(list_mcp_server_statuses(
            self.deps.mcp_port.as_deref(),
            &self.deps.configured_mcp_servers,
            &self.deps.untrusted_project_mcp_servers,
        )?)
    }

    /// `connectMcpServer(name)`.
    pub fn connect_mcp_server(
        &self,
        name: &str,
        cancel: &CancelToken,
    ) -> Result<McpServerStatus, RuntimeError> {
        let config =
            self.deps.configured_mcp_servers.get(name).ok_or_else(|| {
                RuntimeError::new(format!("MCP server is not configured: {name}"))
            })?;
        let options = McpConnectOptions {
            trace: Some(self.deps.trace_context.clone()),
            working_directory: Some(self.deps.working_directory.clone()),
            ..McpConnectOptions::default()
        };
        Ok(self.mcp()?.connect_server(name, config, &options, cancel)?)
    }

    /// `disconnectMcpServer(name)`.
    pub fn disconnect_mcp_server(
        &self,
        name: &str,
    ) -> Result<Option<McpServerStatus>, RuntimeError> {
        match &self.deps.mcp_port {
            Some(port) => Ok(port.disconnect_server(name)?),
            None => Ok(None),
        }
    }

    /// `readMcpResource(serverName, uri)`; `readMcpResourceForUi` is the same.
    pub fn read_mcp_resource(
        &self,
        server_name: &str,
        uri: &str,
        cancel: &CancelToken,
    ) -> Result<McpReadResourceResult, RuntimeError> {
        let port = self.mcp()?;
        if !port.implements(McpOptionalMethod::ReadResource) {
            return Err(RuntimeError::new(
                "MCP resources are not supported by this runtime",
            ));
        }
        let request = McpReadResourceRequest {
            server_name: server_name.to_string(),
            uri: uri.to_string(),
            trace: Some(self.deps.trace_context.clone()),
        };
        Ok(port.read_resource(&request, &McpCallToolOptions::default(), cancel)?)
    }

    /// `listMcpResourcesForUi(serverName, cursor)`.
    pub fn list_mcp_resources_for_ui(
        &self,
        server_name: &str,
        cursor: Option<&str>,
        cancel: &CancelToken,
    ) -> Result<McpListResourcesResult, RuntimeError> {
        let port = self.mcp_with(McpOptionalMethod::ListResources, server_name)?;
        let request = self.list_request(server_name, cursor);
        Ok(port.list_resources(&request, &McpCallToolOptions::default(), cancel)?)
    }

    /// `listMcpResourceTemplatesForUi(serverName, cursor)`.
    pub fn list_mcp_resource_templates_for_ui(
        &self,
        server_name: &str,
        cursor: Option<&str>,
        cancel: &CancelToken,
    ) -> Result<McpListResourceTemplatesResult, RuntimeError> {
        let port = self.mcp_with(McpOptionalMethod::ListResourceTemplates, server_name)?;
        let request = self.list_request(server_name, cursor);
        Ok(port.list_resource_templates(&request, &McpCallToolOptions::default(), cancel)?)
    }

    /// `subscribeMcpResourceForUi(serverName, uri, subscriberKey)`.
    pub fn subscribe_mcp_resource_for_ui(
        &self,
        server_name: &str,
        uri: &str,
        subscriber_key: &str,
        cancel: &CancelToken,
    ) -> Result<(), RuntimeError> {
        let port = self.mcp_with(McpOptionalMethod::SubscribeResource, server_name)?;
        let request = self.subscription(server_name, uri, subscriber_key);
        Ok(port.subscribe_resource(&request, &McpCallToolOptions::default(), cancel)?)
    }

    /// `unsubscribeMcpResourceForUi(serverName, uri, subscriberKey)`.
    pub fn unsubscribe_mcp_resource_for_ui(
        &self,
        server_name: &str,
        uri: &str,
        subscriber_key: &str,
        cancel: &CancelToken,
    ) -> Result<(), RuntimeError> {
        match self.mcp_having(McpOptionalMethod::UnsubscribeResource) {
            Some(port) => {
                let request = self.subscription(server_name, uri, subscriber_key);
                Ok(port.unsubscribe_resource(&request, &McpCallToolOptions::default(), cancel)?)
            }
            None => Ok(()),
        }
    }

    /// `unsubscribeMcpResourcesForUi(subscriberKeyPrefix)`.
    pub fn unsubscribe_mcp_resources_for_ui(
        &self,
        subscriber_key_prefix: &str,
    ) -> Result<i64, RuntimeError> {
        match self.mcp_having(McpOptionalMethod::UnsubscribeResourcesBySubscriber) {
            Some(port) => Ok(port.unsubscribe_resources_by_subscriber(subscriber_key_prefix)?),
            None => Ok(0),
        }
    }

    /// `onMcpAppConnectionInvalidated(name, listener)`: `None` where there is nothing to undo.
    pub fn on_mcp_app_connection_invalidated(
        &self,
        name: &str,
        listener: McpAppConnectionListener,
    ) -> Result<Option<McpUnsubscribe>, RuntimeError> {
        match self.mcp_having(McpOptionalMethod::OnAppConnectionInvalidated) {
            Some(port) => Ok(Some(port.on_app_connection_invalidated(name, listener)?)),
            None => Ok(None),
        }
    }

    /// `getMcpAppConnectionSnapshot(name)`.
    pub fn get_mcp_app_connection_snapshot(
        &self,
        name: &str,
    ) -> Result<Option<McpAppConnection>, RuntimeError> {
        match self.mcp_having(McpOptionalMethod::AppConnectionSnapshot) {
            Some(port) => Ok(port.app_connection_snapshot(name)?),
            None => Ok(None),
        }
    }

    /// `waitForMcpAppConnection(name)`.
    pub fn wait_for_mcp_app_connection(
        &self,
        name: &str,
        cancel: &CancelToken,
    ) -> Result<Option<McpAppConnection>, RuntimeError> {
        match self.mcp_having(McpOptionalMethod::WaitForAppConnection) {
            Some(port) => Ok(port.wait_for_app_connection(name, cancel)?),
            None => self.get_mcp_app_connection_snapshot(name),
        }
    }

    /// `callMcpToolForUi(serverName, toolName, args)`.
    pub fn call_mcp_tool_for_ui(
        &self,
        server_name: &str,
        tool_name: &str,
        arguments: Option<Map<String, Value>>,
        cancel: &CancelToken,
    ) -> Result<McpToolCallResult, RuntimeError> {
        let port = self.mcp()?;
        let snapshot = self
            .get_mcp_app_connection_snapshot(server_name)?
            .ok_or_else(|| RuntimeError::new("MCP App connection is unavailable"))?;
        let descriptor = find_tool(port.as_ref(), server_name, tool_name)?
            .filter(|tool| {
                resolve_mcp_tool_visibility(tool.visibility.as_deref(), tool.ui.as_ref())
                    .contains(&McpAppsToolVisibility::App)
            })
            .ok_or_else(|| RuntimeError::new("Tool is not available to this App"))?;
        let runtime = &*self.deps.runtime;
        let registry = AgentRuntimeCoreMethods::get_tool_registry(runtime);
        let registered =
            registry
                .list()
                .iter()
                .filter_map(|name| registry.get(name))
                .find(|entry| {
                    entry.metadata.mcp_presentation.as_ref().is_some_and(|mcp| {
                        mcp.server_name == server_name && mcp.tool_name == tool_name
                    })
                });
        let entry = registered.unwrap_or_else(|| {
            Arc::new(create_mcp_tool_entry(
                &to_mcp_tool_name(&descriptor),
                &descriptor,
                port.clone(),
                Arc::new(SystemClock::new()),
            ))
        });
        let call = ExecutableToolCall {
            model_call_wrapper: None,
            id: random_uuid(),
            name: entry.metadata.name.clone(),
            input: Value::Object(arguments.unwrap_or_default()),
        };
        let options = ToolExecuteOptions {
            signal: Some(cancel.clone()),
            trace_context: Some(self.deps.trace_context.clone()),
            ..ToolExecuteOptions::default()
        };
        let input = AgentRuntimeCoreMethods::get_tool_executor(runtime)
            .authorize_app_tool(&call, &entry, Some(&options))
            .ok_or_else(|| RuntimeError::new("MCP App host authorization is unavailable"))??;
        // The connection may have been replaced while the user was asked: the approval is for the
        // old one only.
        if let Some(reason) = cancel.reason() {
            return Err(RuntimeError::new(reason.to_string()));
        }
        if self.get_mcp_app_connection_snapshot(server_name)?.as_ref() != Some(&snapshot) {
            return Err(RuntimeError::new(
                "MCP App connection changed during authorization",
            ));
        }
        let request = McpCallToolRequest {
            server_name: server_name.to_string(),
            tool_name: tool_name.to_string(),
            arguments: input.as_object().cloned(),
            trace: Some(self.deps.trace_context.clone()),
            runtime_scope: Some(McpRuntimeScope::Main),
            workspace_path: None,
            workspace_identity: None,
            workspace_key: None,
            remote_session_id: None,
            client_mode: None,
            delivery_kind: None,
            turn_id: None,
        };
        let options = McpCallToolOptions {
            app_connection: Some(snapshot),
            ..McpCallToolOptions::default()
        };
        Ok(port.call_tool(&request, &options, cancel)?)
    }

    /// `replaceMcpAppProvidedTools(definitions, execute)`: the names that are registered now. A
    /// tool that exists already under a name wins.
    pub fn replace_mcp_app_provided_tools(
        &self,
        definitions: Vec<McpAppProvidedToolDefinition>,
        execute: McpAppProvidedToolExecutor,
    ) -> Vec<String> {
        let runtime = &*self.deps.runtime;
        let registry = AgentRuntimeCoreMethods::get_tool_registry(runtime);
        let mut names = lock(&self.app_provided_tool_names);
        for name in names.drain(..) {
            registry.unregister(&name);
        }
        for definition in definitions {
            let name = definition.model_name.clone();
            if registry.has(&name) || names.contains(&name) {
                continue;
            }
            registry.register(
                create_mcp_app_provided_tool_entry(definition, execute.clone()),
                ToolRegistryRegisterOptions {
                    silent_duplicate_warning: Some(true),
                },
            );
            names.push(name);
        }
        // Seen by the next model request of the same turn: only the cache is dropped.
        AgentRuntimeCoreMethods::invalidate_tool_cache(runtime);
        names.clone()
    }

    /// `getMcpToolVisibility(serverName, toolName)`.
    pub fn get_mcp_tool_visibility(
        &self,
        server_name: &str,
        tool_name: &str,
    ) -> Result<Option<Vec<McpAppsToolVisibility>>, RuntimeError> {
        let Some(port) = &self.deps.mcp_port else {
            return Ok(None);
        };
        Ok(find_tool(port.as_ref(), server_name, tool_name)?
            .map(|tool| resolve_mcp_tool_visibility(tool.visibility.as_deref(), tool.ui.as_ref())))
    }

    /// `cancelBackgroundTask(taskId)`.
    pub fn cancel_background_task(
        &self,
        task_id: &str,
        trace_context: Option<TraceContext>,
    ) -> Result<BackgroundTaskCancelResult, RuntimeError> {
        AgentRuntimeTurnMethods::cancel_background_task(
            &*self.deps.runtime,
            task_id,
            Some(CancelBackgroundTaskOptions {
                trace_context: Some(self.trace(trace_context)),
            }),
        )
    }

    /// `readBackgroundBashOutput(workId, sessionId)`.
    pub fn read_background_bash_output(
        &self,
        work_id: &str,
        session_id: Option<&SessionId>,
    ) -> Result<BackgroundBashOutputResult, RuntimeError> {
        zc_core::runtime::methods::background_bash_output::read_background_bash_output(
            &self.deps.runtime,
            work_id,
            session_id,
        )
    }

    /// `listCheckpoints(options)`.
    pub fn list_checkpoints(
        &self,
        options: Option<ListWorkspaceCheckpointsOptions>,
    ) -> Result<Vec<WorkspaceCheckpointSummary>, RuntimeError> {
        (self.deps.prepare_resume)(None)?;
        AgentRuntimeTurnMethods::list_workspace_checkpoints(&*self.deps.runtime, options)
    }

    /// `forkFromCheckpoint(options)`.
    pub fn fork_from_checkpoint(
        &self,
        target_checkpoint_id: Option<String>,
        target_message_id: Option<MessageId>,
        trace_context: Option<TraceContext>,
    ) -> Result<WorkspaceForkResult, RuntimeError> {
        (self.deps.prepare_resume)(Some(&PromptBoundaryOptions {
            trace_context: trace_context.clone(),
            ..PromptBoundaryOptions::default()
        }))?;
        AgentRuntimeTurnMethods::fork_workspace_from_checkpoint(
            &*self.deps.runtime,
            Some(ForkWorkspaceFromCheckpointOptions {
                target_checkpoint_id,
                target_message_id,
                trace_context: Some(self.trace(trace_context)),
                ..ForkWorkspaceFromCheckpointOptions::default()
            }),
        )
    }

    /// `sampleModel(input, options)`.
    pub fn sample_model(
        &self,
        input: SampleModelInput,
        options: SampleModelOptions,
    ) -> Result<McpAppsSamplingResult, RuntimeError> {
        sample_model(
            &self.deps.runtime,
            input,
            SampleModelOptions {
                trace_context: Some(self.trace(options.trace_context)),
                ..options
            },
        )
    }

    /// `generateWorkspaceText(input, options)`: only the model's identity is completed here; the
    /// caller in the core chooses the lowest level itself.
    pub fn generate_workspace_text(
        &self,
        input: WorkspaceGenerateTextInput,
        options: WorkspaceModelCallOptions,
    ) -> Result<WorkspaceGenerateTextResult, RuntimeError> {
        let view = self.deps.provider_registry.get_view();
        let selection =
            normalize_model_selection(view.as_ref(), &input.selection).unwrap_or(input.selection);
        generate_workspace_text(
            &self.deps.runtime,
            WorkspaceGenerateTextInput { selection, ..input },
            Some(self.call_options(options)),
        )
    }

    /// `testModelConnectivity(input, options)`.
    pub fn test_model_connectivity(
        &self,
        input: ModelConnectivityTestInput,
        options: WorkspaceModelCallOptions,
    ) -> Result<(), RuntimeError> {
        let selection = complete_auxiliary_registry_model_selection(
            self.deps.provider_registry.as_ref(),
            &input.selection,
        );
        test_model_connectivity(
            &self.deps.runtime,
            ModelConnectivityTestInput { selection },
            Some(self.call_options(options)),
        )
    }

    /// `setMode(mode)`.
    pub fn set_mode(&self, mode: CollaborationMode) -> Result<SetModeResult, RuntimeError> {
        let deps = &self.deps;
        let runtime = &*deps.runtime;
        let previous_mode = self.get_mode();
        let session = deps.session_store.get_session(&deps.session_id)?;
        // A session with permissions of its own keeps its mode there; the project's default must
        // not hand it to other sessions.
        let own = session
            .and_then(|session| session.permission)
            .filter(|permission| permission.scope == Some(PermissionRulesetScope::Session));
        let session_scope = own.is_some();
        if let Some(mut permission) = own {
            permission.mode = Some(mode);
            let mut update: UpdateSessionInput =
                serde_json::from_value(json!({ "id": deps.session_id }))
                    .map_err(|error| RuntimeError::new(error.to_string()))?;
            update.permission = Maybe::Value(permission);
            deps.session_store.update_session(&update)?;
        }
        AgentRuntimeCoreMethods::set_execution_state(
            runtime,
            SetExecutionStateInput {
                mode: Some(mode.as_str().to_string()),
                plan_enabled: None,
            },
            Some(&deps.trace_context),
        )?;
        if let Some(store) = deps.local_setting_store.as_ref().filter(|_| !session_scope)
            && let Err(error) =
                store.save_project_permission_mode(self.get_mode(), &deps.project_id)
        {
            deps.logger.warn(
                "Project mode preference write failed",
                Some(&self.log(json!({
                    "error": error.to_string(),
                    "event": "local_setting.permission_mode.write_failed",
                    "mode": mode,
                    "module": "bootstrap",
                    "projectId": deps.project_id,
                    "status": "failed",
                }))),
            );
        }
        deps.logger.info(
            "Session mode updated",
            Some(&self.log(json!({
                "event": "session.mode.updated",
                "mode": mode,
                "module": "bootstrap",
                "previousMode": previous_mode,
                "status": "completed",
            }))),
        );
        Ok(SetModeResult {
            mode: self.get_mode(),
            previous_mode,
            trace_id: deps.trace_context.trace_id.to_string(),
        })
    }

    /// `setModel(modelId, options)`: the whole selection is checked before anything changes. A
    /// `transient` switch (applied and taken back in pairs) leaves no notice and is not stored.
    pub fn set_model(
        &self,
        request: &ModelRequest,
        transient: bool,
    ) -> Result<SetModelResult, RuntimeError> {
        let deps = &self.deps;
        let registry = deps.provider_registry.as_ref();
        let resolved = match request {
            ModelRequest::Name(name) => resolve_registry_owned_selection(
                registry,
                name,
                deps.configured_default_model_selection.as_ref(),
                Some(true),
            )?,
            ModelRequest::Selection(selection) => {
                resolve_registry_owned_model_selection(registry, selection, None)?
            }
        };
        let Some(ResolvedRegistrySelection { selection, .. }) = resolved else {
            // The template of the original prints an object as `[object Object]`.
            let name = match request {
                ModelRequest::Name(name) => name.as_str(),
                ModelRequest::Selection(_) => "[object Object]",
            };
            return Err(RuntimeError::new(format!(
                "Provider Registry 中不存在 Model: {name}"
            )));
        };
        let previous = self.user_model_selection();
        let previous_model = format_legacy_runtime_model_value(previous.as_ref());
        let model = format_legacy_runtime_model_value(Some(&selection));
        let next = ModelSelection {
            options: match request {
                ModelRequest::Name(_) => None,
                ModelRequest::Selection(_) => selection.options.clone(),
            },
            ..selection
        };
        if let Some(default) = deps.cli_default_selection.as_ref().filter(|_| !transient) {
            default.set(Some(next.clone()));
        } else {
            AgentRuntimeCoreMethods::set_session_model_selection(
                &*deps.runtime,
                Some(next.clone()),
            );
        }
        if !transient {
            AgentRuntimeTurnMethods::record_pending_model_change(
                &*deps.runtime,
                PendingModelChangeInput {
                    from_model: previous,
                    from_model_label: Some(previous_model.clone()),
                    to_model: next,
                    to_model_label: model.clone(),
                },
            );
            self.persist_session_model_selection();
        }
        deps.logger.info(
            "Session model updated",
            Some(&self.log(json!({
                "event": "session.model.updated",
                "model": model,
                "module": "bootstrap",
                "previousModel": previous_model,
                "status": "completed",
            }))),
        );
        Ok(SetModelResult {
            model,
            previous_model,
            trace_id: deps.trace_context.trace_id.to_string(),
        })
    }

    /// `setThoughtLevel(level)`.
    pub fn set_thought_level(&self, level: &str) -> Result<SetThoughtLevelResult, RuntimeError> {
        let deps = &self.deps;
        let Some(resolved) = self.current_registry_selection() else {
            return Err(RuntimeError::new(
                "当前 Session Model 不属于 Provider Registry",
            ));
        };
        let current = self
            .user_model_selection()
            .ok_or_else(|| RuntimeError::new("Select a model before choosing reasoning effort"))?;
        let resolved = match resolved {
            Some(resolved) => Some(resolved),
            None => resolve_registry_owned_model_selection(
                deps.provider_registry.as_ref(),
                &ModelSelection {
                    options: None,
                    ..current.clone()
                },
                None,
            )?,
        }
        .ok_or_else(|| RuntimeError::new("The model is not in the provider registry"))?;
        let previous_thought_level = resolve_registry_thought_level(
            Some(&resolved),
            current
                .options
                .as_ref()
                .and_then(|options| options.reasoning_level.as_deref()),
        );
        let thought_level =
            require_registry_thought_level(&resolved, level).map_err(RuntimeError::new)?;
        let next = ModelSelection {
            options: Some(ModelSelectionOptions {
                reasoning_level: Some(thought_level.clone()),
            }),
            ..current
        };
        match &deps.cli_default_selection {
            Some(default) => default.set(Some(next)),
            None => {
                AgentRuntimeCoreMethods::set_session_model_selection(&*deps.runtime, Some(next));
            }
        }
        self.persist_session_model_selection();
        deps.logger.info(
            "Session reasoning effort updated",
            Some(&self.log(json!({
                "event": "session.reasoning_effort.updated",
                "module": "bootstrap",
                "previousThoughtLevel": previous_thought_level,
                "status": "completed",
                "thoughtLevel": thought_level,
            }))),
        );
        Ok(SetThoughtLevelResult {
            previous_thought_level,
            thought_level,
            trace_id: deps.trace_context.trace_id.to_string(),
        })
    }

    /// `setLocale(locale)`.
    pub fn set_locale(&self, locale: UiLocale) -> Result<SetLocaleResult, RuntimeError> {
        let deps = &self.deps;
        let path = get_locale_config_path(&deps.config_result);
        let persisted = update_ui_locale_in_file_config(&path, locale, &deps.home)
            .map_err(|error| RuntimeError::new(error.to_string()))?;
        let next = (deps.resolve_ui_locale)(locale);
        let previous_locale = std::mem::replace(&mut *lock(&self.current_locale), next);
        deps.logger.info(
            "Session locale updated",
            Some(&self.log(json!({
                "event": "session.locale.updated",
                "locale": next,
                "module": "bootstrap",
                "previousLocale": previous_locale,
                "requestedLocale": locale,
                "status": "completed",
            }))),
        );
        Ok(SetLocaleResult {
            config_path: persisted.path,
            locale: next,
            previous_locale,
            requested_locale: locale,
            trace_id: deps.trace_context.trace_id.to_string(),
        })
    }

    /// `readUserModelSelection(deps)`.
    fn user_model_selection(&self) -> Option<ModelSelection> {
        match &self.deps.cli_default_selection {
            Some(default) => default.get(),
            None => AgentRuntimeCoreMethods::get_session_model_selection(&*self.deps.runtime),
        }
    }

    /// `currentRegistrySelection()`: `None` when the registry does not own the model
    /// (`owned: false`), `Some(None)` when it owns the provider only.
    fn current_registry_selection(&self) -> Option<Option<ResolvedRegistrySelection>> {
        let registry = self.deps.provider_registry.as_ref();
        let selection = self.user_model_selection()?;
        registry.get_provider(&selection.provider_id)?;
        Some(resolve_registry_model_selection(registry, &selection))
    }

    /// `persistSessionModelSelection(deps)`: model and level are one entry of the session, written
    /// at once. The choice is in force already, so a failed write is logged, not returned.
    fn persist_session_model_selection(&self) {
        let deps = &self.deps;
        let store = &deps.session_store;
        if !store.implements(SessionStoreOptionalMethod::SaveSessionEntry) {
            return;
        }
        let Some(selection) = self.user_model_selection() else {
            return;
        };
        let now = SystemClock::new().wall_ms();
        let mut data = json!({
            "modelId": selection.model_id,
            "providerId": selection.provider_id,
        });
        if let Some(options) = &selection.options {
            data["options"] = json!(options);
        }
        let saved = store.save_session_entry(&SessionEntryInfo {
            id: format!("{}:runtime-model-selection", deps.session_id),
            session_id: deps.session_id.clone(),
            type_: SESSION_ENTRY_MODEL_SELECTION.to_string(),
            // A setting is no activity of the user: the session stays where it is in the list.
            touch_session: Some(false),
            time: EntryTime {
                created: now,
                updated: now,
            },
            data,
        });
        if let Err(error) = saved {
            deps.logger.warn(
                "Session model selection persistence failed",
                Some(&self.log(json!({
                    "error": error.to_string(),
                    "event": "session.model_selection.persist_failed",
                    "modelId": selection.model_id,
                    "module": "bootstrap",
                    "providerId": selection.provider_id,
                    "status": "failed",
                    "thoughtLevel": selection.options.and_then(|options| options.reasoning_level),
                }))),
            );
        }
    }

    /// `options?.traceContext ?? deps.traceContext`.
    fn trace(&self, trace_context: Option<TraceContext>) -> TraceContext {
        trace_context.unwrap_or_else(|| self.deps.trace_context.clone())
    }

    fn call_options(&self, options: WorkspaceModelCallOptions) -> WorkspaceModelCallOptions {
        WorkspaceModelCallOptions {
            trace_context: Some(self.trace(options.trace_context)),
            abort_signal: options.abort_signal,
        }
    }

    fn log(&self, fields: Value) -> zc_contracts::logging::logger::LogContext {
        trace_log_context(&self.deps.trace_context, fields)
    }

    fn mcp(&self) -> Result<&Arc<dyn McpPort>, RuntimeError> {
        self.deps
            .mcp_port
            .as_ref()
            .ok_or_else(|| RuntimeError::new(MCP_DISABLED))
    }

    fn mcp_having(&self, method: McpOptionalMethod) -> Option<&Arc<dyn McpPort>> {
        self.deps
            .mcp_port
            .as_ref()
            .filter(|port| port.implements(method))
    }

    /// The port, or the error of a server without the resource method.
    fn mcp_with(
        &self,
        method: McpOptionalMethod,
        server_name: &str,
    ) -> Result<&Arc<dyn McpPort>, RuntimeError> {
        self.mcp()?;
        self.mcp_having(method).ok_or_else(|| {
            RuntimeError::new(McpResourceSubscribeUnsupportedError::new(server_name).to_string())
        })
    }

    fn list_request(&self, server_name: &str, cursor: Option<&str>) -> McpListResourcesRequest {
        McpListResourcesRequest {
            server_name: server_name.to_string(),
            cursor: cursor
                .filter(|cursor| !cursor.is_empty())
                .map(str::to_string),
            trace: Some(self.deps.trace_context.clone()),
        }
    }

    fn subscription(
        &self,
        server_name: &str,
        uri: &str,
        subscriber_key: &str,
    ) -> McpResourceSubscriptionRequest {
        McpResourceSubscriptionRequest {
            server_name: server_name.to_string(),
            uri: uri.to_string(),
            subscriber_key: subscriber_key.to_string(),
            trace: Some(self.deps.trace_context.clone()),
        }
    }
}

const GOAL_PAUSED: &str = "The active session goal is paused. Do not continue pursuing it unless the user resumes or replaces the goal.";
const GOAL_RESUMED: &str = "The session goal is active again and will be pursued.";
const GOAL_CLEARED: &str = "The session goal has been cleared. Do not continue pursuing any previous goal unless the user sets a new goal.";

fn js_trim(text: &str) -> &str {
    text.trim_matches(zc_json::number::is_js_whitespace)
}

fn log_context(fields: Value) -> zc_contracts::logging::logger::LogContext {
    serde_json::from_value(fields).unwrap_or_default()
}

fn done(result: Result<(), PortError>) -> Result<(), String> {
    result.map_err(|error| error.message())
}

/// The descriptor of a tool in the port's own list, the only place its visibility is kept.
fn find_tool(
    port: &dyn McpPort,
    server_name: &str,
    tool_name: &str,
) -> Result<Option<McpToolDescriptor>, RuntimeError> {
    Ok(port
        .list_tools()?
        .into_iter()
        .find(|tool| tool.server_name == server_name && tool.tool_name == tool_name))
}

/// `formatLegacyRuntimeModelValue(selection)`: for the parts that still work with
/// `provider/model`; not a serialized selection.
fn format_legacy_runtime_model_value(selection: Option<&ModelSelection>) -> String {
    selection.map_or_else(String::new, |selection| {
        format!("{}/{}", selection.provider_id, selection.model_id)
    })
}

/// The close of one resource and where its outcome goes, until a thread takes them.
type CloseWork = Mutex<Option<(CloseResource, mpsc::Sender<Result<(), String>>)>>;

/// Closes the resource of `work`, once.
fn close_one(work: &CloseWork) {
    let taken = lock(work).take();
    if let Some((close, sender)) = taken {
        let _ = sender.send(close());
    }
}

/// `closeSessionResources(input)`: every resource is closed at the same time under a deadline of
/// its own, so that one that hangs or fails keeps no other open; the store goes last.
///
/// Each runs on a thread of the registry named `session-close-` and the resource. A handle of the
/// registry waits without a limit, so the answer comes through a channel; one that is late runs on
/// and stays known to the registry. Where the system starts no thread, the resource is closed on
/// the caller's thread, without the limit, once the others have started (read, not tested: the
/// registry lets no test make a start fail).
pub fn close_session_resources(input: SessionResourceCloseInput) {
    let logger = input.logger;
    if let Err(message) = (input.begin_shutdown)() {
        logger.warn(
            "Failed to begin runtime shutdown",
            Some(&log_context(json!({
                "error": message,
                "event": "session.shutdown_admission.failed",
            }))),
        );
    }
    let timeout_ms = input
        .timeout_ms
        .unwrap_or(DEFAULT_SESSION_RESOURCE_CLOSE_TIMEOUT_MS)
        .max(1);
    let limit = Duration::from_millis(timeout_ms.unsigned_abs());
    let started = std::time::Instant::now();
    let mut not_started = Vec::new();
    let running: Vec<(&str, mpsc::Receiver<Result<(), String>>)> = input
        .resources
        .into_iter()
        .map(|(name, close)| {
            let (sender, receiver) = mpsc::channel();
            // A start that fails drops its closure: the close itself has to outlive it.
            let work = Arc::new(Mutex::new(Some((close, sender))));
            let of_the_thread = work.clone();
            let started = zc_rt::registry::Registry::global()
                .try_spawn(&format!("session-close-{name}"), move || {
                    close_one(&of_the_thread)
                });
            if started.is_err() {
                not_started.push(work);
            }
            (name, receiver)
        })
        .collect();
    for work in not_started {
        // A panic drops the sender, and the loop below tells of it.
        let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| close_one(&work)));
    }
    for (name, outcome) in running {
        let failed = |message: String| {
            logger.warn(
                "Session resource close failed",
                Some(&log_context(json!({
                    "error": message,
                    "event": "session.resource_close.failed",
                    "resource": name,
                }))),
            );
        };
        match outcome.recv_timeout(limit.saturating_sub(started.elapsed())) {
            Ok(Ok(())) => {}
            Ok(Err(message)) => failed(message),
            Err(mpsc::RecvTimeoutError::Disconnected) => failed("the close panicked".to_string()),
            Err(mpsc::RecvTimeoutError::Timeout) => logger.warn(
                "Session resource close timed out",
                Some(&log_context(json!({
                    "event": "session.resource_close.timed_out",
                    "resource": name,
                    "timeoutMs": timeout_ms,
                }))),
            ),
        }
    }
    if let Some(Err(message)) = input.close_session_store.map(|close| close()) {
        logger.warn(
            "Failed to close session store",
            Some(&log_context(json!({
                "error": message,
                "event": "session.resource_close.failed",
                "resource": "session_store",
            }))),
        );
    }
}

#[cfg(test)]
mod tests {
    use zc_adapters::config::config_factory::{ConfigFactoryOptions, create_config};
    use zc_contracts::logging::logger::LogContext;
    use zc_core::runtime::types::AgentRuntimeConfig;

    use super::*;
    use crate::app::create_app::{CreateAgentRuntimeInput, create_agent_runtime};
    use crate::app::runtime_config::tests::{options, scratch};
    use crate::app::session_store::open_startup_session_store;
    use crate::mcp_config::tests::{StatusCase, now, recorded_form, status_cases};
    use crate::startup_logging::{StartupTimer, startup_now};

    struct Quiet;

    impl Logger for Quiet {
        fn debug(&self, _message: &str, _context: Option<&LogContext>) {}
        fn info(&self, _message: &str, _context: Option<&LogContext>) {}
        fn warn(&self, _message: &str, _context: Option<&LogContext>) {}
        fn error(
            &self,
            _message: &str,
            _error: Option<&(dyn std::error::Error + 'static)>,
            _context: Option<&LogContext>,
        ) {
        }
        fn child(&self, _context: &LogContext) -> Arc<dyn Logger> {
            Arc::new(Quiet)
        }
    }

    /// Keeps the resource and the event of each warning.
    #[derive(Clone, Default)]
    struct Warnings(Arc<Mutex<Vec<Value>>>);

    impl Logger for Warnings {
        fn debug(&self, _message: &str, _context: Option<&LogContext>) {}
        fn info(&self, _message: &str, _context: Option<&LogContext>) {}
        fn warn(&self, _message: &str, context: Option<&LogContext>) {
            let context = json!(context);
            let told = json!([context["resource"], context["event"], context["error"]]);
            lock(&self.0).push(told);
        }
        fn error(
            &self,
            _message: &str,
            _error: Option<&(dyn std::error::Error + 'static)>,
            _context: Option<&LogContext>,
        ) {
        }
        fn child(&self, _context: &LogContext) -> Arc<dyn Logger> {
            Arc::new(self.clone())
        }
    }

    /// The hard limit of every wait of the test of the threads.
    const LIMIT: Duration = Duration::from_secs(20);

    /// A close that tells the name of its thread, then waits at its gate, then tells its end.
    fn gated(told: &mpsc::Sender<String>) -> (CloseResource, mpsc::Sender<()>) {
        let (open, gate) = mpsc::channel();
        let told = told.clone();
        let close = move || {
            let name = std::thread::current().name().map(str::to_string);
            let _ = told.send(name.unwrap_or_else(|| "no name".to_string()));
            let _ = gate.recv_timeout(LIMIT);
            let _ = told.send("an end".to_string());
            Ok(())
        };
        (Box::new(close), open)
    }

    /// Runs the close on a thread of its own; the receiver gets its answer.
    fn closing(
        resources: Vec<(&'static str, CloseResource)>,
        told: &mpsc::Sender<String>,
        warnings: &Warnings,
        timeout_ms: i64,
    ) -> mpsc::Receiver<()> {
        let (sender, answer) = mpsc::channel();
        let (told, logger) = (told.clone(), Arc::new(warnings.clone()));
        std::thread::spawn(move || {
            close_session_resources(SessionResourceCloseInput {
                begin_shutdown: Box::new(|| Ok(())),
                resources,
                close_session_store: Some(Box::new(move || {
                    let _ = told.send("the store".to_string());
                    Ok(())
                })),
                logger,
                timeout_ms: Some(timeout_ms),
            });
            let _ = sender.send(());
        });
        answer
    }

    /// Each resource is closed on a thread that the registry knows by name; one that hangs is left
    /// behind and still known. A resource whose thread cannot be started is not tested: the
    /// registry lets no test make a start fail.
    #[test]
    fn the_threads_of_the_close_are_known_by_name() {
        let mut wrong = Vec::new();
        let mut check = |what: &str, got: Value, want: Value| {
            if got != want {
                wrong.push(format!("{what}: {got}"));
            }
        };
        let (told, telling) = mpsc::channel();
        let next = || telling.recv_timeout(LIMIT).expect("a word in time");
        let is_live = |name: &str| zc_rt::registry::live().iter().any(|live| live == name);
        // The registry is that of the whole process: no other test closes a resource of these
        // names, and none is used twice here, so a live thread is the one that is meant.
        let resources = ["named_close_a", "named_close_b", "named_close_c"];
        let (late, panicking) = ("named_close_late", "named_close_panicking");
        let thread_of = |resource: &str| format!("session-close-{resource}");
        let names = resources.map(thread_of);

        let warnings = Warnings::default();
        let (resources, gates): (Vec<_>, Vec<_>) = resources
            .into_iter()
            .map(|name| {
                let (close, open) = gated(&told);
                ((name, close), open)
            })
            .unzip();
        let answer = closing(resources, &told, &warnings, 20_000);
        let mut begun = [next(), next(), next()];
        begun.sort();
        check("the names inside", json!(begun), json!(names));
        let live = names.each_ref().map(|name| is_live(name));
        check("the registry", json!(live), json!([true, true, true]));
        for gate in &gates {
            gate.send(()).expect("the gate opens");
        }
        let rest = [next(), next(), next(), next()];
        let want = json!(["an end", "an end", "an end", "the store"]);
        check("the store is last", json!(rest), want);
        answer.recv_timeout(LIMIT).expect("the first answer");
        check("no warning", json!(*lock(&warnings.0)), json!([]));

        let (close, gate) = gated(&told);
        let answer = closing(vec![(late, close)], &told, &warnings, 50);
        let late_thread = thread_of(late);
        check(
            "the name of the late one",
            json!(next()),
            json!(late_thread),
        );
        check("the store does not wait", json!(next()), json!("the store"));
        answer.recv_timeout(LIMIT).expect("the late answer");
        check("left behind", json!(is_live(&late_thread)), json!(true));
        gate.send(()).expect("the gate opens");
        check("the late end", json!(next()), json!("an end"));

        let panics: CloseResource = Box::new(|| panic!("planted by the test"));
        let answer = closing(vec![(panicking, panics)], &told, &warnings, 20_000);
        answer.recv_timeout(LIMIT).expect("the last answer");
        check("the store after a panic", json!(next()), json!("the store"));
        let want = json!([
            [late, "session.resource_close.timed_out", null],
            [
                panicking,
                "session.resource_close.failed",
                "the close panicked"
            ],
        ]);
        check("the warnings", json!(*lock(&warnings.0)), want);
        assert!(wrong.is_empty(), "{wrong:#?}");
    }

    /// The deps of a session of its own under the scratch directory: no provider, no MCP server.
    fn deps() -> CreateSessionFacadeDeps {
        let home = scratch("session-facade-home");
        let working_directory = scratch("session-facade");
        let config_result = Arc::new(create_config(&ConfigFactoryOptions {
            skip_user_config: true,
            working_directory: Some(working_directory.clone()),
            home: home.clone(),
            ..ConfigFactoryOptions::default()
        }));
        let timer = Arc::new(StartupTimer::new(
            Arc::new(Quiet),
            LogContext::default(),
            Arc::new(startup_now),
            None,
        ));
        let session_store: Arc<dyn SessionStorePort> = Arc::new(
            open_startup_session_store(&config_result, &home, &timer)
                .expect("the session store opens"),
        );
        let options = options(false);
        let provider_registry = options.provider_registry.clone();
        let session_id: SessionId = "ses_facade".to_string();
        let trace_context = TraceContext::new("trace_facade");
        let runtime = create_agent_runtime(&CreateAgentRuntimeInput {
            session_id: session_id.clone(),
            runtime_config: AgentRuntimeConfig::default(),
            options,
            config_result: config_result.clone(),
            session_store: Some(session_store.clone()),
            session_mailbox_port: None,
            logger: None,
            execution_port: None,
            workspace_hook_admission: None,
            workspace_hook_snapshot: None,
            file_system_port: None,
            http_client_port: None,
            image_processor_port: None,
            pdf_document_port: None,
            artifact_store: None,
            mcp_port: None,
            model_factory: Arc::new(|_| Err(RuntimeError::new("no model in this test"))),
            model_io_dir: None,
            permission_service: None,
            app_version: None,
            trace_context: trace_context.clone(),
            home_directory: Some(home.clone()),
            extra_resolved_skill_roots: Vec::new(),
            disabled_skill_paths: Vec::new(),
            workflow_port: None,
        })
        .expect("the runtime constructs");
        CreateSessionFacadeDeps {
            cli_default_selection: None,
            close_dynamic_workflow_runs: None,
            close_script_workflows: None,
            close_node_repl_browser_broker: None,
            close_session_store: None,
            config_result,
            configured_mcp_servers: JsRecord::new(),
            configured_default_model_selection: None,
            execution_port: None,
            home,
            local_setting_store: None,
            logger: Arc::new(Quiet),
            mcp_port: None,
            owns_execution_port: false,
            owns_mcp_port: false,
            prepare_user_execution_boundary: Arc::new(|_| Ok(())),
            prepare_resume: Arc::new(|_| Ok(())),
            project_id: AgentRuntimeCoreMethods::get_project_id(&*runtime),
            provider_registry,
            resolve_ui_locale: Arc::new(|_| resolve_locale(None, None)),
            runtime,
            session_id,
            session_store,
            trace_context,
            untrusted_project_mcp_servers: BTreeSet::new(),
            working_directory,
        }
    }

    /// Keeps the text and the whole context of each warning, in the row of the closes.
    #[derive(Clone, Default)]
    struct Told(Arc<Mutex<Vec<Value>>>);

    impl Told {
        fn add(&self, what: Value) {
            lock(&self.0).push(what);
        }
    }

    impl Logger for Told {
        fn debug(&self, _message: &str, _context: Option<&LogContext>) {}
        fn info(&self, _message: &str, _context: Option<&LogContext>) {}
        fn warn(&self, message: &str, context: Option<&LogContext>) {
            self.add(json!(["warned", message, context]));
        }
        fn error(
            &self,
            _message: &str,
            _error: Option<&(dyn std::error::Error + 'static)>,
            _context: Option<&LogContext>,
        ) {
        }
        fn child(&self, _context: &LogContext) -> Arc<dyn Logger> {
            Arc::new(self.clone())
        }
    }

    /// Of the port alone, no row of the original: behind the stop of the dynamic workflow runs,
    /// before the resources, with the limit of a resource, and one warning for what is left.
    #[test]
    fn the_script_workflows_are_closed_between_the_dynamic_runs_and_the_resources() {
        let deps = deps();
        let mut wrong = Vec::new();
        for left in [0, 3] {
            let told = Told::default();
            let (runs, scripts, broker) = (told.clone(), told.clone(), told.clone());
            let facade = create_session_facade(CreateSessionFacadeDeps {
                close_dynamic_workflow_runs: Some(Arc::new(move || {
                    runs.add(json!("the dynamic runs"));
                    Ok(())
                })),
                close_script_workflows: Some(Arc::new(move |limit| {
                    scripts.add(json!(["the script workflows", limit.as_millis() as u64]));
                    left
                })),
                close_node_repl_browser_broker: Some(Arc::new(move || {
                    broker.add(json!("a resource"));
                    Ok(())
                })),
                logger: Arc::new(told.clone()),
                ..deps.clone()
            });
            facade.close();
            let mut wanted = vec![
                json!("the dynamic runs"),
                json!(["the script workflows", 6_000]),
            ];
            if left > 0 {
                wanted.push(json!([
                    "warned",
                    "Script workflow runs had not ended; continuing to close resources",
                    log_context(json!({
                        "event": "script_workflow.close_incomplete",
                        "module": "bootstrap.app",
                        "runCount": left,
                    })),
                ]));
            }
            wanted.push(json!("a resource"));
            let told = lock(&told.0).clone();
            if told != wanted {
                wrong.push(format!("{left} left: {told:?}"));
            }
        }
        assert!(wrong.is_empty(), "{wrong:#?}");
    }

    /// Every case of lanes/t23/mcp_statuses_probe.out, through the facade as the probe asked it.
    #[test]
    fn the_mcp_servers_are_listed_as_in_the_original() {
        let deps = deps();
        for StatusCase {
            name,
            servers,
            untrusted,
            port,
            answer,
        } in status_cases()
        {
            let facade = create_session_facade(CreateSessionFacadeDeps {
                configured_mcp_servers: servers,
                mcp_port: port,
                untrusted_project_mcp_servers: untrusted,
                ..deps.clone()
            });
            let started_at = now();
            let listed = facade.list_mcp_servers().map_err(|error| error.message());
            assert_eq!(recorded_form(listed, &started_at), answer, "{name}");
        }
    }
}
