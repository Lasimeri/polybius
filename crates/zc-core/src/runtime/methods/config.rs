//! Port of `apps/zcode-cli/packages/core/src/runtime/methods/config.ts` (295 lines): the
//! runtime's configuration methods. Lane t4, BRIEF-4 part 2.
//!
//! The runtime the original's functions take as `this` (`AgentRuntimeInternal`,
//! `runtime/internal.ts`) is not ported yet (`runtime/internal.rs` and `runtime/types.rs` are
//! skeletons). As `compact_active.rs` does, each method with logic of its own is a free function
//! over a small host trait that names exactly the runtime members it reads and writes; the
//! original's callees that are not ported yet are host methods too, each named with its file:
//! - [`update_config`], [`get_mode`], [`get_plan_enabled`] ([`ConfigUpdateHost`]: the config's
//!   `mode`, `planEnabled`, `language`, `outputStyle`; `needsPlanModeExitReminder`; whether a turn
//!   is active; `rebuildContextPrefix`, `runtime/methods/context-refresh.ts`). The execution state
//!   is `zc_shared::execution_state::resolve_execution_state` (legacy `"plan"`, unknown modes).
//! - [`get_active_turn_info`] ([`ActiveTurnSource`]).
//! - [`get_tools`], [`invalidate_tool_cache`] ([`RuntimeToolsHost`]: the tool cache, the
//!   registry's contracts; `filterEmbeddedSearchRuntimeVisibleTools`,
//!   `runtime/methods/embedded-search-branch.ts`; `resolveToolSearchMode`,
//!   `tool/search/exposure.ts`; `projectToolModelContract`, `tool/model-contract.ts`). The
//!   provider order is the ported `tool::provider_visible_order`.
//! - [`notify_external_child_session_event`] ([`ChildEventHost`]: `notifyEventSinks`, notify
//!   only, never append; `mirrorSubagentInteractionEvent`, `subagent/tool-event-mirror.ts`).
//! - [`get_context_builder`] ([`ContextBuilderHost`]).
//! - [`get_pending_permission_requests`] ([`PermissionBrokerView`]).
//!
//! The rest of the file has no logic of its own: plain members of the runtime (`getToolRegistry`,
//! `getToolExecutor`, `getSessionEventStore`, `getSessionId`, `getProjection` =
//! `rebuildProjection`, `subscribeEvents` = add to the sink set and return its removal,
//! `setWorkingDirectory`, `getSessionModelSelection` / `setSessionModelSelection` = a clone of
//! the stored selection, clearing allowed) and one-line delegations to files that are not ported
//! (`setExecutionState` -> `applyRuntimeExecutionState`, `runtime/execution-state.ts`;
//! `initializeSessionShellEnvironmentIfNeeded`, `getSessionShellSelection` ->
//! `runtime/methods/session-shell-environment.ts`; `ensureSessionPersistedForExternalActivity`
//! -> `ensureSessionPersisted` with the root trace by default; `createChildClientPorts`, which is
//! [`on_runtime::create_child_client_ports`]; `getProjectId` -> `projectIdFromDirectory(
//! workspaceRoot)`, `runtime/helpers/project.ts`, whose pinned port today is lane t2's
//! `polybius::chat_store::project_id_from_directory`). They become members of the runtime when
//! `internal.rs` is ported.
//!
//! Differences from the TypeScript: the methods block instead of returning promises; the config
//! fields are typed ([`RuntimeConfigFields`]): a key written with `undefined` (the original's
//! `outputStyle: undefined`) is an absent value here, which reads the same; the original's
//! `getPendingPermissionRequests` without a broker dies on the engine's `TypeError`, which is the
//! error text here ([`NO_PERMISSION_BROKER_ERROR`]).
//!
//! Every expected value of the tests was printed by the original:
//! `lanes/t4/runtime_config_probe.ts` (printout `lanes/t4/scratch/runtime-config-out/
//! 1796189045558.txt`, 72 lines, embedded in the tests).

use zc_shared::execution_state::{ExecutionState, ExecutionStateInput, resolve_execution_state};

use crate::context::types::OutputStylePromptConfig;
use crate::tool::provider_visible_order::order_provider_visible_tool_contracts;

/// The fields of `AgentRuntimeConfig` these methods read and write.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct RuntimeConfigFields {
    /// `mode` as stored (a `CollaborationMode`; the legacy `"plan"` may still be there).
    pub mode: Option<String>,
    /// `planEnabled`.
    pub plan_enabled: Option<bool>,
    /// `language`.
    pub language: Option<String>,
    /// `outputStyle`.
    pub output_style: Option<OutputStylePromptConfig>,
}

/// `Pick<AgentRuntimeConfig, "mode" | "planEnabled" | "language" | "outputStyle">`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct RuntimeConfigPatch {
    /// `mode` (`undefined`: not changed).
    pub mode: Option<String>,
    /// `planEnabled` (`undefined`: not changed).
    pub plan_enabled: Option<bool>,
    /// `language` (`undefined`: not changed; `""` is a change).
    pub language: Option<String>,
    /// `"outputStyle" in patch`: `Some(None)` clears the style, `None` leaves it.
    pub output_style: Option<Option<OutputStylePromptConfig>>,
}

/// The runtime members [`update_config`] reads and writes.
pub trait ConfigUpdateHost {
    /// `this.config`.
    fn config_mut(&mut self) -> &mut RuntimeConfigFields;
    /// `this.needsPlanModeExitReminder = value`.
    fn set_needs_plan_mode_exit_reminder(&mut self, value: bool);
    /// `this.activeTurn !== undefined`.
    fn has_active_turn(&self) -> bool;
    /// `rebuildContextPrefix(this)` (`runtime/methods/context-refresh.ts`).
    fn rebuild_context_prefix(&mut self);
}

fn execution_state_of(config: &RuntimeConfigFields) -> ExecutionState {
    resolve_execution_state(
        &ExecutionStateInput {
            mode: config.mode.clone(),
            plan_enabled: config.plan_enabled,
        },
        None,
    )
}

/// `updateConfig(patch)`: a mode or plan change resolves the execution state against the current
/// one (and asks for the plan-mode exit reminder when planning was switched off, clears it when
/// switched on); a language or output style change rebuilds the context prefix unless a turn
/// is active (once per changed key).
pub fn update_config<H: ConfigUpdateHost + ?Sized>(host: &mut H, patch: &RuntimeConfigPatch) {
    if patch.mode.is_some() || patch.plan_enabled.is_some() {
        let previous = execution_state_of(host.config_mut());
        let next = resolve_execution_state(
            &ExecutionStateInput {
                mode: patch.mode.clone(),
                plan_enabled: patch.plan_enabled,
            },
            Some(previous),
        );
        let config = host.config_mut();
        config.mode = Some(next.mode.as_str().to_string());
        config.plan_enabled = Some(next.plan_enabled);
        if previous.plan_enabled != next.plan_enabled {
            host.set_needs_plan_mode_exit_reminder(!next.plan_enabled);
        }
    }
    if let Some(language) = &patch.language {
        host.config_mut().language = Some(language.clone());
        if !host.has_active_turn() {
            host.rebuild_context_prefix();
        }
    }
    if let Some(output_style) = &patch.output_style {
        host.config_mut().output_style = output_style.clone();
        if !host.has_active_turn() {
            host.rebuild_context_prefix();
        }
    }
}

/// `getMode()`: the stored mode as it is, `"build"` when none.
pub fn get_mode(config: &RuntimeConfigFields) -> &str {
    config.mode.as_deref().unwrap_or("build")
}

/// `getPlanEnabled()`: the resolved plan flag (the legacy mode `"plan"` means planning unless
/// `planEnabled` says otherwise).
pub fn get_plan_enabled(config: &RuntimeConfigFields) -> bool {
    execution_state_of(config).plan_enabled
}

/// `ActiveTurnKind`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ActiveTurnKind {
    /// `"regular"`.
    Regular,
    /// `"compact"`.
    Compact,
    /// `"rewind"`.
    Rewind,
}

/// `ActiveTurnInfo`.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ActiveTurnInfo {
    /// The kind of turn.
    pub kind: ActiveTurnKind,
    /// The turn's input id (`TurnStarted.inputId`), when it has one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub input_id: Option<String>,
    /// The number of inputs queued behind it.
    pub queue_length: usize,
    /// Whether it accepts steering.
    pub steerable: bool,
    /// The turn id.
    pub turn_id: String,
}

/// The part of the runtime's active turn [`get_active_turn_info`] reads.
pub trait ActiveTurnSource {
    /// `kind`.
    fn kind(&self) -> ActiveTurnKind;
    /// `inputId`.
    fn input_id(&self) -> Option<&str>;
    /// `pendingInputs.length`.
    fn pending_input_count(&self) -> usize;
    /// `steerable`.
    fn steerable(&self) -> bool;
    /// `turnId`.
    fn turn_id(&self) -> &str;
}

/// `getActiveTurnInfo()`.
pub fn get_active_turn_info<T: ActiveTurnSource + ?Sized>(
    active_turn: Option<&T>,
) -> Option<ActiveTurnInfo> {
    let turn = active_turn?;
    Some(ActiveTurnInfo {
        kind: turn.kind(),
        input_id: turn.input_id().map(str::to_string),
        queue_length: turn.pending_input_count(),
        steerable: turn.steerable(),
        turn_id: turn.turn_id().to_string(),
    })
}

/// The tool search mode that hides the two search tools (`ResolvedToolSearchMode` `"off"`).
pub const TOOL_SEARCH_MODE_OFF: &str = "off";

/// The runtime members and callees [`get_tools`] uses.
pub trait RuntimeToolsHost {
    /// `Model`.
    type Model;
    /// `ModelToolContract`.
    type Tool;
    /// The tool's name.
    fn tool_name(tool: &Self::Tool) -> &str;
    /// `this.cachedTools` (`None`: `null`).
    fn cached_tools(&mut self) -> &mut Option<Vec<Self::Tool>>;
    /// `this.registry.toContracts()`.
    fn registry_contracts(&mut self) -> Vec<Self::Tool>;
    /// `filterEmbeddedSearchRuntimeVisibleTools(this, tools)`
    /// (`runtime/methods/embedded-search-branch.ts`).
    fn filter_embedded_search_visible_tools(&self, tools: Vec<Self::Tool>) -> Vec<Self::Tool>;
    /// `resolveToolSearchMode(model, this.config.toolSearch?.mode)` (`tool/search/exposure.ts`):
    /// `"off"`, `"local"` or `"native"`, or the message it throws.
    fn tool_search_mode(&self, model: &Self::Model) -> Result<String, String>;
    /// `model.properties.supportsNativeWebSearch`.
    fn supports_native_web_search(&self, model: &Self::Model) -> bool;
    /// `projectToolModelContract(tool, this.registry.get(tool.name), { model })`
    /// (`tool/model-contract.ts`).
    fn project_tool(&self, tool: &Self::Tool, model: Option<&Self::Model>) -> Self::Tool;
}

/// `getTools(model)`: the runtime-visible tools (cached once from the registry: the embedded
/// search filter, then the provider order), then per call: ToolSearch and DeferredToolCall only
/// when a model is given and its tool search mode is not off (no model: kept), WebSearch only
/// when no model is given or it searches natively, each projected for the model. The error is
/// the one `resolveToolSearchMode` throws (asked only when a search tool is in the list).
pub fn get_tools<H: RuntimeToolsHost + ?Sized>(
    host: &mut H,
    model: Option<&H::Model>,
) -> Result<Vec<H::Tool>, String> {
    if host.cached_tools().is_none() {
        let contracts = host.registry_contracts();
        let visible = filter_runtime_visible_tools(host, contracts);
        *host.cached_tools() = Some(visible);
    }
    let cached = host.cached_tools().take().unwrap_or_default();
    let mut search_mode: Option<Result<bool, String>> = None;
    let mut result = Vec::new();
    let mut failure = None;
    for tool in &cached {
        let name = H::tool_name(tool);
        if (name == "ToolSearch" || name == "DeferredToolCall")
            && let Some(model) = model
        {
            let on = search_mode.get_or_insert_with(|| {
                host.tool_search_mode(model)
                    .map(|mode| mode != TOOL_SEARCH_MODE_OFF)
            });
            match on {
                Ok(true) => {}
                Ok(false) => continue,
                Err(message) => {
                    failure = Some(message.clone());
                    break;
                }
            }
        }
        if name == "WebSearch"
            && let Some(model) = model
            && !host.supports_native_web_search(model)
        {
            continue;
        }
        result.push(host.project_tool(tool, model));
    }
    *host.cached_tools() = Some(cached);
    match failure {
        Some(message) => Err(message),
        None => Ok(result),
    }
}

/// `invalidateToolCache()`.
pub fn invalidate_tool_cache<H: RuntimeToolsHost + ?Sized>(host: &mut H) {
    *host.cached_tools() = None;
}

/// `filterRuntimeVisibleTools`: the toolset decides the set, the provider order the output.
fn filter_runtime_visible_tools<H: RuntimeToolsHost + ?Sized>(
    host: &H,
    tools: Vec<H::Tool>,
) -> Vec<H::Tool> {
    let visible = host.filter_embedded_search_visible_tools(tools);
    order_provider_visible_tool_contracts(visible, H::tool_name)
}

/// The runtime members and callees [`notify_external_child_session_event`] uses.
pub trait ChildEventHost {
    /// `SessionEvent`.
    type Event;
    /// `TraceContext` (its `sessionId` is given separately).
    type Trace: Clone;
    /// `ChildClientPortsContext`.
    type InteractionOrigin;
    /// `this.rootTraceContext`.
    fn root_trace_context(&self) -> Self::Trace;
    /// `this.sessionId`.
    fn session_id(&self) -> String;
    /// `this.notifyEventSinks(event, { ...trace, sessionId })`: notify, never append.
    fn notify_event_sinks(&mut self, event: &Self::Event, trace: &Self::Trace, session_id: &str);
    /// `mirrorSubagentInteractionEvent(event, { ...origin, parentSessionId })`
    /// (`subagent/tool-event-mirror.ts`).
    fn mirror_subagent_interaction_event(
        &self,
        event: &Self::Event,
        origin: &Self::InteractionOrigin,
        parent_session_id: &str,
    ) -> Option<Self::Event>;
}

/// The input of [`notify_external_child_session_event`].
pub struct ExternalChildSessionEvent<'a, H: ChildEventHost + ?Sized> {
    /// `childSessionId`.
    pub child_session_id: &'a str,
    /// `event`.
    pub event: &'a H::Event,
    /// `traceContext` (default: the root trace).
    pub trace_context: Option<H::Trace>,
    /// `interactionOrigin`.
    pub interaction_origin: Option<&'a H::InteractionOrigin>,
}

/// `notifyExternalChildSessionEvent(input)`: a child runtime built outside the class (it stored
/// the event under its own session id) fans its event out to this runtime's sinks under the
/// child's session id; with an interaction origin, the mirrored interaction (if the event is
/// one) goes out once more under this runtime's session id. Nothing is appended.
pub fn notify_external_child_session_event<H: ChildEventHost + ?Sized>(
    host: &mut H,
    input: ExternalChildSessionEvent<'_, H>,
) {
    let trace = input
        .trace_context
        .unwrap_or_else(|| host.root_trace_context());
    host.notify_event_sinks(input.event, &trace, input.child_session_id);
    let Some(origin) = input.interaction_origin else {
        return;
    };
    let parent = host.session_id();
    let Some(mirrored) = host.mirror_subagent_interaction_event(input.event, origin, &parent)
    else {
        return;
    };
    host.notify_event_sinks(&mirrored, &trace, &parent);
}

/// The runtime members [`get_context_builder`] uses.
pub trait ContextBuilderHost {
    /// `ContextBuilder`.
    type Builder;
    /// The config-only context snapshot.
    type Snapshot;
    /// `this.contextBuilder`.
    fn context_builder(&mut self) -> &mut Option<Self::Builder>;
    /// `this.workingDirectory`.
    fn working_directory(&self) -> String;
    /// `this.createConfigOnlyContextSnapshot(workingDirectory)`.
    fn create_config_only_context_snapshot(&self, working_directory: &str) -> Self::Snapshot;
    /// `this.createContextBuilderFromSnapshot(snapshot, memoryRoot, { persistEnvInfo })`.
    fn create_context_builder_from_snapshot(
        &self,
        snapshot: Self::Snapshot,
        memory_root: Option<&str>,
        persist_env_info: bool,
    ) -> Self::Builder;
}

/// `getContextBuilder()`: the runtime's builder, created once from the config-only snapshot of
/// the working directory (no memory root, `persistEnvInfo: false`) when there is none; a
/// synchronous preview builder that never initializes the message history.
pub fn get_context_builder<H: ContextBuilderHost + ?Sized>(host: &mut H) -> &mut H::Builder {
    if host.context_builder().is_none() {
        let working_directory = host.working_directory();
        let snapshot = host.create_config_only_context_snapshot(&working_directory);
        let builder = host.create_context_builder_from_snapshot(snapshot, None, false);
        return host.context_builder().insert(builder);
    }
    host.context_builder()
        .as_mut()
        .expect("the context builder exists")
}

/// The engine's error of the original's `getPendingPermissionRequests` on a runtime without a
/// permission broker (`isInspectablePermissionBroker(undefined)` reads a member of `undefined`),
/// in node's wording as recorded under v26.15.0 (24.14.0 is not measured).
pub const NO_PERMISSION_BROKER_ERROR: &str =
    "Cannot read properties of undefined (reading 'listPendingRequests')";

/// A permission broker as [`get_pending_permission_requests`] sees it.
pub trait PermissionBrokerView {
    /// `PermissionBrokerRequest`.
    type Request;
    /// `listPendingRequests()` of an inspectable broker; `None` when the broker has no such
    /// function (`isInspectablePermissionBroker` is false).
    fn list_pending_requests(&self) -> Option<Vec<Self::Request>>;
}

/// `getPendingPermissionRequests()`: the pending requests of an inspectable broker, else none.
pub fn get_pending_permission_requests<B: PermissionBrokerView + ?Sized>(
    broker: Option<&B>,
) -> Result<Vec<B::Request>, &'static str> {
    let broker = broker.ok_or(NO_PERMISSION_BROKER_ERROR)?;
    Ok(broker.list_pending_requests().unwrap_or_default())
}

/// The original's functions of config.ts over the runtime (`this` is `runtime: &AgentRuntime`),
/// lane t5, seventh run. They live in this inner module because the screen's cores above hold
/// the same names (`get_mode`, `get_plan_enabled`, `get_tools`, ...) with other signatures that
/// stay as they are; a caller inside the runtime writes
/// `crate::runtime::methods::config::on_runtime::get_plan_enabled(runtime)`. Where a core above
/// holds the logic, the function here reads the fields under one lock and calls it. Every
/// signature is the one of the trait method of the same name (internal_methods.rs).
pub mod on_runtime {
    use std::sync::Arc;

    use zc_contracts::interfaces::session_port::{
        CollaborationMode, SessionEventSink, SessionEventStorePort, SessionProjection,
    };
    use zc_contracts::interfaces::shared::{ProjectId, SessionId};
    use zc_shared::model_selection::ModelSelection;

    use zc_contracts::interfaces::permission_port::PermissionBrokerRequest;
    use zc_contracts::tracing::tracer::TraceContext;
    use zc_shared::execution_state::{ExecutionStateInput, resolve_execution_state};

    use super::RuntimeConfigFields;
    use crate::runtime::agent_runtime::AgentRuntime;
    use crate::runtime::execution_state::{
        ExecutionStateChangeCause, ExecutionStateChangeInput, ExecutionStateChangeSource,
        apply_runtime_execution_state,
    };
    use crate::runtime::helpers::child_client_ports::{
        ChildClientPortsContext, ClientFacingPorts, derive_child_client_ports,
    };
    use crate::runtime::helpers::permission_broker::is_inspectable_permission_broker;
    use crate::runtime::helpers::project::project_id_from_directory;
    use crate::runtime::internal_methods::Unsubscribe;
    use crate::runtime::internal_methods::{
        AgentRuntimeConfigUpdate, ContextBuilderFromSnapshotOptions, EnsureSessionPersistedOptions,
        SetExecutionStateInput,
    };
    use crate::runtime::methods::context::{
        create_config_only_context_snapshot, create_context_builder_from_snapshot,
    };
    use crate::runtime::methods::context_refresh::{
        RebuildContextPrefixOptions, rebuild_context_prefix,
    };
    use crate::runtime::methods::events::ensure_session_persisted;
    use crate::runtime::methods::message_persistence::rebuild_projection;
    use crate::runtime::model_selection::clone_model_selection;
    use crate::runtime::types::RuntimeContextBuilder;
    use crate::runtime::types::{ActiveTurnInfo, RuntimeError};
    use crate::subagent::interaction_origin::SubagentInteractionOriginContext;
    use crate::tool::executor::types::ToolExecutor;
    use crate::tool::registry::ToolRegistry;
    use crate::tool::search::exposure::ResolvedToolSearchModeName;

    /// The config fields the screen's cores read, taken from the runtime's config.
    fn config_fields(runtime: &AgentRuntime) -> RuntimeConfigFields {
        let internal = runtime.lock();
        RuntimeConfigFields {
            mode: internal.config.mode.and_then(|mode| {
                serde_json::to_value(mode)
                    .ok()
                    .and_then(|mode| mode.as_str().map(str::to_string))
            }),
            plan_enabled: internal.config.plan_enabled,
            language: None,
            output_style: None,
        }
    }

    /// `getMode()`: `this.config.mode ?? "build"`.
    pub fn get_mode(runtime: &AgentRuntime) -> CollaborationMode {
        runtime
            .lock()
            .config
            .mode
            .unwrap_or(CollaborationMode::Build)
    }

    /// `getPlanEnabled()`: `resolveExecutionState(this.config).planEnabled`.
    pub fn get_plan_enabled(runtime: &AgentRuntime) -> bool {
        super::get_plan_enabled(&config_fields(runtime))
    }

    /// `getSessionModelSelection()`: a clone of the stored selection.
    pub fn get_session_model_selection(runtime: &AgentRuntime) -> Option<ModelSelection> {
        runtime
            .lock()
            .session_model_selection
            .as_ref()
            .map(clone_model_selection)
    }

    /// `setSessionModelSelection(selection)`: a resume or a configuration refresh may clear a
    /// stale selection; an unbound session must not borrow the default model, and the active
    /// model of a running turn is not touched.
    pub fn set_session_model_selection(runtime: &AgentRuntime, selection: Option<ModelSelection>) {
        runtime.lock().session_model_selection = selection.as_ref().map(clone_model_selection);
    }

    /// `getProjectId()`: a `cd` of Bash changes the execution cwd, but the project identity must
    /// not drift with it.
    pub fn get_project_id(runtime: &AgentRuntime) -> ProjectId {
        let workspace_root = runtime.lock().workspace_root.clone();
        project_id_from_directory(&workspace_root)
    }

    /// The workspace identity that the runtime's memory configuration holds at this moment. A
    /// function of the port alone: the original shares the `memory` object between the factory's
    /// configuration and the runtime's, so a resume that writes it is seen by both; here the
    /// runtime owns its copy. It takes the runtime's lock, so no caller may hold that lock.
    pub fn get_memory_workspace_identity(runtime: &AgentRuntime) -> Option<String> {
        let guard = runtime.lock();
        let memory = guard.config.memory.as_ref()?;
        memory.workspace_identity.clone()
    }

    /// `setWorkingDirectory(cwd)`: the persisted Bash cwd affects only this runtime's session,
    /// never the workspace identity.
    pub fn set_working_directory(runtime: &AgentRuntime, cwd: &str) {
        runtime.lock().working_directory = cwd.to_string();
    }

    /// `getActiveTurnInfo()`.
    pub fn get_active_turn_info(runtime: &AgentRuntime) -> Option<ActiveTurnInfo> {
        let internal = runtime.lock();
        let active_turn = internal.active_turn.as_ref()?;
        Some(ActiveTurnInfo {
            kind: active_turn.kind,
            input_id: active_turn.input_id.clone(),
            queue_length: active_turn.pending_inputs.len(),
            steerable: active_turn.steerable,
            turn_id: active_turn.turn_id.clone(),
        })
    }

    /// `invalidateToolCache()`.
    pub fn invalidate_tool_cache(runtime: &AgentRuntime) {
        runtime.lock().cached_tools = None;
    }

    /// The runtime as the screen's [`super::RuntimeToolsHost`]: `cachedTools` is copied out and
    /// written back after the core ran, every callee locks on its own (rule 4: no lock across
    /// a call of another runtime function such as the embedded-search filter).
    struct RuntimeTools<'a> {
        runtime: &'a AgentRuntime,
        registry: Arc<dyn ToolRegistry>,
        tool_search_mode: Option<zc_contracts::tools::tool_search::ToolSearchMode>,
        cached: Option<Vec<crate::runtime::deps::ModelToolContract>>,
    }

    impl super::RuntimeToolsHost for RuntimeTools<'_> {
        type Model = Arc<dyn zc_contracts::model::model::Model>;
        type Tool = crate::runtime::deps::ModelToolContract;
        fn tool_name(tool: &Self::Tool) -> &str {
            &tool.name
        }
        fn cached_tools(&mut self) -> &mut Option<Vec<Self::Tool>> {
            &mut self.cached
        }
        fn registry_contracts(&mut self) -> Vec<Self::Tool> {
            self.registry.to_contracts()
        }
        fn filter_embedded_search_visible_tools(&self, tools: Vec<Self::Tool>) -> Vec<Self::Tool> {
            crate::runtime::methods::embedded_search_branch::filter_embedded_search_runtime_visible_tools(
                self.runtime,
                tools,
            )
        }
        fn tool_search_mode(&self, model: &Self::Model) -> Result<String, String> {
            crate::tool::search::exposure::resolve_tool_search_mode(
                model.as_ref(),
                self.tool_search_mode,
            )
            .map(|mode| mode.as_str().to_string())
            .map_err(|error| error.to_string())
        }
        fn supports_native_web_search(&self, model: &Self::Model) -> bool {
            model.properties().supports_native_web_search
        }
        fn project_tool(&self, tool: &Self::Tool, model: Option<&Self::Model>) -> Self::Tool {
            crate::tool::model_contract::project_tool_model_contract(
                tool.clone(),
                self.registry.get(&tool.name).as_deref(),
                &crate::tool::types::ToolExecutionModelContext {
                    supports_pdf: model
                        .is_some_and(|model| model.properties().input_format.supports_pdf),
                },
            )
        }
    }

    /// `getTools(model?)`. The original throws what `resolveToolSearchMode` throws; the error
    /// is that `Error`'s message (the trait method returns the same `Result`).
    pub fn get_tools(
        runtime: &AgentRuntime,
        model: Option<&Arc<dyn zc_contracts::model::model::Model>>,
    ) -> Result<Vec<crate::runtime::deps::ModelToolContract>, RuntimeError> {
        let mut host = {
            let internal = runtime.lock();
            RuntimeTools {
                runtime,
                registry: internal.registry.clone(),
                tool_search_mode: internal
                    .config
                    .tool_search
                    .as_ref()
                    .and_then(|search| search.mode),
                cached: internal.cached_tools.clone(),
            }
        };
        let result = super::get_tools(&mut host, model);
        runtime.lock().cached_tools = host.cached;
        result.map_err(RuntimeError::new)
    }

    /// `getToolRegistry()`.
    pub fn get_tool_registry(runtime: &AgentRuntime) -> Arc<dyn ToolRegistry> {
        runtime.lock().registry.clone()
    }

    /// `getToolExecutor()`.
    pub fn get_tool_executor(runtime: &AgentRuntime) -> Arc<dyn ToolExecutor> {
        runtime
            .lock()
            .executor
            .clone()
            .expect("the constructor sets the executor before the runtime is handed out")
    }

    /// `subscribeEvents(sink)`: adds the sink to the set (once) and returns its removal.
    pub fn subscribe_events(
        runtime: &AgentRuntime,
        sink: Arc<dyn SessionEventSink>,
    ) -> Unsubscribe {
        {
            let mut internal = runtime.lock();
            if !internal
                .event_sinks
                .iter()
                .any(|existing| Arc::ptr_eq(existing, &sink))
            {
                internal.event_sinks.push(sink.clone());
            }
        }
        let weak = runtime.weak();
        Box::new(move || {
            if let Some(runtime) = weak.upgrade() {
                runtime
                    .lock()
                    .event_sinks
                    .retain(|existing| !Arc::ptr_eq(existing, &sink));
            }
        })
    }

    /// `getSessionEventStore()`: a child runtime built outside the class shares the parent's
    /// store, so its session's events land where `loadPersistedEvents(childSessionId)` reads.
    pub fn get_session_event_store(runtime: &AgentRuntime) -> Arc<dyn SessionEventStorePort> {
        runtime.lock().event_store.clone()
    }

    /// `getProjection()`: `this.rebuildProjection()`.
    pub fn get_projection(runtime: &AgentRuntime) -> Result<SessionProjection, RuntimeError> {
        rebuild_projection(runtime)
    }

    /// `getSessionId()`.
    pub fn get_session_id(runtime: &AgentRuntime) -> SessionId {
        runtime.lock().session_id.clone()
    }

    /// `updateConfig(patch)`: a mode or plan change resolves the execution state against the
    /// current one (and sets `needsPlanModeExitReminder` when planning changed); a language
    /// change, then an output style change, each rebuilds the context prefix unless a turn is
    /// active. One lock per stretch; none is held across `rebuildContextPrefix`.
    pub fn update_config(
        runtime: &AgentRuntime,
        patch: AgentRuntimeConfigUpdate,
    ) -> Result<(), RuntimeError> {
        if patch.mode.is_some() || patch.plan_enabled.is_some() {
            let mut internal = runtime.lock();
            let previous = resolve_execution_state(
                &ExecutionStateInput {
                    mode: internal.config.mode.map(|mode| mode.as_str().to_string()),
                    plan_enabled: internal.config.plan_enabled,
                },
                None,
            );
            let next = resolve_execution_state(
                &ExecutionStateInput {
                    mode: patch.mode.map(|mode| mode.as_str().to_string()),
                    plan_enabled: patch.plan_enabled,
                },
                Some(previous),
            );
            // `Object.assign(this.config, next)`: every resolved mode is a collaboration mode.
            internal.config.mode =
                serde_json::from_value::<CollaborationMode>(serde_json::json!(next.mode.as_str()))
                    .ok();
            internal.config.plan_enabled = Some(next.plan_enabled);
            if previous.plan_enabled != next.plan_enabled {
                internal.needs_plan_mode_exit_reminder = !next.plan_enabled;
            }
        }
        if let Some(language) = patch.language {
            let idle = {
                let mut internal = runtime.lock();
                internal.config.language = Some(language);
                internal.active_turn.is_none()
            };
            if idle {
                rebuild_context_prefix(runtime, RebuildContextPrefixOptions::default())?;
            }
        }
        if let Some(output_style) = patch.output_style {
            let idle = {
                let mut internal = runtime.lock();
                internal.config.output_style = output_style;
                internal.active_turn.is_none()
            };
            if idle {
                rebuild_context_prefix(runtime, RebuildContextPrefixOptions::default())?;
            }
        }
        Ok(())
    }

    /// `setExecutionState(input, traceContext?)`: `applyRuntimeExecutionState` with the cause
    /// `{ source: "command", traceContext }`.
    pub fn set_execution_state(
        runtime: &AgentRuntime,
        input: SetExecutionStateInput,
        trace_context: Option<&TraceContext>,
    ) -> Result<(), RuntimeError> {
        apply_runtime_execution_state(
            runtime,
            ExecutionStateChangeInput {
                mode: input.mode,
                plan_enabled: input.plan_enabled,
            },
            ExecutionStateChangeCause {
                source: ExecutionStateChangeSource::Command,
                tool_call_id: None,
                trace_context: trace_context.cloned(),
            },
        )?;
        Ok(())
    }

    /// `ensureSessionPersistedForExternalActivity(input, options?)`: `ensureSessionPersisted`
    /// with the given trace, else the root trace.
    pub fn ensure_session_persisted_for_external_activity(
        runtime: &AgentRuntime,
        input: &str,
        options: Option<EnsureSessionPersistedOptions>,
    ) -> Result<(), RuntimeError> {
        let trace_context = match options.and_then(|options| options.trace_context) {
            Some(trace_context) => trace_context,
            None => runtime.lock().root_trace_context.clone(),
        };
        ensure_session_persisted(runtime, input, &trace_context)
    }

    /// `getContextBuilder()`: the runtime's builder, created once from the config-only
    /// snapshot of the working directory (no memory root, `persistEnvInfo: false`) when there
    /// is none. A synchronous preview builder: it never initializes the message history. The
    /// original hands out the stored object; this is a clone of it.
    pub fn get_context_builder(
        runtime: &AgentRuntime,
    ) -> Result<RuntimeContextBuilder, RuntimeError> {
        let working_directory = {
            let internal = runtime.lock();
            if let Some(builder) = internal.context_builder.as_ref() {
                return Ok(builder.clone());
            }
            internal.working_directory.clone()
        };
        let snapshot = create_config_only_context_snapshot(runtime, &working_directory);
        let builder = create_context_builder_from_snapshot(
            runtime,
            &snapshot,
            None,
            Some(ContextBuilderFromSnapshotOptions {
                persist_env_info: Some(false),
                ..ContextBuilderFromSnapshotOptions::default()
            }),
        )?;
        runtime.lock().context_builder = Some(builder.clone());
        Ok(builder)
    }

    /// `getPendingPermissionRequests()`: the pending requests of an inspectable broker, else
    /// none. The runtime always holds a broker here, so the original's `TypeError` of a
    /// missing broker cannot arise.
    pub fn get_pending_permission_requests(runtime: &AgentRuntime) -> Vec<PermissionBrokerRequest> {
        let broker = runtime.lock().permission_broker.clone();
        if !is_inspectable_permission_broker(broker.as_ref()) {
            return Vec::new();
        }
        broker.list_pending_requests()
    }

    /// `createChildClientPorts(context)`: the ports through which a child runtime reaches the
    /// protocol client. The client knows no child session, so what the child asks carries this
    /// runtime's session; only the parent can derive the ports, and it fills in
    /// `parentSessionId` itself, so that no caller can hand over a wrong one.
    pub fn create_child_client_ports(
        runtime: &AgentRuntime,
        context: ChildClientPortsContext,
    ) -> ClientFacingPorts {
        let (ports, parent_session_id) = {
            let internal = runtime.lock();
            (
                ClientFacingPorts {
                    permission_broker: Some(internal.permission_broker.clone()),
                    provider_runtime_headers_port: internal.provider_runtime_headers_port.clone(),
                },
                internal.session_id.clone(),
            )
        };
        derive_child_client_ports(
            &ports,
            &SubagentInteractionOriginContext {
                agent_id: context.agent_id,
                agent_type: context.agent_type,
                child_session_id: context.child_session_id,
                description: context.description,
                parent_session_id,
                parent_tool_call_id: context.parent_tool_call_id,
                parent_turn_id: context.parent_turn_id,
            },
        )
    }

    /// The runtime as the generic [`super::notify_external_child_session_event`] sees it. Each
    /// member takes the runtime's lock for itself and has released it when it returns.
    struct RuntimeChildEventHost<'a>(&'a AgentRuntime);

    impl super::ChildEventHost for RuntimeChildEventHost<'_> {
        type Event = zc_contracts::events::session_events::SessionEvent;
        type Trace = TraceContext;
        type InteractionOrigin = ChildClientPortsContext;

        fn root_trace_context(&self) -> TraceContext {
            self.0.lock().root_trace_context.clone()
        }

        fn session_id(&self) -> String {
            get_session_id(self.0)
        }

        fn notify_event_sinks(
            &mut self,
            event: &Self::Event,
            trace: &TraceContext,
            session_id: &str,
        ) {
            let trace = TraceContext {
                session_id: Some(session_id.to_string()),
                ..trace.clone()
            };
            // It has no failing call (`runtime/methods/events.rs`), so there is nothing to answer.
            let _ = crate::runtime::methods::events::notify_event_sinks(self.0, event, &trace);
        }

        fn mirror_subagent_interaction_event(
            &self,
            event: &Self::Event,
            origin: &ChildClientPortsContext,
            parent_session_id: &str,
        ) -> Option<Self::Event> {
            let origin = origin.clone();
            crate::subagent::tool_event_mirror::mirror_subagent_interaction_event(
                event,
                &SubagentInteractionOriginContext {
                    agent_id: origin.agent_id,
                    agent_type: origin.agent_type,
                    child_session_id: origin.child_session_id,
                    description: origin.description,
                    parent_session_id: parent_session_id.to_string(),
                    parent_tool_call_id: origin.parent_tool_call_id,
                    parent_turn_id: origin.parent_turn_id,
                },
            )
        }
    }

    /// `notifyExternalChildSessionEvent(input)` on the runtime: the event of a child runtime that
    /// was built outside this class (an agent of a workflow) goes to every sink of this runtime;
    /// with an interaction origin, a permission event goes to them once more as an event of this
    /// runtime's own session, because the confirmation window is built from that session alone.
    /// Nothing is appended: the child has stored its event under its own session. A child has to
    /// install this as its event sink when it is CONSTRUCTED: its first event is number 1, and a
    /// reader that waits for unbroken numbers would wait for ever for one it never saw.
    ///
    /// - The session id a sink sees is the EVENT'S OWN, the child's on the raw event and this
    ///   runtime's on the mirrored one: the trace, which carries the same id in the original,
    ///   reaches no sink (`SessionEventSink::on_session_event` takes the event alone,
    ///   zc-contracts/src/interfaces/session_port.rs 332; `notify_event_sinks` leaves its trace
    ///   unread, runtime/methods/events.rs 931).
    /// - It runs on the caller's thread, which is the child's. It takes this runtime's lock up to
    ///   four times, one after the other, and holds none while a sink is called (events.rs 933).
    ///   The caller must not hold it.
    /// - The thread that runs a tool of this runtime does not hold this runtime's lock while the
    ///   tool runs (`execute_tools`, runtime/methods/tools.rs: the guard of 267 ends at 273, the
    ///   schedule starts at 293; a streamed tool comes the same way, streaming_tool_coordinator.rs
    ///   961). So the events of a workflow's agents pass while the workflow's own tool waits.
    /// - Neither the original nor the port knows a disposed runtime: a late event goes to the
    ///   sinks that are still subscribed.
    pub fn notify_external_child_session_event(
        runtime: &AgentRuntime,
        child_session_id: &SessionId,
        event: &zc_contracts::events::session_events::SessionEvent,
        trace_context: Option<TraceContext>,
        interaction_origin: Option<&ChildClientPortsContext>,
    ) {
        super::notify_external_child_session_event(
            &mut RuntimeChildEventHost(runtime),
            super::ExternalChildSessionEvent {
                child_session_id,
                event,
                trace_context,
                interaction_origin,
            },
        );
    }

    /// The events of a child that was built outside the runtime. The generic body's own rows are
    /// those of `lanes/t4/runtime_config_probe.ts`; here the runtime is a real one.
    #[cfg(test)]
    mod external_child_tests {
        use std::sync::{Mutex, PoisonError, Weak};

        use serde_json::json;
        use zc_contracts::events::session_events::{SessionEvent, SessionEventType};

        use super::*;
        use crate::runtime::agent_runtime::test_support::test_runtime;
        use crate::runtime::types::AgentRuntimeConfig;

        /// Keeps each event. With a runtime it asks that runtime for its session inside the call,
        /// which takes the runtime's lock.
        #[derive(Default)]
        struct Recorder {
            seen: Mutex<Vec<SessionEvent>>,
            asks: Option<Weak<AgentRuntime>>,
        }

        impl Recorder {
            fn seen(&self) -> Vec<SessionEvent> {
                self.seen
                    .lock()
                    .unwrap_or_else(PoisonError::into_inner)
                    .clone()
            }
        }

        impl SessionEventSink for Recorder {
            fn on_session_event(&self, event: &SessionEvent) {
                if let Some(runtime) = self.asks.as_ref().and_then(Weak::upgrade) {
                    get_session_id(&runtime);
                }
                self.seen
                    .lock()
                    .unwrap_or_else(PoisonError::into_inner)
                    .push(event.clone());
            }
        }

        fn child_event(type_: SessionEventType) -> SessionEvent {
            SessionEvent {
                id: "event_1".to_string(),
                session_id: "sess_child".to_string(),
                turn_id: None,
                type_,
                timestamp: 0,
                trace_id: "trace_1".to_string(),
                sequence_number: 1,
                payload: json!({ "toolCallId": "call_1", "toolName": "Bash", "requestId": "r" }),
            }
        }

        fn origin() -> ChildClientPortsContext {
            ChildClientPortsContext {
                agent_id: "agent_1".to_string(),
                agent_type: "zcode-workflow".to_string(),
                child_session_id: "sess_child".to_string(),
                description: "workflow agent".to_string(),
                parent_tool_call_id: None,
                parent_turn_id: Some("turn_1".to_string()),
            }
        }

        /// A runtime with two sinks, and what each of them saw of the one event.
        fn seen_by_two(
            event: &SessionEvent,
            origin: Option<&ChildClientPortsContext>,
        ) -> (Arc<AgentRuntime>, [Vec<SessionEvent>; 2]) {
            let runtime = test_runtime(AgentRuntimeConfig::default());
            let sinks = [Arc::new(Recorder::default()), Arc::new(Recorder::default())];
            for sink in &sinks {
                let _stays = subscribe_events(&runtime, sink.clone());
            }
            notify_external_child_session_event(
                &runtime,
                &"sess_child".to_string(),
                event,
                Some(TraceContext::new("trace_1")),
                origin,
            );
            let seen = sinks.map(|sink| sink.seen());
            (runtime, seen)
        }

        #[test]
        fn a_tool_event_of_a_child_reaches_each_sink_once_with_the_childs_session() {
            let event = child_event(SessionEventType::ToolCallStarted);
            let (_, seen) = seen_by_two(&event, Some(&origin()));
            assert_eq!(seen, [vec![event.clone()], vec![event]]);
        }

        #[test]
        fn a_permission_event_of_a_child_is_mirrored_to_the_parents_session() {
            let event = child_event(SessionEventType::PermissionRequested);
            let (runtime, seen) = seen_by_two(&event, Some(&origin()));
            let parent = get_session_id(&runtime);
            for seen in &seen {
                let [raw, mirrored] = seen.as_slice() else {
                    panic!("the raw event and its mirror, not {} events", seen.len());
                };
                assert_eq!(raw, &event);
                assert_eq!(mirrored.session_id, parent);
                assert_eq!(mirrored.turn_id.as_deref(), Some("turn_1"));
                assert_eq!(mirrored.type_, SessionEventType::PermissionRequested);
                assert_eq!(
                    mirrored.payload["origin"],
                    json!({
                        "kind": "subagent", "agentId": "agent_1", "agentType": "zcode-workflow",
                        "childSessionId": "sess_child", "description": "workflow agent",
                        "parentSessionId": parent, "parentTurnId": "turn_1",
                    })
                );
            }
        }

        #[test]
        fn a_permission_event_without_an_origin_is_not_mirrored() {
            let event = child_event(SessionEventType::PermissionRequested);
            let (_, seen) = seen_by_two(&event, None);
            assert_eq!(seen, [vec![event.clone()], vec![event]]);
        }

        #[test]
        fn nothing_of_a_childs_event_is_appended_to_the_parents_store() {
            let event = child_event(SessionEventType::PermissionRequested);
            let (runtime, _) = seen_by_two(&event, Some(&origin()));
            let store = get_session_event_store(&runtime);
            for session in ["sess_child".to_string(), get_session_id(&runtime)] {
                let events = store.get_events(&session).expect("the store answers");
                assert_eq!(events.len(), 0, "events of {session}");
            }
        }

        #[test]
        fn a_sink_may_take_the_parents_lock() {
            let runtime = test_runtime(AgentRuntimeConfig::default());
            let sink = Arc::new(Recorder {
                asks: Some(runtime.weak()),
                ..Recorder::default()
            });
            let _stays = subscribe_events(&runtime, sink.clone());
            notify_external_child_session_event(
                &runtime,
                &"sess_child".to_string(),
                &child_event(SessionEventType::PermissionRequested),
                None,
                Some(&origin()),
            );
            assert_eq!(sink.seen().len(), 2);
        }
    }

    /// Tests over the runtime; values pinned by `lanes/t5/runtime_tests_probe.ts` (2026-12-08,
    /// rows `config.*`).
    #[cfg(test)]
    mod runtime_tests {
        use zc_contracts::events::session_events::SessionEvent;
        use zc_shared::request_security_edition::verification_policy::RequestVerificationReason;

        use super::*;
        use crate::runtime::agent_runtime::test_support::test_runtime;
        use crate::runtime::types::{
            AgentRuntimeConfig, MemoryRuntimeConfig, ProviderRuntimeHeadersPort,
            ProviderRuntimeHeadersRefreshInput, ProviderRuntimeHeadersRefreshResult,
        };

        fn selection(provider_id: &str, model_id: &str) -> ModelSelection {
            ModelSelection {
                provider_id: provider_id.to_string(),
                model_id: model_id.to_string(),
                options: None,
            }
        }

        #[test]
        fn defaults_of_a_new_runtime() {
            let runtime = test_runtime(AgentRuntimeConfig::default());
            assert_eq!(get_mode(&runtime), CollaborationMode::Build);
            assert!(!get_plan_enabled(&runtime));
            assert_eq!(
                get_session_model_selection(&runtime),
                Some(selection("test", "default-runtime-model"))
            );
            assert!(get_active_turn_info(&runtime).is_none());
            assert_eq!(
                get_session_id(&runtime),
                "sess_00000000-0000-4000-8000-000000000001"
            );
        }

        #[test]
        fn plan_mode_resolves_to_build_with_plan_enabled() {
            for config in [
                AgentRuntimeConfig {
                    mode: Some(CollaborationMode::Plan),
                    ..AgentRuntimeConfig::default()
                },
                AgentRuntimeConfig {
                    plan_enabled: Some(true),
                    ..AgentRuntimeConfig::default()
                },
            ] {
                let runtime = test_runtime(config);
                assert_eq!(get_mode(&runtime), CollaborationMode::Build);
                assert!(get_plan_enabled(&runtime));
            }
        }

        #[test]
        fn the_session_model_selection_is_set_and_cleared() {
            let runtime = test_runtime(AgentRuntimeConfig::default());
            set_session_model_selection(&runtime, Some(selection("p", "m")));
            assert_eq!(
                get_session_model_selection(&runtime),
                Some(selection("p", "m"))
            );
            set_session_model_selection(&runtime, None);
            assert_eq!(get_session_model_selection(&runtime), None);
        }

        #[test]
        fn the_project_id_does_not_follow_the_working_directory() {
            let runtime = test_runtime(AgentRuntimeConfig::default());
            assert_eq!(get_project_id(&runtime), "proj_work-probe");
            set_working_directory(&runtime, "/work/probe/sub");
            assert_eq!(runtime.lock().working_directory, "/work/probe/sub");
            assert_eq!(get_project_id(&runtime), "proj_work-probe");
        }

        /// No row of the original: the reader exists in the port alone.
        #[test]
        fn the_memory_workspace_identity_is_the_one_of_the_moment() {
            let without_memory = test_runtime(AgentRuntimeConfig::default());
            let runtime = test_runtime(AgentRuntimeConfig {
                memory: Some(MemoryRuntimeConfig {
                    workspace_identity: Some("constructed".to_string()),
                    ..MemoryRuntimeConfig::default()
                }),
                ..AgentRuntimeConfig::default()
            });
            let constructed = get_memory_workspace_identity(&runtime);
            // As the resume of a session writes it (resume.rs, `memory.workspace_identity`).
            if let Some(memory) = &mut runtime.lock().config.memory {
                memory.workspace_identity = Some("resumed".to_string());
            }
            let answers = [
                ("no memory", get_memory_workspace_identity(&without_memory)),
                ("as constructed", constructed),
                ("after a write", get_memory_workspace_identity(&runtime)),
            ];
            let expected = [
                ("no memory", None),
                ("as constructed", Some("constructed".to_string())),
                ("after a write", Some("resumed".to_string())),
            ];
            let different: Vec<_> = answers
                .iter()
                .zip(&expected)
                .filter(|(answer, expected)| answer != expected)
                .map(|(answer, _)| answer.0)
                .collect();
            assert!(different.is_empty(), "cases that differ: {different:?}");
        }

        // Ran 2026-12-09 and failed: the registry lacks WebSearch, ToolSearch, the ten dynamic
        // workflow tools and ListModels, whose entries are gated in
        // `crate::tool::handlers::index::built_in_tools` (lane t7). WAITS ON: the entries of
        // crates/zc-core/src/tool/handlers/{tool_search,websearch,create_workflow,
        // amend_workflow,save_workflow,eval_workflow_snippet,list_workflow_runs,get_workflow_run,
        // resume_workflow_run,resolve_workflow_question,fill_workflow_hole,list_saved_workflows,
        // list_models}.rs. Expected value unchanged (pinned by the probe). Run 24: those
        // handler files are written and tool/handlers/index.rs has no gate left; opened.
        #[test]
        fn get_tools_fills_the_cache_and_invalidate_clears_it() {
            let runtime = test_runtime(AgentRuntimeConfig::default());
            let names = get_tools(&runtime, None)
                .unwrap()
                .into_iter()
                .map(|tool| tool.name)
                .collect::<Vec<String>>();
            assert_eq!(
                names,
                [
                    "Agent",
                    "AskUserQuestion",
                    "Bash",
                    "Edit",
                    "EnterPlanMode",
                    "ExitPlanMode",
                    "Read",
                    "TaskOutput",
                    "TaskStop",
                    "TodoRead",
                    "TodoWrite",
                    "WebFetch",
                    "WebSearch",
                    "Write",
                    "ToolSearch",
                    "DeferredToolCall",
                    "SendMessage",
                    "ReadSessionContext",
                    "ReplyToChannel",
                    "CreateWorkflow",
                    "AmendWorkflow",
                    "SaveWorkflow",
                    "EvalWorkflowSnippet",
                    "ListWorkflowRuns",
                    "GetWorkflowRun",
                    "ResumeWorkflowRun",
                    "ResolveWorkflowQuestion",
                    "FillWorkflowHole",
                    "ListSavedWorkflows",
                    "ListModels",
                ]
            );
            assert_eq!(runtime.lock().cached_tools.as_ref().map(Vec::len), Some(30));
            invalidate_tool_cache(&runtime);
            assert!(runtime.lock().cached_tools.is_none());
        }

        /// A headers port that keeps the session each request names.
        #[derive(Default)]
        struct SeenSessions(std::sync::Mutex<Vec<SessionId>>);

        impl ProviderRuntimeHeadersPort for SeenSessions {
            fn refresh_before_model_request(
                &self,
                input: ProviderRuntimeHeadersRefreshInput,
            ) -> Result<ProviderRuntimeHeadersRefreshResult, RuntimeError> {
                self.0
                    .lock()
                    .unwrap_or_else(|poisoned| poisoned.into_inner())
                    .push(input.session_id);
                Ok(ProviderRuntimeHeadersRefreshResult {
                    headers_applied: true,
                    request_auth: None,
                })
            }
        }

        /// The derivation's rows are those of `lanes/t6/batch3_probe.ts`; here the parent's
        /// session is the runtime's own.
        #[test]
        fn a_child_asks_the_client_with_the_session_of_this_runtime() {
            let runtime = test_runtime(AgentRuntimeConfig::default());
            let context = ChildClientPortsContext {
                agent_id: "agent_x".to_string(),
                agent_type: "explore".to_string(),
                child_session_id: "ses_child".to_string(),
                description: "d".to_string(),
                parent_tool_call_id: None,
                parent_turn_id: None,
            };
            let ports = create_child_client_ports(&runtime, context.clone());
            assert!(ports.permission_broker.is_some());
            assert!(ports.provider_runtime_headers_port.is_none());

            let seen = Arc::new(SeenSessions::default());
            runtime.lock().provider_runtime_headers_port = Some(seen.clone());
            create_child_client_ports(&runtime, context)
                .provider_runtime_headers_port
                .expect("a headers port is derived from the runtime's")
                .refresh_before_model_request(ProviderRuntimeHeadersRefreshInput {
                    account_access: None,
                    expected_account_scope: None,
                    rejected_project_token_fingerprint: None,
                    abort_signal: None,
                    model_id: "m".to_string(),
                    provider_id: "p".to_string(),
                    reason: RequestVerificationReason::ModelRequest,
                    session_id: "ses_child".to_string(),
                    trace_context: TraceContext::new("trace_1"),
                    turn_id: None,
                })
                .expect("the runtime's port answers");
            assert_eq!(
                *seen
                    .0
                    .lock()
                    .unwrap_or_else(|poisoned| poisoned.into_inner()),
                [get_session_id(&runtime)]
            );
        }

        struct CountingSink;

        impl SessionEventSink for CountingSink {
            fn on_session_event(&self, _event: &SessionEvent) {}
        }

        #[test]
        fn subscribe_events_adds_once_and_unsubscribe_removes() {
            let runtime = test_runtime(AgentRuntimeConfig::default());
            let sink: Arc<dyn SessionEventSink> = Arc::new(CountingSink);
            let unsubscribe = subscribe_events(&runtime, sink.clone());
            assert_eq!(runtime.lock().event_sinks.len(), 1);
            unsubscribe();
            assert_eq!(runtime.lock().event_sinks.len(), 0);
        }
    }
}

#[cfg(test)]
mod tests {
    //! The expected values are the original's (`lanes/t4/runtime_config_probe.ts`, printout
    //! [`PRINTOUT`]); the answers of the original's callees that the hosts give back (the
    //! embedded search decision, `resolveToolSearchMode`, the mirror) are read from the same
    //! printout or are the probe's own fakes, mirrored here.
    use super::*;
    use serde_json::{Map, Value, json};
    use std::collections::BTreeMap;

    fn printout() -> BTreeMap<&'static str, &'static str> {
        PRINTOUT
            .lines()
            .filter(|line| !line.is_empty())
            .map(|line| line.rsplit_once('\t').expect("label and value"))
            .collect()
    }

    fn style(name: &str, prompt: &str, keep: Option<bool>) -> OutputStylePromptConfig {
        OutputStylePromptConfig {
            name: name.to_string(),
            prompt: prompt.to_string(),
            keep_coding_instructions: keep,
        }
    }

    fn fields(mode: Option<&str>, plan: Option<bool>) -> RuntimeConfigFields {
        RuntimeConfigFields {
            mode: mode.map(str::to_string),
            plan_enabled: plan,
            ..RuntimeConfigFields::default()
        }
    }

    fn config_json(config: &RuntimeConfigFields) -> Value {
        let mut map = Map::new();
        if let Some(mode) = &config.mode {
            map.insert("mode".into(), json!(mode));
        }
        if let Some(plan) = config.plan_enabled {
            map.insert("planEnabled".into(), json!(plan));
        }
        if let Some(language) = &config.language {
            map.insert("language".into(), json!(language));
        }
        if let Some(style) = &config.output_style {
            map.insert(
                "outputStyle".into(),
                serde_json::to_value(style).expect("style"),
            );
        }
        Value::Object(map)
    }

    /// The original's config object in the fixed key order, `undefined` values dropped (the key
    /// order of a JavaScript object and a key holding `undefined` are no behaviour).
    fn normalized_config(value: &Value) -> Value {
        let mut map = Map::new();
        for key in ["mode", "planEnabled", "language", "outputStyle"] {
            match value.get(key) {
                None => {}
                Some(Value::String(text)) if text == "<undefined>" => {}
                Some(found) => {
                    map.insert(key.into(), found.clone());
                }
            }
        }
        Value::Object(map)
    }

    #[derive(Default)]
    struct UpdateHost {
        config: RuntimeConfigFields,
        reminder: Option<bool>,
        active: bool,
        rebuilds: u32,
    }

    impl ConfigUpdateHost for UpdateHost {
        fn config_mut(&mut self) -> &mut RuntimeConfigFields {
            &mut self.config
        }
        fn set_needs_plan_mode_exit_reminder(&mut self, value: bool) {
            self.reminder = Some(value);
        }
        fn has_active_turn(&self) -> bool {
            self.active
        }
        fn rebuild_context_prefix(&mut self) {
            self.rebuilds += 1;
        }
    }

    #[test]
    fn update_config_changes_what_the_original_changes() {
        let expected = printout();
        let patch = |mode: Option<&str>, plan: Option<bool>| RuntimeConfigPatch {
            mode: mode.map(str::to_string),
            plan_enabled: plan,
            ..RuntimeConfigPatch::default()
        };
        let cases: Vec<(&str, RuntimeConfigFields, RuntimeConfigPatch, bool)> = vec![
            (
                "mode-edit",
                fields(None, None),
                patch(Some("edit"), None),
                false,
            ),
            (
                "plan-off-by-mode",
                fields(Some("build"), Some(true)),
                patch(Some("auto"), None),
                false,
            ),
            (
                "plan-on",
                fields(Some("build"), None),
                patch(None, Some(true)),
                false,
            ),
            (
                "legacy-plan-mode",
                fields(Some("build"), None),
                patch(Some("plan"), None),
                false,
            ),
            (
                "legacy-plan-config",
                fields(Some("plan"), None),
                patch(None, Some(false)),
                false,
            ),
            (
                "unknown-mode",
                fields(Some("guarded"), Some(true)),
                patch(Some("bogus"), None),
                false,
            ),
            (
                "plan-same",
                fields(Some("edit"), Some(true)),
                patch(Some("plan"), None),
                false,
            ),
            (
                "language-idle",
                fields(None, None),
                RuntimeConfigPatch {
                    language: Some("fr".into()),
                    ..RuntimeConfigPatch::default()
                },
                false,
            ),
            (
                "language-active",
                fields(None, None),
                RuntimeConfigPatch {
                    language: Some("fr".into()),
                    ..RuntimeConfigPatch::default()
                },
                true,
            ),
            (
                "language-empty",
                RuntimeConfigFields {
                    language: Some("de".into()),
                    ..RuntimeConfigFields::default()
                },
                RuntimeConfigPatch {
                    language: Some(String::new()),
                    ..RuntimeConfigPatch::default()
                },
                false,
            ),
            (
                "style-undefined",
                RuntimeConfigFields {
                    output_style: Some(style("x", "p", None)),
                    ..RuntimeConfigFields::default()
                },
                RuntimeConfigPatch {
                    output_style: Some(None),
                    ..RuntimeConfigPatch::default()
                },
                false,
            ),
            (
                "style-set-active",
                fields(None, None),
                RuntimeConfigPatch {
                    output_style: Some(Some(style("x", "p", Some(true)))),
                    ..RuntimeConfigPatch::default()
                },
                true,
            ),
            (
                "all",
                fields(Some("yolo"), None),
                RuntimeConfigPatch {
                    mode: Some("plan".into()),
                    plan_enabled: Some(false),
                    language: Some("it".into()),
                    output_style: Some(Some(style("s", "q", None))),
                },
                false,
            ),
            (
                "nothing",
                fields(Some("edit"), Some(true)),
                RuntimeConfigPatch::default(),
                false,
            ),
            (
                "undefined-keys",
                fields(Some("edit"), None),
                RuntimeConfigPatch::default(),
                false,
            ),
        ];
        assert_eq!(cases.len(), 15);
        for (name, config, patch, active) in cases {
            let mut host = UpdateHost {
                config,
                active,
                ..UpdateHost::default()
            };
            update_config(&mut host, &patch);
            let want: Value =
                serde_json::from_str(expected[format!("update\t{name}").as_str()]).expect("JSON");
            assert_eq!(
                config_json(&host.config),
                normalized_config(&want["config"]),
                "{name}"
            );
            let reminder = match &want["needsPlanModeExitReminder"] {
                Value::Bool(value) => Some(*value),
                _ => None,
            };
            assert_eq!(host.reminder, reminder, "{name}");
            assert_eq!(
                Some(u64::from(host.rebuilds)),
                want["rebuilds"].as_u64(),
                "{name}"
            );
        }
    }

    #[test]
    fn mode_and_plan_flag_read_as_the_original_reads_them() {
        let expected = printout();
        let cases = [
            ("empty", fields(None, None)),
            ("plan", fields(Some("plan"), None)),
            ("plan-false", fields(Some("plan"), Some(false))),
            ("auto", fields(Some("auto"), None)),
            ("plan-flag", fields(None, Some(true))),
            ("bogus", fields(Some("bogus"), None)),
        ];
        for (name, config) in cases {
            assert_eq!(
                get_mode(&config),
                expected[format!("mode\t{name}").as_str()],
                "{name}"
            );
            assert_eq!(
                get_plan_enabled(&config).to_string(),
                expected[format!("plan-enabled\t{name}").as_str()],
                "{name}"
            );
        }
    }

    struct Turn(
        ActiveTurnKind,
        Option<&'static str>,
        usize,
        bool,
        &'static str,
    );

    impl ActiveTurnSource for Turn {
        fn kind(&self) -> ActiveTurnKind {
            self.0
        }
        fn input_id(&self) -> Option<&str> {
            self.1
        }
        fn pending_input_count(&self) -> usize {
            self.2
        }
        fn steerable(&self) -> bool {
            self.3
        }
        fn turn_id(&self) -> &str {
            self.4
        }
    }

    #[test]
    fn the_active_turn_info_is_the_original_projection() {
        let expected = printout();
        assert_eq!(get_active_turn_info::<Turn>(None), None);
        assert_eq!(expected["active\tnone"], "<undefined>");
        let with_input = Turn(ActiveTurnKind::Regular, Some("in-1"), 3, true, "turn-1");
        let no_input = Turn(ActiveTurnKind::Compact, None, 0, false, "turn-2");
        for (name, turn) in [("with-input", with_input), ("no-input", no_input)] {
            let info = get_active_turn_info(Some(&turn)).expect("info");
            assert_eq!(
                zc_json::stringify::to_string(&serde_json::to_value(info).expect("info")),
                expected[format!("active\t{name}").as_str()],
                "{name}"
            );
        }
    }

    #[derive(Clone)]
    struct TestTool {
        name: String,
        description: String,
        schema: Value,
    }

    struct TestModel {
        id: &'static str,
        web: bool,
    }

    /// The probe's runtime: its registry (`names`, `d-<name>`, `{"type":"object"}`; `Read`
    /// projects its description, `Bash` its schema, `Write` nothing), the embedded search
    /// decision and the tool search mode the original printed for the case.
    struct ToolsHost {
        cached: Option<Vec<TestTool>>,
        contracts: Vec<Vec<TestTool>>,
        registry_calls: usize,
        embedded: bool,
        search_mode: Result<String, String>,
    }

    fn probe_contracts() -> Vec<TestTool> {
        [
            "Write",
            "mcp__x__y",
            "Glob",
            "ToolSearch",
            "Bash",
            "WebSearch",
            "DeferredToolCall",
            "Grep",
            "Read",
            "zeta_local",
            "Agent",
        ]
        .iter()
        .map(|name| TestTool {
            name: name.to_string(),
            description: format!("d-{name}"),
            schema: json!({ "type": "object" }),
        })
        .collect()
    }

    impl RuntimeToolsHost for ToolsHost {
        type Model = TestModel;
        type Tool = TestTool;
        fn tool_name(tool: &TestTool) -> &str {
            &tool.name
        }
        fn cached_tools(&mut self) -> &mut Option<Vec<TestTool>> {
            &mut self.cached
        }
        fn registry_contracts(&mut self) -> Vec<TestTool> {
            self.registry_calls += 1;
            let index = (self.registry_calls - 1).min(self.contracts.len() - 1);
            self.contracts[index].clone()
        }
        fn filter_embedded_search_visible_tools(&self, tools: Vec<TestTool>) -> Vec<TestTool> {
            if !self.embedded {
                return tools;
            }
            tools
                .into_iter()
                .filter(|tool| tool.name != "Glob" && tool.name != "Grep")
                .collect()
        }
        fn tool_search_mode(&self, _model: &TestModel) -> Result<String, String> {
            self.search_mode.clone()
        }
        fn supports_native_web_search(&self, model: &TestModel) -> bool {
            model.web
        }
        fn project_tool(&self, tool: &TestTool, model: Option<&TestModel>) -> TestTool {
            let mut projected = tool.clone();
            match tool.name.as_str() {
                "Read" => {
                    projected.description =
                        format!("Read for {}", model.map_or("no model", |model| model.id));
                }
                "Bash" => projected.schema = json!({ "type": "object", "title": "bash" }),
                _ => {}
            }
            projected
        }
    }

    fn mode_from_printout(value: Option<&&str>) -> Result<String, String> {
        match value {
            None => Ok("off".to_string()),
            Some(text) => match text.strip_prefix("THROWS Error: ") {
                Some(message) => Err(message.to_string()),
                None => Ok(text.to_string()),
            },
        }
    }

    fn tool_lines(tools: &[TestTool]) -> String {
        zc_json::stringify::to_string(&Value::Array(
            tools
                .iter()
                .map(|tool| {
                    Value::String(format!(
                        "{}|{}|{}",
                        tool.name,
                        tool.description,
                        zc_json::stringify::to_string(&tool.schema)
                    ))
                })
                .collect(),
        ))
    }

    #[test]
    fn the_tools_are_filtered_ordered_and_projected_as_the_original_does() {
        let expected = printout();
        let models = [
            ("no-model", None),
            (
                "plain-model",
                Some(TestModel {
                    id: "m-plain",
                    web: false,
                }),
            ),
            (
                "web-auto-local",
                Some(TestModel {
                    id: "m-web",
                    web: true,
                }),
            ),
            (
                "auto-native",
                Some(TestModel {
                    id: "m-native",
                    web: false,
                }),
            ),
            (
                "auto-no-toolcall",
                Some(TestModel {
                    id: "m-none",
                    web: false,
                }),
            ),
            (
                "native-unsupported",
                Some(TestModel {
                    id: "m-x",
                    web: false,
                }),
            ),
            (
                "local-no-toolcall",
                Some(TestModel {
                    id: "m-y",
                    web: false,
                }),
            ),
            (
                "bash-disallowed",
                Some(TestModel {
                    id: "m-plain",
                    web: false,
                }),
            ),
        ];
        for (name, model) in models {
            let mut host = ToolsHost {
                cached: None,
                contracts: vec![probe_contracts()],
                registry_calls: 0,
                embedded: expected[format!("tools\t{name}\tembedded").as_str()] == "true",
                search_mode: mode_from_printout(
                    expected.get(format!("tools\t{name}\tsearch-mode").as_str()),
                ),
            };
            let got = match get_tools(&mut host, model.as_ref()) {
                Ok(tools) => tool_lines(&tools),
                Err(message) => format!("THROWS Error: {message}"),
            };
            assert_eq!(
                got,
                expected[format!("tools\t{name}\tresult").as_str()],
                "{name}"
            );
        }

        // The cache (embedded search on and tool search off, as the original printed for the
        // probe's config `{}`).
        let names = |tools: &[TestTool]| {
            zc_json::stringify::to_string(&json!(
                tools
                    .iter()
                    .map(|tool| tool.name.clone())
                    .collect::<Vec<_>>()
            ))
        };
        let late = vec![TestTool {
            name: "Late".to_string(),
            description: "d-Late".to_string(),
            schema: Value::Null,
        }];
        let mut host = ToolsHost {
            cached: None,
            contracts: vec![probe_contracts(), late],
            registry_calls: 0,
            embedded: expected["tools\tno-model\tembedded"] == "true",
            search_mode: mode_from_printout(expected.get("tools\tplain-model\tsearch-mode")),
        };
        let web = TestModel {
            id: "m-web",
            web: true,
        };
        let first = get_tools(&mut host, Some(&web)).expect("tools");
        assert_eq!(names(&first), expected["cache\tfirst"]);
        let second = get_tools(&mut host, None).expect("tools");
        assert_eq!(names(&second), expected["cache\tsecond"]);
        invalidate_tool_cache(&mut host);
        assert!(host.cached.is_none());
        assert_eq!(expected["cache\tinvalidated"], "null");
        let third = get_tools(&mut host, None).expect("tools");
        assert_eq!(names(&third), expected["cache\tthird"]);
        assert_eq!(
            host.registry_calls.to_string(),
            expected["cache\tregistry-calls"]
        );
    }

    struct Event {
        kind: &'static str,
        tool_call_id: Option<String>,
    }

    struct Origin {
        agent_id: &'static str,
    }

    /// The probe's runtime (`t-root`, `sess_parent`) and the original mirror's answers for the
    /// probe's events (the interaction types, with a tool call id: the id becomes
    /// `tool_subagent_<agentId>_<id>`).
    struct EventHost {
        calls: Vec<Value>,
    }

    impl ChildEventHost for EventHost {
        type Event = Event;
        type Trace = String;
        type InteractionOrigin = Origin;
        fn root_trace_context(&self) -> String {
            "t-root".to_string()
        }
        fn session_id(&self) -> String {
            "sess_parent".to_string()
        }
        fn notify_event_sinks(&mut self, event: &Event, trace: &String, session_id: &str) {
            self.calls.push(json!({
                "type": event.kind,
                "toolCallId": event.tool_call_id.clone().unwrap_or_else(|| "<none>".to_string()),
                "ctx": { "traceId": trace, "sessionId": session_id },
            }));
        }
        fn mirror_subagent_interaction_event(
            &self,
            event: &Event,
            origin: &Origin,
            _parent_session_id: &str,
        ) -> Option<Event> {
            let mirrored = [
                "permission_requested",
                "permission_resolved",
                "permission_denied",
            ];
            if !mirrored.contains(&event.kind) {
                return None;
            }
            let id = event.tool_call_id.as_ref()?;
            Some(Event {
                kind: event.kind,
                tool_call_id: Some(format!("tool_subagent_{}_{id}", origin.agent_id)),
            })
        }
    }

    /// One probe case: name, trace id, interaction origin, event type, tool call id.
    type EventCase<'a> = (
        &'static str,
        Option<&'static str>,
        Option<&'a Origin>,
        &'static str,
        Option<&'static str>,
    );

    #[test]
    fn a_child_event_reaches_the_sinks_as_in_the_original() {
        let expected = printout();
        let origin = Origin { agent_id: "ag-1" };
        let cases: [EventCase<'_>; 6] = [
            ("root-trace", None, None, "AssistantMessageDelta", None),
            (
                "own-trace",
                Some("t-own"),
                None,
                "AssistantMessageDelta",
                None,
            ),
            (
                "origin-not-interaction",
                None,
                Some(&origin),
                "AssistantMessageDelta",
                Some("c1"),
            ),
            (
                "origin-interaction-name",
                None,
                Some(&origin),
                "PermissionRequested",
                Some("c1"),
            ),
            (
                "origin-interaction",
                Some("t-own"),
                Some(&origin),
                "permission_requested",
                Some("c1"),
            ),
            (
                "origin-interaction-no-call",
                None,
                Some(&origin),
                "permission_requested",
                None,
            ),
        ];
        for (name, trace, origin, kind, call) in cases {
            let mut host = EventHost { calls: Vec::new() };
            let event = Event {
                kind,
                tool_call_id: call.map(str::to_string),
            };
            notify_external_child_session_event(
                &mut host,
                ExternalChildSessionEvent {
                    child_session_id: "sess_child",
                    event: &event,
                    trace_context: trace.map(str::to_string),
                    interaction_origin: origin,
                },
            );
            assert_eq!(
                zc_json::stringify::to_string(&Value::Array(host.calls)),
                expected[format!("notify\t{name}").as_str()],
                "{name}"
            );
        }
    }

    /// Records the arguments of every creation, as the probe's fake runtime does.
    struct BuilderHost {
        builder: Option<Value>,
        created: std::cell::RefCell<Vec<Value>>,
    }

    impl ContextBuilderHost for BuilderHost {
        type Builder = Value;
        type Snapshot = Value;
        fn context_builder(&mut self) -> &mut Option<Value> {
            &mut self.builder
        }
        fn working_directory(&self) -> String {
            "/w".to_string()
        }
        fn create_config_only_context_snapshot(&self, working_directory: &str) -> Value {
            json!({ "snapshotOf": working_directory })
        }
        fn create_context_builder_from_snapshot(
            &self,
            snapshot: Value,
            memory_root: Option<&str>,
            persist_env_info: bool,
        ) -> Value {
            let mut created = self.created.borrow_mut();
            created.push(json!({
                "snapshot": snapshot,
                "memoryRoot": memory_root.unwrap_or("<undefined>"),
                "options": { "persistEnvInfo": persist_env_info },
            }));
            json!({ "builder": created.len() })
        }
    }

    #[test]
    fn the_context_builder_is_created_once_as_in_the_original() {
        let expected = printout();
        let mut host = BuilderHost {
            builder: None,
            created: std::cell::RefCell::new(Vec::new()),
        };
        let first = zc_json::stringify::to_string(get_context_builder(&mut host));
        assert_eq!(first, expected["context\tfirst"]);
        let second = zc_json::stringify::to_string(get_context_builder(&mut host));
        assert_eq!(second, expected["context\tsecond"]);
        assert_eq!(
            zc_json::stringify::to_string(&Value::Array(host.created.borrow().clone())),
            expected["context\tcreated"]
        );
        host.builder = Some(json!({ "builder": "existing" }));
        let existing = zc_json::stringify::to_string(get_context_builder(&mut host));
        assert_eq!(existing, expected["context\texisting"]);
        assert_eq!(host.created.borrow().len(), 1);
    }

    struct Broker(Option<Vec<Value>>);

    impl PermissionBrokerView for Broker {
        type Request = Value;
        fn list_pending_requests(&self) -> Option<Vec<Value>> {
            self.0.clone()
        }
    }

    #[test]
    fn the_pending_permission_requests_are_the_original_answers() {
        let expected = printout();
        let answer = |broker: Option<&Broker>| match get_pending_permission_requests(broker) {
            Ok(requests) => zc_json::stringify::to_string(&Value::Array(requests)),
            Err(message) => format!("THROWS TypeError: {message}"),
        };
        // The printout was taken under bun. Node's text for bun's: the row `port` of
        // engine_errors_probe.out, recorded under node v26.15.0 (24.14.0 is not measured).
        let nodes: Vec<Value> = include_str!("../../../../../lanes/t23/engine_errors_probe.out")
            .lines()
            .map(|line| serde_json::from_str::<Value>(line).expect("a JSON row"))
            .filter(|row| {
                row["class"] == "property"
                    && row["file"] == "crates/zc-core/src/runtime/methods/config.rs"
            })
            .collect();
        assert_eq!(nodes.len(), 1);
        assert_eq!(
            expected["pending\tno-broker"],
            "THROWS TypeError: undefined is not an object (evaluating 'broker.listPendingRequests')"
        );
        let nodes_text = nodes[0]["text"].as_str().expect("a text");
        assert_eq!(answer(None), format!("THROWS TypeError: {nodes_text}"));
        assert_eq!(
            answer(Some(&Broker(None))),
            expected["pending\tplain-broker"]
        );
        assert_eq!(
            answer(Some(&Broker(None))),
            expected["pending\tnot-a-function"]
        );
        let inspectable = Broker(Some(vec![
            json!({ "requestId": "r1" }),
            json!({ "requestId": "r2" }),
        ]));
        assert_eq!(answer(Some(&inspectable)), expected["pending\tinspectable"]);
    }

    #[test]
    fn the_embedded_printout_holds_its_72_distinct_lines() {
        // 15 update + 12 mode/plan + 3 active + 23 tools + 5 cache + 6 notify + 4 context
        // + 4 pending; distinct labels, so no line shadows another in the lookup.
        assert_eq!(printout().len(), 72);
    }

    /// `lanes/t4/scratch/runtime-config-out/1796189045558.txt` (72 lines, ASCII).
    const PRINTOUT: &str = r##"
update	mode-edit	{"config":{"mode":"edit","planEnabled":false},"keys":["mode","planEnabled"],"needsPlanModeExitReminder":"<absent>","rebuilds":0}
update	plan-off-by-mode	{"config":{"mode":"auto","planEnabled":false},"keys":["mode","planEnabled"],"needsPlanModeExitReminder":true,"rebuilds":0}
update	plan-on	{"config":{"mode":"build","planEnabled":true},"keys":["mode","planEnabled"],"needsPlanModeExitReminder":false,"rebuilds":0}
update	legacy-plan-mode	{"config":{"mode":"build","planEnabled":true},"keys":["mode","planEnabled"],"needsPlanModeExitReminder":false,"rebuilds":0}
update	legacy-plan-config	{"config":{"mode":"build","planEnabled":false},"keys":["mode","planEnabled"],"needsPlanModeExitReminder":true,"rebuilds":0}
update	unknown-mode	{"config":{"mode":"guarded","planEnabled":true},"keys":["mode","planEnabled"],"needsPlanModeExitReminder":"<absent>","rebuilds":0}
update	plan-same	{"config":{"mode":"edit","planEnabled":true},"keys":["mode","planEnabled"],"needsPlanModeExitReminder":"<absent>","rebuilds":0}
update	language-idle	{"config":{"language":"fr"},"keys":["language"],"needsPlanModeExitReminder":"<absent>","rebuilds":1}
update	language-active	{"config":{"language":"fr"},"keys":["language"],"needsPlanModeExitReminder":"<absent>","rebuilds":0}
update	language-empty	{"config":{"language":""},"keys":["language"],"needsPlanModeExitReminder":"<absent>","rebuilds":1}
update	style-undefined	{"config":{"outputStyle":"<undefined>"},"keys":["outputStyle"],"needsPlanModeExitReminder":"<absent>","rebuilds":1}
update	style-set-active	{"config":{"outputStyle":{"name":"x","prompt":"p","keepCodingInstructions":true}},"keys":["outputStyle"],"needsPlanModeExitReminder":"<absent>","rebuilds":0}
update	all	{"config":{"mode":"yolo","planEnabled":false,"language":"it","outputStyle":{"name":"s","prompt":"q"}},"keys":["mode","planEnabled","language","outputStyle"],"needsPlanModeExitReminder":"<absent>","rebuilds":2}
update	nothing	{"config":{"mode":"edit","planEnabled":true},"keys":["mode","planEnabled"],"needsPlanModeExitReminder":"<absent>","rebuilds":0}
update	undefined-keys	{"config":{"mode":"edit"},"keys":["mode"],"needsPlanModeExitReminder":"<absent>","rebuilds":0}
mode	empty	build
plan-enabled	empty	false
mode	plan	plan
plan-enabled	plan	true
mode	plan-false	plan
plan-enabled	plan-false	false
mode	auto	auto
plan-enabled	auto	false
mode	plan-flag	build
plan-enabled	plan-flag	true
mode	bogus	bogus
plan-enabled	bogus	false
active	none	<undefined>
active	with-input	{"kind":"regular","inputId":"in-1","queueLength":3,"steerable":true,"turnId":"turn-1"}
active	no-input	{"kind":"compact","queueLength":0,"steerable":false,"turnId":"turn-2"}
tools	no-model	embedded	true
tools	no-model	result	["Agent|d-Agent|{\"type\":\"object\"}","Bash|d-Bash|{\"type\":\"object\",\"title\":\"bash\"}","Read|Read for no model|{\"type\":\"object\"}","WebSearch|d-WebSearch|{\"type\":\"object\"}","Write|d-Write|{\"type\":\"object\"}","mcp__x__y|d-mcp__x__y|{\"type\":\"object\"}","ToolSearch|d-ToolSearch|{\"type\":\"object\"}","DeferredToolCall|d-DeferredToolCall|{\"type\":\"object\"}","zeta_local|d-zeta_local|{\"type\":\"object\"}"]
tools	plain-model	embedded	true
tools	plain-model	search-mode	off
tools	plain-model	result	["Agent|d-Agent|{\"type\":\"object\"}","Bash|d-Bash|{\"type\":\"object\",\"title\":\"bash\"}","Read|Read for m-plain|{\"type\":\"object\"}","Write|d-Write|{\"type\":\"object\"}","mcp__x__y|d-mcp__x__y|{\"type\":\"object\"}","zeta_local|d-zeta_local|{\"type\":\"object\"}"]
tools	web-auto-local	embedded	true
tools	web-auto-local	search-mode	local
tools	web-auto-local	result	["Agent|d-Agent|{\"type\":\"object\"}","Bash|d-Bash|{\"type\":\"object\",\"title\":\"bash\"}","Read|Read for m-web|{\"type\":\"object\"}","WebSearch|d-WebSearch|{\"type\":\"object\"}","Write|d-Write|{\"type\":\"object\"}","mcp__x__y|d-mcp__x__y|{\"type\":\"object\"}","ToolSearch|d-ToolSearch|{\"type\":\"object\"}","DeferredToolCall|d-DeferredToolCall|{\"type\":\"object\"}","zeta_local|d-zeta_local|{\"type\":\"object\"}"]
tools	auto-native	embedded	true
tools	auto-native	search-mode	native
tools	auto-native	result	["Agent|d-Agent|{\"type\":\"object\"}","Bash|d-Bash|{\"type\":\"object\",\"title\":\"bash\"}","Read|Read for m-native|{\"type\":\"object\"}","Write|d-Write|{\"type\":\"object\"}","mcp__x__y|d-mcp__x__y|{\"type\":\"object\"}","ToolSearch|d-ToolSearch|{\"type\":\"object\"}","DeferredToolCall|d-DeferredToolCall|{\"type\":\"object\"}","zeta_local|d-zeta_local|{\"type\":\"object\"}"]
tools	auto-no-toolcall	embedded	true
tools	auto-no-toolcall	search-mode	off
tools	auto-no-toolcall	result	["Agent|d-Agent|{\"type\":\"object\"}","Bash|d-Bash|{\"type\":\"object\",\"title\":\"bash\"}","Read|Read for m-none|{\"type\":\"object\"}","Write|d-Write|{\"type\":\"object\"}","mcp__x__y|d-mcp__x__y|{\"type\":\"object\"}","zeta_local|d-zeta_local|{\"type\":\"object\"}"]
tools	native-unsupported	embedded	true
tools	native-unsupported	search-mode	THROWS Error: --toolsearch-mode native requires an Anthropic Messages provider.
tools	native-unsupported	result	THROWS Error: --toolsearch-mode native requires an Anthropic Messages provider.
tools	local-no-toolcall	embedded	true
tools	local-no-toolcall	search-mode	THROWS Error: --toolsearch-mode local requires a provider that supports tool calls.
tools	local-no-toolcall	result	THROWS Error: --toolsearch-mode local requires a provider that supports tool calls.
tools	bash-disallowed	embedded	false
tools	bash-disallowed	search-mode	off
tools	bash-disallowed	result	["Agent|d-Agent|{\"type\":\"object\"}","Bash|d-Bash|{\"type\":\"object\",\"title\":\"bash\"}","Glob|d-Glob|{\"type\":\"object\"}","Grep|d-Grep|{\"type\":\"object\"}","Read|Read for m-plain|{\"type\":\"object\"}","Write|d-Write|{\"type\":\"object\"}","mcp__x__y|d-mcp__x__y|{\"type\":\"object\"}","zeta_local|d-zeta_local|{\"type\":\"object\"}"]
cache	first	["Agent","Bash","Read","WebSearch","Write","mcp__x__y","zeta_local"]
cache	second	["Agent","Bash","Read","WebSearch","Write","mcp__x__y","ToolSearch","DeferredToolCall","zeta_local"]
cache	invalidated	null
cache	third	["Late"]
cache	registry-calls	2
notify	root-trace	[{"type":"AssistantMessageDelta","toolCallId":"<none>","ctx":{"traceId":"t-root","sessionId":"sess_child"}}]
notify	own-trace	[{"type":"AssistantMessageDelta","toolCallId":"<none>","ctx":{"traceId":"t-own","sessionId":"sess_child"}}]
notify	origin-not-interaction	[{"type":"AssistantMessageDelta","toolCallId":"c1","ctx":{"traceId":"t-root","sessionId":"sess_child"}}]
notify	origin-interaction-name	[{"type":"PermissionRequested","toolCallId":"c1","ctx":{"traceId":"t-root","sessionId":"sess_child"}}]
notify	origin-interaction	[{"type":"permission_requested","toolCallId":"c1","ctx":{"traceId":"t-own","sessionId":"sess_child"}},{"type":"permission_requested","toolCallId":"tool_subagent_ag-1_c1","ctx":{"traceId":"t-own","sessionId":"sess_parent"}}]
notify	origin-interaction-no-call	[{"type":"permission_requested","toolCallId":"<none>","ctx":{"traceId":"t-root","sessionId":"sess_child"}}]
context	first	{"builder":1}
context	second	{"builder":1}
context	created	[{"snapshot":{"snapshotOf":"/w"},"memoryRoot":"<undefined>","options":{"persistEnvInfo":false}}]
context	existing	{"builder":"existing"}
pending	no-broker	THROWS TypeError: undefined is not an object (evaluating 'broker.listPendingRequests')
pending	plain-broker	[]
pending	inspectable	[{"requestId":"r1"},{"requestId":"r2"}]
pending	not-a-function	[]
"##;
}
