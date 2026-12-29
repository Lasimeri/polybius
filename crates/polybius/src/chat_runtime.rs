//! `chat_runtime`: the chat screen's turns on the ported runtime, behind the `--runtime` switch
//! (`POLYBIUS_RUNTIME=1`). Off, which is the default, the screen runs its own loop
//! (`chat_agent`) and nothing here is built.
//!
//! Built once per screen session ([`build_chat_runtime`]): the configuration of the session's
//! working directory (no user configuration is read: the screen's own one is `chat_config`'s),
//! a provider registry that holds the screen's endpoint and model as one openai-compatible
//! personal provider, the model adapter of `zc_adapters::model` behind the provider model
//! runtime, the `AgentRuntime` of `create_agent_runtime` and the input facade over it. A turn
//! ([`ChatRuntime::spawn_prompt`]) is a named thread that calls the facade's `submit_prompt`
//! with the turn's cancel token and a per-turn event callback that carries every session event
//! to the screen's mailbox as `NetEvent::Session`; its last event is `NetEvent::Ended`, as the
//! screen's own turns end.
//!
//! The original's chain is `cli/src/tui-prompt-handler-runtime.ts` (the handler's
//! `submitPrompt` reaching the facade) and `bootstrap/src/app/input-facade.ts`.
//!
//! Dep fields left at the runtime's defaults in this first run (lanes/t18/STATUS.md lists them):
//! session store (`chat_store::ScreenStore` keeps its `SqliteSessionStore` private: lanes/t18
//! REQUESTS R-T18-1), session mailbox, logger, workspace hook admission and snapshot, image
//! processor, PDF document, artifact store, MCP, skills (the configuration's skills are off:
//! `skip_user_config` and no skill roots), subagent override, permission service (the runtime
//! builds its own).

use std::collections::BTreeMap;
use std::sync::Arc;

use serde_json::json;
use zc_adapters::config::config_factory::{ConfigFactoryOptions, create_config};
use zc_bootstrap::app::create_app::{CreateAgentRuntimeInput, assemble_agent_runtime_deps};
use zc_bootstrap::app::input_facade::{CreateInputFacadeDeps, InputFacade, create_input_facade};
use zc_bootstrap::app::provider_registry_model_runtime::{
    ApiProviderModelRuntime, ApiProviderModelRuntimeOptions,
};
use zc_bootstrap::app::runtime_config::{ResolveAppRuntimeConfigInput, resolve_app_runtime_config};
use zc_bootstrap::app::types::{
    PromptInput, SendInputOptions, SendInputResult, SubmitPromptOptions, ZCodeAppOptions,
};
use zc_bootstrap::model_config::{
    RuntimeExecutionConfigOptions, create_runtime_ai_sdk_model_execution_config,
};
use zc_bootstrap::model_factory::{CreateModelAdapterOptions, create_model_adapter};
use zc_bootstrap::runtime_platform_headers::RuntimePlatformFacts;
use zc_contracts::events::session_events::SessionEvent;
use zc_contracts::hooks::{HookEventName, HookJsonOutput, HookSpecificOutput};
use zc_contracts::interfaces::execution_port::ExecutionPort;
use zc_contracts::interfaces::file_system_port::FileSystemPort;
use zc_contracts::interfaces::http_client_port::HttpClientPort;
use zc_contracts::interfaces::permission_port::PermissionBrokerPort;
use zc_contracts::interfaces::session_port::{CollaborationMode, InputDelivery, TurnSteerResult};
use zc_contracts::interfaces::session_store_port::SessionStorePort;
use zc_contracts::logging::logger::{LogContext, Logger};
use zc_contracts::model::model::ModelSelection;
use zc_contracts::tracing::tracer::TraceContext;
use zc_core::hooks::runner::create_in_memory_hook_runner;
use zc_core::hooks::types::{
    HookCallback, HookCallbackReturn, HookRegistration, HookRunner, HookRunnerOptions,
};
use zc_core::runtime::agent_runtime::AgentRuntime;
use zc_core::runtime::execution_state::read_runtime_execution_state;
use zc_core::runtime::internal_methods::{AgentRuntimeCoreMethods, SetExecutionStateInput};
use zc_core::runtime::types::{ModelStreamingMode, ResumeSessionOptions};
use zc_core::tool::registry::ToolRegistryRegisterOptions;
use zc_provider::config::schema::{
    parse_personal_model_config_rules, parse_personal_provider_config_map,
    parse_provider_config_map, parse_zcode_builtin_model_config_rules,
};
use zc_provider::registry::ProviderRegistry;
use zc_provider::resolver::{ProviderConfigResolver, ProviderConfigResolverInput};
use zc_rt::{CancelReason, CancelToken, Sender};
use zc_shared::runtime_env::EnvRecord;

use crate::chat_client::{NetEvent, Sampling, TurnEnd};
use crate::chat_runtime_broker::ScreenBroker;

/// The environment variable that turns the runtime path on (`1`).
pub const RUNTIME_ENV: &str = "POLYBIUS_RUNTIME";

/// The provider id the screen's endpoint is registered under when the extras name none
/// ([`ChatRuntimeExtras::provider_id`]): the screen's own provider id, as path A names it.
/// Run 11 (item 3): before, `personal:polybius`; the original names a configured provider by
/// its own id in the system message's model line (`local/m` for a user file's provider `local`,
/// lanes/t18/model_line_probe.ts case CONFIGURED), so the screen's endpoint carries the id
/// path A's endpoint carries.
pub const RUNTIME_PROVIDER_ID: &str = crate::chat_session::PROVIDER_ID;

/// Whether the environment turns the runtime path on (`POLYBIUS_RUNTIME=1`).
pub fn runtime_switch_from_env(env: impl Fn(&str) -> Option<String>) -> bool {
    env(RUNTIME_ENV).is_some_and(|value| value.trim() == "1")
}

/// What the runtime of one chat session is built from.
#[derive(Clone)]
pub struct ChatRuntimeInput {
    /// The screen's session id.
    pub session_id: String,
    /// The session's working directory (absolute).
    pub working_directory: String,
    /// The home directory the configuration and the skill roots resolve against.
    pub home: String,
    /// Where the runtime keeps its own files (memory root, subagent outputs).
    pub storage_root: String,
    /// The screen's endpoint (`--base-url`), the API root with `/v1`.
    pub base_url: String,
    /// The bearer token of the endpoint, when there is one.
    pub api_key: Option<String>,
    /// The screen's model.
    pub model: String,
    /// The environment the model adapter reads.
    pub env: EnvRecord,
    /// Runs commands (the screen's `chat_tools_exec::ports().execution`).
    pub execution_port: Option<Arc<dyn ExecutionPort>>,
    /// Reads and writes files (the session's `file_system`).
    pub file_system_port: Option<Arc<dyn FileSystemPort>>,
    /// The network client of WebFetch (the session's `http_client`).
    pub http_client_port: Option<Arc<dyn HttpClientPort>>,
    /// Run 8 (R-T18-15): the Bash background lifecycle of the same execution port (the
    /// session's `exec.bash_background`); `None` refuses `run_in_background` as the original
    /// does on a port without the lifecycle.
    pub bash_background_lifecycle: Option<
        Arc<dyn zc_core::tool::handlers::bash_background_lifecycle::BashBackgroundLifecycleExecutionPort>,
    >,
}

/// What the runtime of one chat session is built from besides [`ChatRuntimeInput`] (the run-2
/// additions; the default is the first run's runtime).
#[derive(Clone, Default)]
pub struct ChatRuntimeExtras {
    /// (run 13) The screen store's artifact root (`ScreenStore::artifact_root`): the runtime's
    /// tool artifact store writes its workspace checkpoints there, where `/rewind` and `/fork`
    /// read them (create-app.ts hands `artifactStore` to the runtime; without one the runtime
    /// takes no checkpoint, measured: `/rewind` said "No workspace checkpoints are available
    /// yet." on path B). `None`: no artifact store (saving off).
    pub artifact_root: Option<String>,
    /// The session store the runtime saves its turns in: the screen's own open database
    /// (`ScreenStore::sqlite`), so that both paths write through one connection. `None`: the
    /// runtime's turns are not saved.
    pub session_store: Option<Arc<dyn SessionStorePort>>,
    /// The user's sampling settings (`--temperature`, `--top-p`, `--max-tokens`), sent in every
    /// request as the screen's own client sends them.
    pub sampling: Sampling,
    /// (run 3) The other models of the endpoint (the screen's model list): listed in the
    /// provider's `personalModelIds` beside the session's model, so that
    /// [`ChatRuntime::set_model`] can bind one of them and the session keeps its history.
    pub models: Vec<String>,
    /// (run 16) The context windows of the endpoint's models where they are not
    /// `context_window`: after `/model` the original's output limit follows the new model's
    /// window (lanes/t18/model_window_limit_probe.ts).
    pub model_windows: Vec<(String, u64)>,
    /// (run 3) The session is a saved one (`--continue`, `--resume ID`, `/resume`): the
    /// runtime reads its conversation from `session_store` at the first user execution
    /// (create-app.ts `prepareResume` -> `resumeFromStore`).
    pub resume: bool,
    /// (run 4) The configuration sources of path A: `Some(env)` reads the user file
    /// (`<home>/.polybius/cli/config.json`), the project files and the `ZCODE_*` variables of
    /// `env` with the original's precedence (`create_config`, as `ScreenConfig::load` does);
    /// `None` keeps the first run's runtime (no user file, no variables).
    pub config_env: Option<Vec<(String, String)>>,
    /// (run 4) The wire protocol of the configured provider (`api.type`); `None`: chat
    /// completions (the screen's own endpoint).
    pub api_type: Option<zc_provider::config::provider_config::ProviderApiType>,
    /// (run 4) The configured provider's request headers (`api.headers`), in order.
    pub headers: Vec<(String, String)>,
    /// (run 4) The configured model's `properties.contextWindow` (`None`: 128000).
    pub context_window: Option<u64>,
    /// (run 4) The configured model's reasoning rule (its levels, selected level and both
    /// option maps): the runtime's model rule declares them, so the request carries the fields
    /// path A's `ScreenEndpoint::option_fields` adds. `None`: the single level `default`.
    pub reasoning: Option<crate::chat_config::ReasoningRule>,
    /// (run 4) The configured model's `optionSpecs.maxOutputTokens.max`.
    pub max_output_tokens: Option<u64>,
    /// (run 4) The built-in memory (the session's `ChatSession::memory`; `--no-memory` and
    /// `POLYBIUS_MEMORY=off` give one that is off). On: its five tools are registered in the
    /// runtime's tool registry, every prompt is stored, earlier turns that fit it are recalled.
    pub memory: Option<crate::chat_memory::Memory>,
    /// (run 4) The session's MCP servers (`ChatSession::mcp`, started by path A's
    /// `start_mcp_from` with its rule that a project-declared server waits for the user's
    /// word). Before every turn the runtime waits for the connects and registers the
    /// `mcp__SERVER__TOOL` entries of the same client when they changed.
    pub mcp: Option<Arc<crate::chat_mcp::McpSession>>,
    /// (run 4) The session's skill port (`ChatSession::skills`, path A's skill roots). The
    /// runtime uses it when the configuration enables skills (create_app.rs
    /// `resolve_skill_port`); `None`: the runtime's own adapter over the home's and the
    /// configuration's roots.
    pub skill_port: Option<Arc<dyn zc_contracts::skills::index::SkillPort>>,
    /// (run 6) The screen session whose "Always allow in this project" grants the broker holds
    /// (`ScreenBroker::hold_grants`, ruling R-T18-6): the same grants path A keeps, listed and
    /// removed by `/permissions`, stored for the project when the screen saves. `None`: the
    /// panel answers every request the runtime sends.
    pub grants: Option<crate::chat_session::ChatSession>,
    /// (run 7) Session titles: the runtime's own title generation (`titleGeneration.enabled`)
    /// asks the session's model for a title after the first prompt and saves it in the session
    /// store. The screen sets it when its titles are on (`TitleTransport` not `Off`) and the
    /// session is saved.
    pub titles: bool,
    /// (run 7) The configuration's providers (`ScreenConfig::registry_providers`), registered
    /// under their own ids beside the screen's endpoint, so that `/model PROVIDER/MODEL` of a
    /// configured provider binds the session to it ([`ChatRuntime::set_model`]).
    pub providers: Vec<zc_provider::resolver::Provider>,
    /// (run 10) The original's own project memory (its extraction request after a turn with
    /// tool calls, its files under `<storage root>/memories`). Off unless the user's
    /// configuration turns it on explicitly ([`project_memory_explicitly_on`]); off, the
    /// runtime's `memory.enabled` is false (lanes/t18/project_memory_switch_probe.ts: the
    /// original sends no extraction request with `memory.enabled` false or `memory.use` false).
    /// The screen's memory is XKS-Memory ([`ChatRuntimeExtras::memory`]).
    pub project_memory: bool,
    /// (run 17) The session's permission mode and whether plan mode is on, as the runtime starts
    /// with them; later switches go through [`ChatRuntime::set_execution_state`].
    pub mode: Option<(CollaborationMode, bool)>,
    /// (run 17) This program's own home file (`chat::home_file_instructions`: none with
    /// `--no-home-file` or `--system`), which the original does not have: its text goes before
    /// the instruction files the original's context source finds ([`HomeFileContextSource`]).
    /// The environment facts, the date and the original's instruction files come from that
    /// source itself, the default of `create_app.rs`.
    pub home_file: Option<zc_contracts::interfaces::context_source_port::ResolvedUserInstructions>,
    /// (run 10) The custom system prompt (`--system`, `/system TEXT`): the runtime's
    /// `systemPrompt`, which replaces the prompt's body as path A's `custom_system_prompt`.
    pub system_prompt: Option<String>,
    /// (run 11) The agent profiles the screen loaded (`ChatSession::agent_profiles`: the home's
    /// `agents` directory, then the project's `.polybius/agents` and `.zcode/agents`), handed to
    /// the runtime as create-app.ts hands `loadZCodeAgentProfiles`'s result to
    /// `resolveAppRuntimeConfig` (`subagentProfiles`, `builtInSubagentModelSelectionOverrides`).
    /// `None`: the runtime knows the built-in agents only.
    pub agent_profiles: Option<Arc<zc_core::subagent::profile::LoadZCodeAgentProfilesResult>>,
    /// (run 11) The id the screen's endpoint is registered under: the endpoint's provider id
    /// (`Endpoint::provider_id`, a configured provider's own id, else the screen's
    /// `polybius`). `None`: [`RUNTIME_PROVIDER_ID`].
    pub provider_id: Option<String>,
}

/// (run 17) The original's context source ([`NodeContextSourceAdapter`]) with this program's own
/// home file before the instruction files it finds (`chat::with_home_file`, path A's rule).
/// Everything else of the snapshot is the adapter's. Used only when there is a home file.
///
/// [`NodeContextSourceAdapter`]: zc_adapters::context::index::NodeContextSourceAdapter
struct HomeFileContextSource {
    home_file: zc_contracts::interfaces::context_source_port::ResolvedUserInstructions,
    files: zc_adapters::context::index::NodeContextSourceAdapter,
}

impl zc_contracts::interfaces::context_source_port::ContextSourcePort for HomeFileContextSource {
    fn resolve_context_sources(
        &self,
        request: &zc_contracts::interfaces::context_source_port::ContextSourceRequest,
        options: &zc_contracts::interfaces::context_source_port::ContextSourceResolveOptions,
        cancel: &CancelToken,
    ) -> Result<
        zc_contracts::interfaces::context_source_port::ContextSourceSnapshot,
        zc_contracts::interfaces::session_port::PortError,
    > {
        let mut snapshot = self
            .files
            .resolve_context_sources(request, options, cancel)?;
        snapshot.user_instructions = crate::chat::with_home_file(
            Some(self.home_file.clone()),
            snapshot.user_instructions.as_ref(),
        );
        Ok(snapshot)
    }
}

/// (run 10) Whether the configuration turns the original's project memory on explicitly: a
/// file or variable layer states `features.memory` true (not the default), and `memory.use` is
/// not false.
pub fn project_memory_explicitly_on(config: &crate::chat_config::ScreenConfig) -> bool {
    let stated = !matches!(
        config.key_source(&["features", "memory"]),
        None | Some(crate::chat_config::ConfigKeySource::Default)
    );
    stated && config.config().features.memory && config.config().memory.use_
}

impl ChatRuntimeExtras {
    /// (run 11) The id the screen's endpoint is registered under.
    pub fn provider(&self) -> &str {
        self.provider_id.as_deref().unwrap_or(RUNTIME_PROVIDER_ID)
    }

    /// The reasoning level the session's selections name: the configured rule's selected
    /// level, else [`REASONING_LEVEL`].
    pub fn reasoning_level(&self) -> String {
        self.reasoning
            .as_ref()
            .and_then(|rule| rule.level.clone())
            .unwrap_or_else(|| REASONING_LEVEL.to_string())
    }
}

/// The runtime of one chat session and its turn driver.
pub struct ChatRuntime {
    session_id: String,
    runtime: Arc<AgentRuntime>,
    facade: Arc<InputFacade>,
    model_runtime: ApiProviderModelRuntime,
    broker: Arc<ScreenBroker>,
    /// The screen turn that runtime events without a turn of their own belong to.
    screen_turn: Arc<std::sync::atomic::AtomicU64>,
    /// The model the session's requests name.
    model: String,
    /// The provider registry (the screen's endpoint and its models).
    registry: Arc<ProviderRegistry>,
    /// (run 11) The id the screen's endpoint is registered under.
    provider_id: String,
    /// (run 4) The reasoning level of the session's selections.
    level: String,
    /// (run 4) The built-in memory when it is on.
    memory: Option<crate::chat_memory::Memory>,
    /// (run 7) The recall block of the turn about to start, taken by the UserPromptSubmit hook.
    recall: RecallSlot,
    /// (run 4) The working directory the memory stores turns under.
    working_directory: String,
    /// (run 13) The forwarder of the turns the runtime starts by itself.
    own_turns: Arc<OwnTurnSink>,
    /// (run 15) The forwarder of every session event.
    session_events: Arc<SessionEventForwarder>,
    /// (run 15) The store the runtime saves in (`None`: saving is off).
    session_store: Option<Arc<dyn SessionStorePort>>,
}

/// (run 15) The original's `subscribeSessionEvents`: every session event of the runtime and of
/// its children goes to the screen as `NetEvent::RuntimeSessionEvent`, whatever call runs.
#[derive(Default)]
struct SessionEventForwarder {
    tx: std::sync::Mutex<Option<Sender<NetEvent>>>,
}

impl zc_contracts::interfaces::session_port::SessionEventSink for SessionEventForwarder {
    fn on_session_event(&self, event: &SessionEvent) {
        let tx = self.tx.lock().unwrap_or_else(|p| p.into_inner()).clone();
        if let Some(tx) = tx {
            let _ = tx.send(NetEvent::RuntimeSessionEvent {
                event: Box::new(event.clone()),
            });
        }
    }
}

/// (run 13) A turn the runtime starts by itself (a background command's completion notice
/// queued while no call of the screen runs) has no `on_event` of a screen call; this sink,
/// subscribed once at the build (`subscribeEvents`), forwards its events to the screen as
/// `NetEvent::RuntimeOwnTurn` while no screen call (prompt, compaction, input) is running.
struct OwnTurnSink {
    tx: std::sync::Mutex<Option<Sender<NetEvent>>>,
    /// How many screen calls run now (their own `on_event` carries their events).
    driven: std::sync::atomic::AtomicUsize,
}

impl zc_contracts::interfaces::session_port::SessionEventSink for OwnTurnSink {
    fn on_session_event(&self, event: &SessionEvent) {
        if self.driven.load(std::sync::atomic::Ordering::SeqCst) > 0 {
            return;
        }
        let tx = self.tx.lock().unwrap_or_else(|p| p.into_inner()).clone();
        if let Some(tx) = tx {
            let _ = tx.send(NetEvent::RuntimeOwnTurn {
                event: Box::new(event.clone()),
            });
        }
    }
}

/// Counts one screen call as running until dropped.
struct Driven(Arc<OwnTurnSink>);

impl Driven {
    fn new(sink: &Arc<OwnTurnSink>) -> Driven {
        sink.driven
            .fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        Driven(sink.clone())
    }
}

impl Drop for Driven {
    fn drop(&mut self) {
        self.0
            .driven
            .fetch_sub(1, std::sync::atomic::Ordering::SeqCst);
    }
}

/// (run 7) The recall block one turn hands to the runtime's UserPromptSubmit hook.
type RecallSlot = Arc<std::sync::Mutex<Option<String>>>;

/// (run 7, item 1) An in-memory hook runner (`createInMemoryHookRunner`) with one in-process
/// UserPromptSubmit hook: it takes the block left in `recall` and returns it as
/// `hookSpecificOutput.additionalContext`; with no block it returns nothing.
fn recall_hook_runner(recall: RecallSlot) -> Arc<dyn HookRunner> {
    let runner = create_in_memory_hook_runner(Some(HookRunnerOptions::default()));
    let callback: HookCallback = Arc::new(move |_input, _context| {
        let block = recall.lock().ok().and_then(|mut slot| slot.take());
        Ok(match block {
            Some(block) => HookCallbackReturn::Output(HookJsonOutput {
                hook_specific_output: Some(HookSpecificOutput::UserPromptSubmit {
                    additional_context: Some(block.trim_end().to_string()),
                }),
                ..HookJsonOutput::default()
            }),
            None => HookCallbackReturn::Void,
        })
    });
    runner.register(HookRegistration {
        admission: None,
        async_: None,
        callback,
        descriptor: None,
        event: HookEventName::UserPromptSubmit,
        matcher: None,
        source: Some("polybius-memory".to_string()),
        source_kind: None,
        timeout_ms: None,
    });
    Arc::new(runner)
}

/// Run 8 (R-T18-14): the runtime's own `McpPort`, served over the screen's MCP session (the
/// servers the screen started; a project's server still waits for the user's word, because only
/// the screen connects). The runtime's `initializeMcp` and `refreshMcpToolsIfChanged` list and
/// register the tools themselves. Listing waits for the screen's connects first, as the
/// original's `initializeMcp` waits for its startup; the revision is the session's, so a server
/// the user admits later reaches the next turn. A connect the runtime asks for connects nothing
/// new: it waits for the screen's connects and reports what they reached.
struct ScreenMcpPort {
    session: Arc<crate::chat_mcp::McpSession>,
    adapter: Arc<zc_adapters::mcp::index::McpAdapter>,
}

impl ScreenMcpPort {
    fn new(session: Arc<crate::chat_mcp::McpSession>) -> ScreenMcpPort {
        let adapter = session.adapter();
        ScreenMcpPort { session, adapter }
    }

    fn ready(
        &self,
        cancel: &CancelToken,
    ) -> Result<(), zc_contracts::interfaces::session_port::PortError> {
        self.session
            .wait_ready(cancel)
            .map_err(zc_contracts::interfaces::session_port::PortError::Cancelled)
    }
}

impl zc_contracts::interfaces::mcp_port::McpPort for ScreenMcpPort {
    fn implements(&self, method: zc_contracts::interfaces::mcp_port::McpOptionalMethod) -> bool {
        zc_contracts::interfaces::mcp_port::McpPort::implements(self.adapter.as_ref(), method)
    }

    fn connect_configured_servers(
        &self,
        _servers: &[(String, zc_contracts::interfaces::mcp_port::McpServerConfig)],
        _options: &zc_contracts::interfaces::mcp_port::McpConnectOptions,
        cancel: &CancelToken,
    ) -> Result<
        zc_contracts::interfaces::mcp_port::McpConnectionSnapshot,
        zc_contracts::interfaces::session_port::PortError,
    > {
        self.ready(cancel)?;
        Ok(zc_contracts::interfaces::mcp_port::McpConnectionSnapshot {
            statuses: self.adapter.status()?,
            tools: self.adapter.list_tools()?,
        })
    }

    fn connect_server(
        &self,
        name: &str,
        _config: &zc_contracts::interfaces::mcp_port::McpServerConfig,
        _options: &zc_contracts::interfaces::mcp_port::McpConnectOptions,
        cancel: &CancelToken,
    ) -> Result<
        zc_contracts::interfaces::mcp_port::McpServerStatus,
        zc_contracts::interfaces::session_port::PortError,
    > {
        self.ready(cancel)?;
        self.adapter.status()?.get(name).cloned().ok_or_else(|| {
            zc_contracts::interfaces::session_port::PortError::failed(format!(
                "MCP server {name} is not started by the screen"
            ))
        })
    }

    fn disconnect_server(
        &self,
        name: &str,
    ) -> Result<
        Option<zc_contracts::interfaces::mcp_port::McpServerStatus>,
        zc_contracts::interfaces::session_port::PortError,
    > {
        zc_contracts::interfaces::mcp_port::McpPort::disconnect_server(self.adapter.as_ref(), name)
    }

    fn ping_server(
        &self,
        name: &str,
        timeout_ms: Option<i64>,
    ) -> Result<bool, zc_contracts::interfaces::session_port::PortError> {
        zc_contracts::interfaces::mcp_port::McpPort::ping_server(
            self.adapter.as_ref(),
            name,
            timeout_ms,
        )
    }

    fn status(
        &self,
    ) -> Result<
        zc_contracts::interfaces::shared::JsRecord<
            zc_contracts::interfaces::mcp_port::McpServerStatus,
        >,
        zc_contracts::interfaces::session_port::PortError,
    > {
        self.ready(&CancelToken::new())?;
        zc_contracts::interfaces::mcp_port::McpPort::status(self.adapter.as_ref())
    }

    fn list_tools(
        &self,
    ) -> Result<
        Vec<zc_contracts::interfaces::mcp_port::McpToolDescriptor>,
        zc_contracts::interfaces::session_port::PortError,
    > {
        self.ready(&CancelToken::new())?;
        zc_contracts::interfaces::mcp_port::McpPort::list_tools(self.adapter.as_ref())
    }

    fn tool_list_revision(&self) -> Option<i64> {
        i64::try_from(self.session.revision()).ok()
    }

    fn call_tool(
        &self,
        request: &zc_contracts::interfaces::mcp_port::McpCallToolRequest,
        options: &zc_contracts::interfaces::mcp_port::McpCallToolOptions,
        cancel: &CancelToken,
    ) -> Result<
        zc_contracts::interfaces::mcp_port::McpToolCallResult,
        zc_contracts::interfaces::session_port::PortError,
    > {
        zc_contracts::interfaces::mcp_port::McpPort::call_tool(
            self.adapter.as_ref(),
            request,
            options,
            cancel,
        )
    }

    fn read_resource(
        &self,
        request: &zc_contracts::interfaces::mcp_port::McpReadResourceRequest,
        options: &zc_contracts::interfaces::mcp_port::McpCallToolOptions,
        cancel: &CancelToken,
    ) -> Result<
        zc_contracts::interfaces::mcp_port::McpReadResourceResult,
        zc_contracts::interfaces::session_port::PortError,
    > {
        zc_contracts::interfaces::mcp_port::McpPort::read_resource(
            self.adapter.as_ref(),
            request,
            options,
            cancel,
        )
    }

    fn list_resources(
        &self,
        request: &zc_contracts::interfaces::mcp_port::McpListResourcesRequest,
        options: &zc_contracts::interfaces::mcp_port::McpCallToolOptions,
        cancel: &CancelToken,
    ) -> Result<
        zc_contracts::interfaces::mcp_port::McpListResourcesResult,
        zc_contracts::interfaces::session_port::PortError,
    > {
        zc_contracts::interfaces::mcp_port::McpPort::list_resources(
            self.adapter.as_ref(),
            request,
            options,
            cancel,
        )
    }

    fn list_resource_templates(
        &self,
        request: &zc_contracts::interfaces::mcp_port::McpListResourcesRequest,
        options: &zc_contracts::interfaces::mcp_port::McpCallToolOptions,
        cancel: &CancelToken,
    ) -> Result<
        zc_contracts::interfaces::mcp_port::McpListResourceTemplatesResult,
        zc_contracts::interfaces::session_port::PortError,
    > {
        zc_contracts::interfaces::mcp_port::McpPort::list_resource_templates(
            self.adapter.as_ref(),
            request,
            options,
            cancel,
        )
    }

    /// The screen owns the client and closes it (`McpSession::shut_down`); the runtime's
    /// close leaves it open.
    fn close(&self) -> Result<(), zc_contracts::interfaces::session_port::PortError> {
        Ok(())
    }
}

/// (run 4) Registers the memory's five tools (`Memory::entries`: MemoryRecall, MemorySearch,
/// MemoryRemember, MemorySessions, MemoryStats) in the runtime's tool registry, as a host adds
/// tool entries (the registry access of `whole_tool_bash_grants`). Returns how many.
fn register_memory_tools(runtime: &AgentRuntime, memory: &crate::chat_memory::Memory) -> usize {
    let entries = memory.entries();
    let count = entries.len();
    if count == 0 {
        return 0;
    }
    let registry = runtime.get_tool_registry();
    for entry in entries {
        registry.register(
            entry,
            ToolRegistryRegisterOptions {
                silent_duplicate_warning: Some(true),
            },
        );
    }
    runtime.invalidate_tool_cache();
    count
}

/// A logger that keeps nothing (the screen has no log of its own).
struct QuietLogger;

impl Logger for QuietLogger {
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
        Arc::new(QuietLogger)
    }
}

/// The registry of one personal provider: the screen's endpoint as an openai-compatible API
/// with the screen's model. The model rule declares text in and out and tool calls; it declares
/// no option, so the request carries no reasoning or output budget field.
///
/// Of the original's built-in model rules only the input formats are applied (rows:
/// lanes/t23/builtin_rules_probe.out, node 26.15.0; 24.14.0 is not measured). NOT APPLIED, counted
/// over the 60 recorded models that a rule names and no configuration describes: the context
/// window (60 have another one than the screen's 128000), the output maximum (54 have another
/// one than 32000), the reasoning levels (29 have others than the catch-all rule's), JSON schema
/// output (21 have it). The other switches and the output format are the catch-all's in all 60.
/// The bundle's 34 rules by provider site that also set input formats name hosts and are not
/// read here. The rules are the bundled release's, also when the configuration names another.
fn screen_registry(
    input: &ChatRuntimeInput,
    extras: &ChatRuntimeExtras,
) -> Result<Arc<ProviderRegistry>, String> {
    // Run 11: the endpoint carries the configured provider's id; that provider's other models
    // are listed on it too (the configured entry of the same id is left out below).
    let mut own_models = extras.models.clone();
    // Run 16: each other model's own window (and, of a configured provider, its own output
    // maximum unless the user set one) as a rule of that model.
    let mut own_limits: Vec<(String, serde_json::Value)> = extras
        .model_windows
        .iter()
        .map(|(model, window)| {
            let limits = json!({"properties": {"contextWindow": window}});
            (model.clone(), limits)
        })
        .collect();
    let mut own_format: Option<serde_json::Value> = None;
    for provider in &extras.providers {
        if provider.provider_id == extras.provider() {
            own_models.extend(provider.models.iter().map(|model| model.model_id.clone()));
            for model in &provider.models {
                let config =
                    serde_json::to_value(model.config.complete()).map_err(|e| e.to_string())?;
                let mut limits = json!({});
                if let Some(window) = config.pointer("/properties/contextWindow") {
                    limits["properties"] = json!({"contextWindow": window});
                }
                // What the model takes (pictures, videos, PDF files) as the configuration
                // resolved it, in the original's order: the built-in rules by the model's id,
                // the personal configuration over them (resolver.ts 209 to 212).
                if let Some(format) = config.pointer("/properties/inputFormat") {
                    limits["properties"]["inputFormat"] = format.clone();
                    if model.model_id == input.model {
                        own_format = Some(json!({"properties": {"inputFormat": format}}));
                    }
                }
                if extras.sampling.max_tokens.is_none_or(|tokens| tokens == 0)
                    && let Some(max) = config.pointer("/optionSpecs/maxOutputTokens/max")
                {
                    limits["optionSpecs"] = json!({"maxOutputTokens": {"max": max}});
                }
                own_limits.retain(|(known, _)| *known != model.model_id);
                own_limits.push((model.model_id.clone(), limits));
            }
        }
    }
    // The session's own model keeps `context_window` and `max_output_tokens`; its input format is
    // a rule of its own id, so that a model without a configuration inherits none from `.*`.
    own_limits.retain(|(model, _)| !model.is_empty() && *model != input.model);
    own_limits.extend(own_format.map(|format| (input.model.clone(), format)));
    let own_rules: Vec<serde_json::Value> = own_limits
        .into_iter()
        .map(|(model, config)| {
            json!({"providerId": extras.provider(), "modelId": model, "config": config})
        })
        .collect();
    let max_output = extras
        .sampling
        .max_tokens
        .filter(|tokens| *tokens > 0)
        .or(extras.max_output_tokens.filter(|tokens| *tokens > 0))
        // Run 9 item 4: 32000, the `maxOutputTokens.max` of the original's catch-all model rule
        // `.*` (config/provider/zcode-builtin.json), which a personal openai-compatible
        // provider's model without a user limit gets: its main request sends
        // `max_completion_tokens=32000` (lanes/t18/main_request_limit_probe.ts). Was 32768.
        .unwrap_or(32000);
    // Run 4: a configured reasoning rule declares the model's own levels and maps (the
    // original's model rule). Run 5: the user's `temperature` and `top_p` go into the rule's
    // output map (or, when that map is no single map literal, its level map), as path A sends
    // them beside the reasoning fields.
    let (levels, level_map, option_map) = match &extras.reasoning {
        Some(rule) => {
            let fields = sampling_fields(&extras.sampling);
            match splice_map_fields(&rule.max_output_tokens_map, &fields) {
                Some(option_map) => (rule.levels.clone(), rule.level_map.clone(), option_map),
                None => (
                    rule.levels.clone(),
                    splice_map_fields(&rule.level_map, &fields)
                        .unwrap_or_else(|| rule.level_map.clone()),
                    rule.max_output_tokens_map.clone(),
                ),
            }
        }
        None => (
            vec![REASONING_LEVEL.to_string()],
            "{}".to_string(),
            sampling_option_map(&extras.sampling),
        ),
    };
    // What the original's built-in rules say a model takes (pictures, videos, sound, PDF files), by
    // the model's id: the bundle's rules in their order, each cut down to its input format. They
    // are laid over the `.*` rule below; a configured model's own format, a personal rule, is laid
    // over them.
    let release: serde_json::Value =
        serde_json::from_str(crate::chat_config::BUNDLED_BUILTIN_RELEASE)
            .map_err(|e| e.to_string())?;
    let input_formats = release
        .pointer("/config/modelConfigRules/modelRules")
        .and_then(serde_json::Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|rule| {
            let format = rule.pointer("/config/properties/inputFormat")?;
            let config = json!({"properties": {"inputFormat": format}});
            Some(json!({"modelMatch": rule["modelMatch"], "config": config}))
        });
    let with_input_formats = |mut rules: serde_json::Value| {
        if let Some(rules) = rules["modelRules"].as_array_mut() {
            rules.extend(input_formats);
        }
        rules
    };
    let model_rules = with_input_formats(json!({
        "modelRules": [{
            "modelMatch": ".*",
            "config": {
                "enabled": true,
                "properties": {
                    "requiresMfjsToolSchema": false,
                    "contextWindow": extras.context_window.unwrap_or(128000),
                    "inputFormat": {
                        "supportsText": true, "supportsImage": false, "supportsVideo": false,
                        "supportsAudio": false, "supportsPdf": false
                    },
                    "outputFormat": {"supportsText": true},
                    "supportsToolCall": true, "supportsJsonSchemaOutput": false,
                    // Run 8 item 4: false, the value of the original's catch-all rule `.*`
                    // (config/provider/zcode-builtin.json): the skills reminder, the hook
                    // context and the agent listing go as user messages before the prompt
                    // (lanes/t18/message_roles_probe.ts); with true they went as one system
                    // message after it, which a local chat template may reject.
                    "supportsNativeWebSearch": false, "supportsMidConversationSystem": false
                },
                "optionSpecs": {
                    "reasoningLevel": {"values": levels, "map": level_map},
                    "maxOutputTokens": {"max": max_output, "map": option_map}
                }
            }
        }],
        "modelApiRules": [], "providerSiteRules": [], "templateModelRules": [],
        "builtinProviderModelRules": []
    }));
    let api_type = extras
        .api_type
        .map_or("openai-chat-completions", |api| api.as_str());
    let mut api = json!({"type": api_type, "baseUrl": input.base_url});
    if !extras.headers.is_empty() {
        let headers: serde_json::Map<String, serde_json::Value> = extras
            .headers
            .iter()
            .map(|(name, value)| (name.clone(), json!(value)))
            .collect();
        api["headers"] = serde_json::Value::Object(headers);
    }
    let personal = json!({"providerRules": [{
        "providerId": extras.provider(), "providerName": extras.provider(),
        "config": {
            "group": "standard-personal",
            "access": {
                "type": "api-key",
                // No key: the placeholder `none` (`Authorization: Bearer none`). The screen's own
                // client sends no header; the resolver refuses an empty key
                // (`RequiredFieldMissing` on `access.apiKey`, lanes/t18/REQUESTS.md R-T18-3).
                "apiKey": input.api_key.clone().unwrap_or_else(|| "none".to_string())
            },
            "api": api,
            "personalModelIds": personal_model_ids(&input.model, &own_models)
        }
    }]});
    let text = |error: &dyn std::fmt::Display| error.to_string();
    let resolution = ProviderConfigResolver::new()
        .resolve(&ProviderConfigResolverInput {
            zcode_builtin_providers: parse_provider_config_map(&json!([])).map_err(|e| text(&e))?,
            personal_providers: parse_personal_provider_config_map(&personal)
                .map_err(|e| text(&e))?,
            zcode_builtin_model_rules: parse_zcode_builtin_model_config_rules(&model_rules)
                .map_err(|e| text(&e))?,
            personal_models: parse_personal_model_config_rules(
                &json!({"providerModelRules": own_rules, "manualProviderModelRules": []}),
            )
            .map_err(|e| text(&e))?,
            account_providers: parse_provider_config_map(&json!([])).map_err(|e| text(&e))?,
            ..ProviderConfigResolverInput::default()
        })
        .map_err(|e| text(&e))?;
    if !resolution.issues.is_empty() {
        return Err(format!(
            "the screen's endpoint as a provider: {:?}",
            resolution.issues
        ));
    }
    // Run 7 (item 7): the configuration's providers under their own ids, after the screen's
    // endpoint (a provider whose id is already registered is left out).
    let mut providers = resolution.registry_providers;
    for provider in &extras.providers {
        if !providers
            .iter()
            .any(|known| known.provider_id == provider.provider_id)
        {
            providers.push(provider.clone());
        }
    }
    Ok(Arc::new(
        ProviderRegistry::new(providers).map_err(|e| text(&e))?,
    ))
}

/// The provider's `personalModelIds`: the session's model first, then the endpoint's other
/// models (each once, empty ids left out).
fn personal_model_ids(model: &str, models: &[String]) -> Vec<String> {
    let mut ids = vec![model.to_string()];
    for id in models {
        if !id.is_empty() && !ids.contains(id) {
            ids.push(id.clone());
        }
    }
    ids
}

/// The reasoning level of every selection of the screen's provider: the model rule declares the
/// single value `default` (mapped to nothing). The original's registry refuses a selection
/// without a level (`setModel` answers "Reasoning level is required for <provider>/<model>",
/// lanes/t18/model_switch_probe.ts); the screen's selections therefore name it.
pub const REASONING_LEVEL: &str = "default";

/// The model selection of `model` on the screen's provider, with [`REASONING_LEVEL`].
pub fn model_selection(model: &str) -> Option<ModelSelection> {
    model_selection_at(model, REASONING_LEVEL)
}

/// (run 4) The model selection of `model` on the screen's provider with `level` (a configured
/// model's reasoning level, [`ChatRuntimeExtras::reasoning_level`]).
pub fn model_selection_at(model: &str, level: &str) -> Option<ModelSelection> {
    selection_on(RUNTIME_PROVIDER_ID, model, level)
}

/// (run 11) The model selection of `model` on `provider` with `level`.
pub fn selection_on(provider: &str, model: &str, level: &str) -> Option<ModelSelection> {
    serde_json::from_value(json!({
        "providerId": provider, "modelId": model,
        "options": {"reasoningLevel": level}
    }))
    .ok()
}

/// (run 5) The screen's grant rule on the runtime path. Since commit 1131463 the runtime's Bash
/// entry carries both resolvers of the original (R-T18-6; the run 3 interim that added the
/// capability resolver is gone). The screen does not use the Bash rule policy, by the user's
/// order (`chat_tools.rs`, `SessionGate`: "Always allow" covers the whole tool until the screen
/// exits, no prefix rules such as `npm run build:*`); this drops the entry's rule policy so the
/// runtime stores a whole-tool rule for Bash as for every other tool. The capability resolver
/// (`echo hi` runs without a question) stays.
fn whole_tool_bash_grants(runtime: &AgentRuntime) -> bool {
    let registry = runtime.get_tool_registry();
    let Some(entry) = registry.get("Bash") else {
        return false;
    };
    if entry.resolve_permission_rule_policy.is_none() {
        return false;
    }
    let mut entry = (*entry).clone();
    entry.resolve_permission_rule_policy = None;
    registry.register(
        entry,
        ToolRegistryRegisterOptions {
            silent_duplicate_warning: Some(true),
        },
    );
    runtime.invalidate_tool_cache();
    true
}

/// The option map of the endpoint's `maxOutputTokens` option (an expression of the provider's
/// option map language, evaluated into the request body at every request): the user's
/// sampling settings as the screen's own client sends them (`temperature`, `top_p`), then the
/// step's output budget as `max_completion_tokens` (the option's maximum is the user's
/// `--max-tokens`, else 32000, so the budget is at most it).
fn sampling_option_map(sampling: &Sampling) -> String {
    let mut fields = sampling_fields(sampling);
    // Run 9 item 4: the original's rule for an `openai-chat-completions` API maps
    // `maxOutputTokens` always (config/provider/zcode-builtin.json, `modelApiRules`): its main
    // request sends `max_completion_tokens=32000` when the user set no limit
    // (lanes/t18/main_request_limit_probe.ts) and its title request
    // `max_completion_tokens=5000` (lanes/t18/title_request_probe.ts). Path A sends
    // `max_tokens` only with `--max-tokens` (and `max_tokens=5000` for its title): a
    // difference of path A, measured in `the_request_settings_on_both_paths`.
    fields.push("'max_completion_tokens': maxOutputTokens".to_string());
    format!("{{{}}}", fields.join(", "))
}

/// The user's `temperature` and `top_p` as entries of an option map literal.
fn sampling_fields(sampling: &Sampling) -> Vec<String> {
    let mut fields = Vec::new();
    if let Some(temperature) = sampling.temperature {
        fields.push(format!("'temperature': {}", json!(temperature)));
    }
    if let Some(top_p) = sampling.top_p {
        fields.push(format!("'top_p': {}", json!(top_p)));
    }
    fields
}

/// (run 5) `map` with `fields` put in front of its entries, when `map` is one map literal
/// (`{...}`, the outer braces matching each other outside quoted strings); `None` otherwise.
/// No fields: the map unchanged.
fn splice_map_fields(map: &str, fields: &[String]) -> Option<String> {
    let text = map.trim();
    if fields.is_empty() {
        return Some(map.to_string());
    }
    if !text.starts_with('{') || !text.ends_with('}') {
        return None;
    }
    let mut depth = 0usize;
    let mut quote: Option<char> = None;
    let mut escaped = false;
    let last = text.len() - 1;
    for (at, ch) in text.char_indices() {
        if let Some(open) = quote {
            if escaped {
                escaped = false;
            } else if ch == '\\' {
                escaped = true;
            } else if ch == open {
                quote = None;
            }
            continue;
        }
        match ch {
            '\'' | '"' => quote = Some(ch),
            '{' | '[' | '(' => depth += 1,
            '}' | ']' | ')' => {
                depth = depth.checked_sub(1)?;
                if depth == 0 && at != last {
                    return None;
                }
            }
            _ => {}
        }
    }
    if depth != 0 || quote.is_some() {
        return None;
    }
    let inner = text[1..last].trim();
    let mut entries = fields.join(", ");
    if !inner.is_empty() {
        entries.push_str(", ");
        entries.push_str(inner);
    }
    Some(format!("{{{entries}}}"))
}

/// The app options of the screen's runtime (`ZCodeAppOptions`): the registry and the
/// permission broker; everything else is the original's default.
fn app_options(
    input: &ChatRuntimeInput,
    registry: Arc<ProviderRegistry>,
    broker: Option<Arc<dyn PermissionBrokerPort>>,
    env: &EnvRecord,
    level: &str,
    provider: &str,
) -> ZCodeAppOptions {
    let selection = selection_on(provider, &input.model, level);
    ZCodeAppOptions {
        configured_default_model_selection: selection,
        permission_broker: broker,
        skip_user_config: Some(true),
        ..ZCodeAppOptions::new(registry, env.clone())
    }
}

fn trace(trace_id: &str) -> Result<TraceContext, String> {
    serde_json::from_value(json!({"traceId": trace_id})).map_err(|error| error.to_string())
}

/// Builds the runtime and the input facade of one chat session. Nothing contacts the endpoint
/// here; the first request is the first turn's.
pub fn build_chat_runtime(input: &ChatRuntimeInput) -> Result<ChatRuntime, String> {
    build_chat_runtime_with(input, &ChatRuntimeExtras::default())
}

/// [`build_chat_runtime`] with the run-2 additions (`extras`).
pub fn build_chat_runtime_with(
    input: &ChatRuntimeInput,
    extras: &ChatRuntimeExtras,
) -> Result<ChatRuntime, String> {
    let registry = screen_registry(input, extras)?;
    let broker = ScreenBroker::new();
    if let Some(session) = &extras.grants {
        broker.hold_grants(session.clone());
    }
    let port: Arc<dyn PermissionBrokerPort> = broker.clone();
    let level = extras.reasoning_level();
    let mut options = app_options(
        input,
        registry.clone(),
        Some(port),
        &input.env,
        &level,
        extras.provider(),
    );
    options.session_store = extras.session_store.clone();
    options.skill_port = extras.skill_port.clone();
    // Run 17: the context source is the original's (create_app.rs makes it from the options'
    // environment); this program's home file goes before the files it finds.
    if let Some(home_file) = &extras.home_file {
        options.context_source_port = Some(Arc::new(HomeFileContextSource {
            home_file: home_file.clone(),
            files: zc_adapters::context::index::create_node_context_source_adapter(
                zc_adapters::context::index::NodeContextSourceAdapterOptions {
                    env: Some(input.env.clone()),
                },
            ),
        }));
    }
    // Run 4: with `config_env` the sources of path A (`ScreenConfig::load`): the user file under
    // `home`, the project files, the `ZCODE_*` variables of the environment.
    options.skip_user_config = Some(extras.config_env.is_none());
    let config_result = Arc::new(create_config(&ConfigFactoryOptions {
        skip_user_config: extras.config_env.is_none(),
        working_directory: Some(input.working_directory.clone()),
        env: extras.config_env.clone().unwrap_or_default(),
        home: input.home.clone(),
        ..ConfigFactoryOptions::default()
    }));
    let resolved = resolve_app_runtime_config(ResolveAppRuntimeConfigInput {
        cli_storage_root: input.storage_root.clone(),
        config_result: &config_result,
        options: &options,
        persisted_mode: None,
        built_in_mcp_servers: None,
        // Run 11 (item 1): the screen's loaded profiles, as create-app.ts passes them.
        built_in_subagent_model_selection_overrides: extras.agent_profiles.as_ref().map(|loaded| {
            zc_shared::subagent_runtime_config::BuiltInModelSelectionOverrides {
                explore: loaded.built_in_model_selection_overrides.explore.clone(),
                general_purpose: loaded
                    .built_in_model_selection_overrides
                    .general_purpose
                    .clone(),
            }
        }),
        plugin_hooks: None,
        plugin_mcp_servers: None,
        plugin_runtime_features: None,
        // create-app.ts line 273: `join(cliStorageRoot, "agents")` (before run 14 `subagents`).
        subagent_output_root_dir: format!("{}/agents", input.storage_root),
        subagent_profiles: extras
            .agent_profiles
            .as_ref()
            .map(|loaded| loaded.profiles.clone()),
        storage_root: None,
        working_directory: input.working_directory.clone(),
        workspace_identity: None,
    })
    .map_err(|error| format!("runtime configuration: {error}"))?;
    let mut resolved = resolved;
    // Run 10 (item 2): one memory system on the screen (XKS-Memory); the original's project
    // memory only when the configuration turns it on explicitly.
    if !extras.project_memory
        && let Some(memory) = resolved.runtime_config.memory.as_mut()
    {
        memory.enabled = Some(false);
    }
    // Run 10 (item 3): the custom system prompt replaces the prompt's body, as on path A.
    if extras.system_prompt.is_some() {
        resolved.runtime_config.system_prompt = extras.system_prompt.clone();
    }
    // tui-prompt-handler.ts `runtimeConfig.modelStreaming: "on"` (its `titleGeneration` is not
    // passed: the screen names its sessions itself).
    resolved.runtime_config.model_streaming = Some(ModelStreamingMode::On);
    // Run 17: the runtime starts in the session's permission mode (create-app.ts hands the
    // caller's `runtimeConfig.mode` or the project's stored mode).
    if let Some((mode, plan_enabled)) = extras.mode {
        resolved.runtime_config.mode = Some(mode);
        resolved.runtime_config.plan_enabled = Some(plan_enabled);
    }
    // Run 5 (R-T18-7, commit 1131463): the embedded-search branch off, as path A runs it
    // (`chat_tools_exec::EMBEDDED_SEARCH_BRANCH_ENABLED = false`): Glob and Grep are offered.
    resolved.runtime_config.embedded_search_branch_enabled = Some(false);
    // Run 8 (R-T18-15): the screen's port supports the Bash background lifecycle, so a
    // background command runs and its end queues a notice turn (the original tests the port
    // itself; lanes/t18/background_bash_probe.ts row LIFECYCLE).
    resolved.runtime_config.bash_background_lifecycle = input
        .bash_background_lifecycle
        .clone()
        .map(zc_core::runtime::types::HostBashBackgroundLifecycle);
    // Run 6: the original's own gate of the eleven dynamic workflow tools (CreateWorkflow to
    // ListModels): its CLI passes `dynamicWorkflowEnabled` false unless `--workflow-mode`
    // enables it (read, not probed); with false the original offers none of the eleven
    // (`lanes/t18/workflow_gate_probe.ts`: 28 tools unset or true, 17 with false). No workflow
    // script analyzer is installed in this build, so a workflow tool could not work.
    resolved.runtime_config.dynamic_workflow_enabled = Some(false);
    // Run 7 (item 4): tui-prompt-handler.ts passes `titleGeneration`; the runtime generates the
    // title on its session model and saves it (read, not probed).
    if extras.titles && extras.session_store.is_some() {
        resolved.runtime_config.title_generation =
            Some(zc_core::runtime::types::TitleGenerationConfig {
                enabled: Some(true),
                model_selection: None,
                timeout_ms: None,
            });
    }
    if resolved.runtime_config.model_selection.is_none() {
        return Err(format!(
            "runtime configuration: the registry does not select {}/{}",
            extras.provider(),
            input.model
        ));
    }
    let execution_config = create_runtime_ai_sdk_model_execution_config(
        &input.env,
        &RuntimeExecutionConfigOptions {
            app_version: Some(env!("CARGO_PKG_VERSION").to_string()),
            endpoint_routing_port: None,
            network: None,
            source_title: None,
            argv: Vec::new(),
            platform: RuntimePlatformFacts::current(),
            locale: None,
            time_zone: None,
        },
    )
    .map_err(|error| format!("model execution configuration: {error}"))?;
    let adapter = create_model_adapter(CreateModelAdapterOptions {
        env: Some(input.env.clone()),
        logger: None,
        model_io_dir: None,
        model_io_full_retention_enabled: None,
        stream_idle_timeout_ms: None,
        status_sink: None,
        execution_config,
    });
    let model_runtime = ApiProviderModelRuntime::new(ApiProviderModelRuntimeOptions {
        registry: registry.clone(),
        model_adapter: Arc::new(adapter),
    });
    model_runtime.start();
    let trace_context = trace("trace_polybius")?;
    let memory = extras.memory.clone().filter(|memory| memory.is_on());
    // Run 7 (item 1): the memory's recall block through the runtime's hook runner. The
    // runtime's dependencies carry `hookRunner` (types.ts line 353, port types.rs line 675);
    // `createRuntimeHookRunner` takes it when given. One in-process UserPromptSubmit hook
    // returns the block the turn thread left in `recall` as added context; the runtime sends it
    // as its own `<system-reminder>` user message before the prompt and keeps the prompt as
    // typed (lanes/t18/hook_recall_probe.ts).
    let recall: RecallSlot = Arc::new(std::sync::Mutex::new(None));
    let runtime_input = CreateAgentRuntimeInput {
        session_id: input.session_id.clone(),
        runtime_config: resolved.runtime_config,
        options,
        config_result,
        session_store: extras.session_store.clone(),
        session_mailbox_port: None,
        logger: None,
        execution_port: input.execution_port.clone(),
        workspace_hook_admission: None,
        workspace_hook_snapshot: None,
        file_system_port: input.file_system_port.clone(),
        http_client_port: input.http_client_port.clone(),
        image_processor_port: Some(Arc::new(
            zc_adapters::image::index::create_jimp_image_processor_adapter(),
        )),
        pdf_document_port: input.execution_port.clone().map(|execution_port| {
            Arc::new(
                zc_adapters::pdf::index::create_poppler_pdf_document_adapter(
                    zc_adapters::pdf::index::PopplerPdfDocumentAdapterOptions {
                        execution_port,
                        temp_root: None,
                    },
                ),
            ) as _
        }),
        artifact_store: extras.artifact_root.as_ref().map(|root| {
            let parent = std::path::Path::new(root)
                .parent()
                .map(|dir| dir.display().to_string())
                .unwrap_or_else(|| root.clone());
            let store: Arc<
                dyn zc_contracts::interfaces::tool_artifact_store_port::ToolArtifactStorePort,
            > = Arc::new(
                zc_adapters::storage::index::create_node_tool_artifact_store(
                    &zc_adapters::storage::index::NodeToolArtifactStoreOptions {
                        image_cache_root_dir: format!("{parent}/image-cache"),
                        pdf_cache_root_dir: Some(format!("{parent}/pdf-cache")),
                        root_dir: root.clone(),
                        video_cache_root_dir: format!("{parent}/video-cache"),
                    },
                ),
            );
            store
        }),
        // Run 8 (R-T18-14): the runtime's own MCP port over the screen's MCP session.
        mcp_port: extras.mcp.clone().map(|session| {
            let port: Arc<dyn zc_contracts::interfaces::mcp_port::McpPort> =
                Arc::new(ScreenMcpPort::new(session));
            port
        }),
        model_factory: model_runtime.model_factory(),
        model_io_dir: None,
        permission_service: None,
        app_version: Some(env!("CARGO_PKG_VERSION").to_string()),
        trace_context: trace_context.clone(),
        home_directory: Some(input.home.clone()),
        extra_resolved_skill_roots: Vec::new(),
        disabled_skill_paths: Vec::new(),
        workflow_port: None,
    };
    let mut deps = assemble_agent_runtime_deps(&runtime_input);
    if memory.is_some() {
        deps.hook_runner = Some(recall_hook_runner(recall.clone()));
    }
    // create_app.rs `create_agent_runtime`, with the dependencies above.
    let runtime = AgentRuntime::new(
        runtime_input.session_id.clone(),
        runtime_input.runtime_config.clone(),
        deps,
    )
    .map_err(|error| format!("runtime: {error}"))?;
    whole_tool_bash_grants(&runtime);
    if let Some(memory) = &memory {
        register_memory_tools(&runtime, memory);
    }
    // create-app.ts `prepareUserExecutionBoundary` -> `prepareResume`: a saved session's
    // conversation is read from the store once, before the first user execution.
    let resume_pending = Arc::new(std::sync::atomic::AtomicBool::new(
        extras.resume && extras.session_store.is_some(),
    ));
    let resume_runtime = Arc::downgrade(&runtime);
    let boundary_trace = trace_context.clone();
    let shell_env = input.env.clone();
    let prepare: zc_bootstrap::app::types::PrepareUserExecutionBoundary =
        Arc::new(move |options| {
            let Some(runtime) = resume_runtime.upgrade() else {
                return Ok(());
            };
            // `initializeSessionShellEnvironment`: the Bash shell is settled once, before the
            // resume and the context, so that the shell the model is told is the one Bash runs
            // (lanes/t18/context_source_request_probe.ts, NOSHELL).
            let env = shell_env.clone();
            runtime.initialize_session_shell_environment_if_needed(
                zc_core::runtime::internal_methods::ShellSelectionArg::Lazy(Box::new(move || {
                    crate::chat_session::bash_shell_selection(&env)
                })),
            )?;
            if !resume_pending.swap(false, std::sync::atomic::Ordering::SeqCst) {
                return Ok(());
            }
            runtime
                .resume_from_store(Some(ResumeSessionOptions {
                    abort_signal: options.and_then(|options| options.abort_signal.clone()),
                    trace_context: Some(
                        options
                            .and_then(|options| options.trace_context.clone())
                            .unwrap_or_else(|| boundary_trace.clone()),
                    ),
                    ..ResumeSessionOptions::default()
                }))
                .map(|_| ())
        });
    let facade = create_input_facade(CreateInputFacadeDeps {
        cli_default_selection: None,
        artifact_store: None,
        custom_command_prompt_resolver: None,
        input_history_store: None,
        logger: Arc::new(QuietLogger),
        prepare_user_execution_boundary: prepare,
        runtime: runtime.clone(),
        session_id: input.session_id.clone(),
        trace_context,
    });
    let own_turns = Arc::new(OwnTurnSink {
        tx: std::sync::Mutex::new(None),
        driven: std::sync::atomic::AtomicUsize::new(0),
    });
    // The subscription lives as long as the runtime (it is never taken back).
    drop(runtime.subscribe_events(own_turns.clone()));
    let session_events = Arc::new(SessionEventForwarder::default());
    drop(runtime.subscribe_events(session_events.clone()));
    Ok(ChatRuntime {
        own_turns,
        session_events,
        session_store: extras.session_store.clone(),
        session_id: input.session_id.clone(),
        runtime,
        facade: Arc::new(facade),
        model_runtime,
        broker,
        screen_turn: Arc::new(std::sync::atomic::AtomicU64::new(0)),
        model: input.model.clone(),
        registry,
        provider_id: extras.provider().to_string(),
        level,
        memory,
        recall,
        working_directory: input.working_directory.clone(),
    })
}

/// The end of a runtime turn as the screen shows it: a cancelled turn is `Stopped`, an error
/// is `Failed` with its message.
fn turn_end<E: std::fmt::Display>(result: Result<impl Sized, E>, cancel: &CancelToken) -> TurnEnd {
    match result {
        _ if cancel.is_cancelled() => TurnEnd::Stopped,
        Ok(_) => TurnEnd::Complete,
        Err(error) => TurnEnd::Failed(error.to_string()),
    }
}

impl ChatRuntime {
    /// The session the runtime runs.
    pub fn session_id(&self) -> &str {
        &self.session_id
    }

    /// (run 11 item 4) The screen's `/system TEXT` (and `/system off`) after the runtime was
    /// built: the runtime's `systemPrompt` becomes `text` and its context prefix is rebuilt, so
    /// that the next request's system message is the one path A sends. The original has no
    /// command that changes the custom system prompt of a running session (read, not probed);
    /// the screen's command is its own, and this is how path B follows it. A prefix that cannot
    /// be rebuilt yet (before the first turn) is built from the new configuration at that turn.
    pub fn set_system_prompt(&self, text: Option<String>) {
        self.runtime.lock().config.system_prompt = text;
        let _ = zc_core::runtime::methods::context_refresh::rebuild_context_prefix(
            &self.runtime,
            zc_core::runtime::methods::context_refresh::RebuildContextPrefixOptions::default(),
        );
    }

    /// (run 14 item 1b) The user's automatic compaction setting (`/autocompact`,
    /// `--auto-compact`, README "Context compaction") on the runtime: `threshold` is the token
    /// count at which path A compacts (`SessionCompaction::auto_threshold`), `None` is `off`.
    /// The original's threshold is `contextWindow - min(maxOutputTokens, 21000) - bufferTokens`
    /// of its `compact` configuration; with the buffer 0 and the policy's window set to the
    /// threshold plus that reserve it is `threshold` to the token, and `enabled` false stops the
    /// automatic and the reactive compaction (lanes/t18/full_context_probe.ts, cases SEAM-BELOW,
    /// SEAM-ABOVE, OFF-ABOVE). The model's own window is not changed.
    pub fn set_compaction_threshold(&self, threshold: Option<u64>) {
        let (provider, model) = match self.model.split_once('/') {
            Some((provider, id)) if self.registry.get_provider(provider).is_some() => {
                (provider, id)
            }
            _ => (self.provider_id.as_str(), self.model.as_str()),
        };
        let max_output = self
            .registry
            .get_model(provider, model)
            .and_then(|found| {
                serde_json::to_value(found.config.complete().option_specs.max_output_tokens.max)
                    .ok()
            })
            .and_then(|max| max.as_f64())
            .filter(|max| *max > 0.0)
            .unwrap_or(32_000.0);
        let reserve = (max_output as i64)
            .min(zc_core::compact::policy::PREFLIGHT_AUTOCOMPACT_OUTPUT_RESERVE_TOKENS);
        let mut internal = self.runtime.lock();
        let mut compact = internal.config.compact.clone().unwrap_or_default();
        compact.enabled = Some(threshold.is_some());
        if let Some(threshold) = threshold {
            let threshold = i64::try_from(threshold).unwrap_or(i64::MAX);
            compact.context_window = Some(threshold.saturating_add(reserve));
            compact.buffer_tokens = Some(0);
        }
        internal.config.compact = Some(compact);
    }

    /// (run 14 item 1b) The automatic compactions that failed in a row (three open the
    /// original's circuit breaker; the screen's guard then stops a full context).
    pub fn auto_compact_failures(&self) -> u32 {
        u32::try_from(self.runtime.lock().auto_compact_consecutive_failures).unwrap_or(0)
    }

    /// The runtime itself.
    pub fn runtime(&self) -> &Arc<AgentRuntime> {
        &self.runtime
    }

    /// (run 17) The runtime's permission mode and whether plan mode is on (its tools
    /// EnterPlanMode and ExitPlanMode switch it during a turn).
    pub fn execution_state(&self) -> (CollaborationMode, bool) {
        let state = read_runtime_execution_state(&self.runtime);
        let mode = serde_json::from_value(json!(state.mode.as_str()))
            .expect("every execution permission mode is a collaboration mode");
        (mode, state.plan_enabled)
    }

    /// (run 17) A switch on the screen (`--mode`, `/mode`, Shift+Tab, the yolo toggle) reaches
    /// the runtime, as the original's `app.setMode` calls `runtime.setExecutionState`: the next
    /// permission question of a running turn follows it too.
    pub fn set_execution_state(
        &self,
        mode: CollaborationMode,
        plan_enabled: bool,
    ) -> Result<(), String> {
        self.runtime
            .set_execution_state(
                SetExecutionStateInput {
                    mode: Some(mode.as_str().to_string()),
                    plan_enabled: Some(plan_enabled),
                },
                None,
            )
            .map_err(|error| error.message())
    }

    /// The model the session's requests name (the screen's model when it was built). After
    /// `/model` the screen builds a new runtime: rebinding this one with the runtime's
    /// `setSessionModelSelection` to another model of the endpoint was measured to fail the
    /// next turn with `Model creation failed` (lanes/t18/STATUS.md).
    pub fn model(&self) -> &str {
        &self.model
    }

    /// (run 3) Binds the session to another model of the endpoint, keeping its history
    /// (create-app.ts `setModel` -> `setSessionModelSelection`, with the reasoning level the
    /// original requires: lanes/t18/model_switch_probe.ts). The model must be listed in the
    /// provider (`ChatRuntimeExtras::models`); otherwise `Err` and the session is unchanged
    /// (the screen then builds a new runtime, as in run 2).
    pub fn set_model(&mut self, model: &str) -> Result<(), String> {
        // Run 7 (item 7): `PROVIDER/MODEL` of a configured provider registered under its own
        // id ([`ChatRuntimeExtras::providers`]): the selection names that provider, with the
        // session's level when the model's rule offers it, else `default`.
        // Run 11: `PROVIDER/MODEL` naming the endpoint's own id selects MODEL on the endpoint.
        let model = match model.split_once('/') {
            Some((provider, id)) if provider == self.provider_id => id,
            _ => model,
        };
        if let Some((provider, id)) = model.split_once('/')
            && provider != self.provider_id
            && self.registry.get_provider(provider).is_some()
        {
            let mut codes = Vec::new();
            // The session's level first, then the levels the model's own rule declares (its
            // first is the one path A starts a configured model with).
            let mut levels = vec![self.level.clone()];
            if let Some(found) = self.registry.get_model(provider, id) {
                for level in &found.config.complete().option_specs.reasoning_level.values {
                    let level = level.to_string();
                    if !levels.contains(&level) {
                        levels.push(level);
                    }
                }
            }
            for level in &levels {
                let selection: Option<ModelSelection> = serde_json::from_value(json!({
                    "providerId": provider, "modelId": id,
                    "options": {"reasoningLevel": level}
                }))
                .ok();
                let Some(selection) = selection else {
                    continue;
                };
                let validation = self.registry.validate_selection(&selection);
                if validation.is_ok() {
                    self.runtime.set_session_model_selection(Some(selection));
                    self.model = model.to_string();
                    return Ok(());
                }
                codes.push(format!(
                    "{level}: {}",
                    validation.code().unwrap_or("invalid")
                ));
            }
            return Err(format!(
                "model {id} on {provider}: not selectable ({})",
                codes.join(", ")
            ));
        }
        let selection = selection_on(&self.provider_id, model, &self.level)
            .ok_or_else(|| format!("no selection for model {model}"))?;
        let validation = self.registry.validate_selection(&selection);
        if !validation.is_ok() {
            return Err(format!(
                "model {model} on {}: {}",
                self.provider_id,
                validation.code().unwrap_or("invalid")
            ));
        }
        self.runtime.set_session_model_selection(Some(selection));
        self.model = model.to_string();
        Ok(())
    }

    /// The screen turn the session events of [`ChatRuntime::send_input`] belong to (set by
    /// `spawn_prompt`, and by the screen when an input started a turn of its own).
    pub fn set_screen_turn(&self, turn: u64) {
        self.screen_turn
            .store(turn, std::sync::atomic::Ordering::SeqCst);
    }

    /// (run 13) The screen's mailbox for the turns the runtime starts by itself.
    pub fn forward_own_turns(&self, tx: Sender<NetEvent>) {
        *self.own_turns.tx.lock().unwrap_or_else(|p| p.into_inner()) = Some(tx);
    }

    /// (run 15) The screen's mailbox for every session event; taken back when the runtime is
    /// disposed of.
    pub fn forward_session_events(&self, tx: Sender<NetEvent>) {
        *self
            .session_events
            .tx
            .lock()
            .unwrap_or_else(|p| p.into_inner()) = Some(tx);
    }

    /// (run 15) What the interface reads of the session's subagents: the original's
    /// `createSubagentObservation` over this runtime, its session and its store. `None` while
    /// saving is off: there is no store to read (the original always has one).
    pub fn subagent_observation(
        &self,
    ) -> Option<zc_bootstrap::app::subagent_observation::SubagentObservation> {
        use zc_bootstrap::app::subagent_observation::{
            ObservationDeps, create_subagent_observation,
        };
        Some(create_subagent_observation(ObservationDeps {
            session_id: self.session_id.clone(),
            session_store: self.session_store.clone()?,
            runtime: self.runtime.clone(),
        }))
    }

    /// (run 13) The screen opened turn `turn` for a turn the runtime started by itself: its
    /// approval questions go to the screen's panel (the broker), as a prompt turn's do. The
    /// returned token is the screen's Escape for it.
    pub fn open_own_turn(&self, turn: u64, tx: Sender<NetEvent>) -> CancelToken {
        self.set_screen_turn(turn);
        let cancel = CancelToken::new();
        self.broker.activate(tx, turn, cancel.clone());
        cancel
    }

    /// (run 13) The turn the runtime started by itself ended.
    pub fn close_own_turn(&self) {
        self.broker.deactivate();
    }

    /// Runs `text` as turn `turn` on a named thread: every session event goes to `tx` as
    /// `NetEvent::Session`, the last event is `NetEvent::Ended`. `cancel` is the turn's Escape.
    pub fn spawn_prompt(&self, turn: u64, text: &str, cancel: CancelToken, tx: Sender<NetEvent>) {
        self.set_screen_turn(turn);
        let facade = self.facade.clone();
        let broker = self.broker.clone();
        broker.activate(tx.clone(), turn, cancel.clone());
        let text = text.to_string();
        let memory = self.memory.clone();
        let recall = self.recall.clone();
        let session_id = self.session_id.clone();
        let cwd = self.working_directory.clone();
        let name = format!("polybius-runtime-turn-{turn}");
        let driven = Driven::new(&self.own_turns);
        drop(zc_rt::registry::spawn(&name, move || {
            let _driven = driven;
            // Run 8 (R-T18-14): no registration here; the runtime's own MCP preparation lists
            // and registers the tools through `ScreenMcpPort`.
            // Run 4, the built-in memory on the turn's thread before the first request, as
            // path A's worker does: the earlier turns that fit the prompt (the dim row), then
            // the prompt is stored. Run 7: the block goes to the runtime's UserPromptSubmit
            // hook (`recall_hook_runner`), which hands it over as added context; the prompt
            // text stays the typed text.
            let prompt_text = text.clone();
            if let Some(memory) = &memory {
                if let Some(block) = memory.context(&text, &session_id, &cwd) {
                    if let Ok(mut slot) = recall.lock() {
                        *slot = Some(block.clone());
                    }
                    let _ = tx.send(NetEvent::Recalled { turn, block });
                }
                memory.record(xksm::harness::Role::User, &session_id, &cwd, &text);
            }
            let prompt = PromptInput::Text(prompt_text);
            let started = std::time::Instant::now();
            let events = tx.clone();
            // Run 5: the turn's trace for the memory, gathered from the same events.
            let trace = memory.as_ref().map(|_| {
                Arc::new(std::sync::Mutex::new(
                    crate::chat_runtime_events::MemoryTrace::new(&session_id),
                ))
            });
            let trace_sink = trace.clone();
            let on_event: Arc<dyn Fn(&SessionEvent) + Send + Sync> =
                Arc::new(move |event: &SessionEvent| {
                    if let Some(trace) = &trace_sink
                        && let Ok(mut trace) = trace.lock()
                    {
                        trace.apply(event);
                    }
                    let _ = events.send(NetEvent::Session {
                        turn,
                        event: Box::new(event.clone()),
                    });
                });
            let result = facade.submit_prompt(
                &prompt,
                Some(SubmitPromptOptions {
                    abort_signal: Some(cancel.clone()),
                    on_event: Some(on_event),
                    ..SubmitPromptOptions::default()
                }),
            );
            broker.deactivate();
            // Run 5: the turn's trace is stored as path A's `record_trace` stores it (each
            // thought, call, result and answer text in order; also for a stopped turn), the
            // turn's response as the answer when no answer text was streamed.
            if let (Some(memory), Some(trace)) = (&memory, trace) {
                let answer = result.as_ref().ok().map(|done| done.response.as_str());
                let gathered = match Arc::try_unwrap(trace) {
                    Ok(trace) => trace.into_inner().ok(),
                    Err(shared) => shared.lock().ok().map(|mut trace| {
                        std::mem::replace(
                            &mut *trace,
                            crate::chat_runtime_events::MemoryTrace::new(&session_id),
                        )
                    }),
                };
                if let Some(trace) = gathered {
                    for (role, row) in trace.rows(answer) {
                        memory.record(role, &session_id, &cwd, &row);
                    }
                }
            }
            let end = turn_end(result, &cancel);
            let millis = u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX);
            let _ = tx.send(NetEvent::Ended { turn, millis, end });
        }));
    }

    /// (run 4) `/compact [instructions]` as turn `turn` (the screen opened the running
    /// separator row): the line goes to the facade's `submitPrompt`, whose admission runs the
    /// runtime's manual compaction (turn.rs `parse_compact_command` -> `execute_manual_compact`).
    /// Every session event goes to `tx` as `NetEvent::Session` (the view turns the compaction
    /// events into the row's updates); the last event is `CompactionEvent::Ended` with the
    /// runtime's answer (`TurnResult::response`, the original's display text), as path A's
    /// command turn ends.
    pub fn spawn_compact(&self, turn: u64, line: &str, cancel: CancelToken, tx: Sender<NetEvent>) {
        self.set_screen_turn(turn);
        let facade = self.facade.clone();
        let broker = self.broker.clone();
        broker.activate(tx.clone(), turn, cancel.clone());
        let prompt = PromptInput::Text(line.to_string());
        let name = format!("polybius-runtime-compact-{turn}");
        let driven = Driven::new(&self.own_turns);
        drop(zc_rt::registry::spawn(&name, move || {
            let _driven = driven;
            let events = tx.clone();
            let on_event: Arc<dyn Fn(&SessionEvent) + Send + Sync> =
                Arc::new(move |event: &SessionEvent| {
                    let _ = events.send(NetEvent::Session {
                        turn,
                        event: Box::new(event.clone()),
                    });
                });
            let result = facade.submit_prompt(
                &prompt,
                Some(SubmitPromptOptions {
                    abort_signal: Some(cancel.clone()),
                    on_event: Some(on_event),
                    ..SubmitPromptOptions::default()
                }),
            );
            broker.deactivate();
            let answer = match &result {
                _ if cancel.is_cancelled() => None,
                Ok(done) => Some(done.response.clone()),
                Err(_) => Some(crate::chat_agent::COMPACT_FAILED_ANSWER.to_string()),
            };
            let end = turn_end(result, &cancel);
            let _ = tx.send(NetEvent::Compaction(
                crate::chat_client::CompactionEvent::Ended {
                    answer,
                    notice: None,
                    end,
                },
            ));
        }));
    }

    /// A prompt sent while turn `turn` runs (app-submit.ts `submitDuringActiveTurn`): the
    /// facade's `sendInput` with `delivery: "auto"` and the active turn's id as
    /// `expectedTurnId`, on a named thread (`polybius-runtime-input-<turn>-<n>`); the core's
    /// admission queues it (the runtime starts it after the turn) or rejects it. The answer
    /// goes to `tx` as `NetEvent::RuntimeInput`; the session events of the admission as
    /// `NetEvent::Session` of the screen's current runtime turn ([`ChatRuntime::set_screen_turn`]).
    /// A turn the admission started at once (the session went idle meanwhile) runs to its end
    /// on that thread: the screen opens a turn for it on `RuntimeInputOutcome::StartedTurn`
    /// and sets the screen turn; its events and its `Ended` carry that turn.
    pub fn send_input(
        &self,
        turn: u64,
        text: &str,
        expected_turn_id: Option<String>,
        cancel: CancelToken,
        tx: Sender<NetEvent>,
    ) -> zc_rt::registry::Handle<()> {
        let facade = self.facade.clone();
        let prompt = PromptInput::Text(text.to_string());
        let sequence = INPUT_SEQUENCE.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let name = format!("polybius-runtime-input-{turn}-{sequence}");
        let screen_turn = self.screen_turn.clone();
        let driven = Driven::new(&self.own_turns);
        zc_rt::registry::spawn(&name, move || {
            let _driven = driven;
            let events = tx.clone();
            let current = screen_turn.clone();
            let on_event: Arc<dyn Fn(&SessionEvent) + Send + Sync> =
                Arc::new(move |event: &SessionEvent| {
                    let _ = events.send(NetEvent::Session {
                        turn: current.load(std::sync::atomic::Ordering::SeqCst),
                        event: Box::new(event.clone()),
                    });
                });
            let expected = expected_turn_id.and_then(|id| serde_json::from_value(json!(id)).ok());
            let result = facade.send_input(
                &prompt,
                Some(SendInputOptions {
                    base: SubmitPromptOptions {
                        abort_signal: Some(cancel.clone()),
                        on_event: Some(on_event),
                        ..SubmitPromptOptions::default()
                    },
                    delivery: Some(InputDelivery::Auto),
                    expected_turn_id: expected,
                    ..SendInputOptions::default()
                }),
            );
            let outcome = match result {
                Ok(SendInputResult::Steer(TurnSteerResult::Queued {
                    pending_input_id,
                    queue_length,
                    ..
                })) => RuntimeInputOutcome::Queued {
                    pending_input_id,
                    queue_length,
                },
                Ok(SendInputResult::Steer(TurnSteerResult::Rejected { reason, .. })) => {
                    RuntimeInputOutcome::NotQueued(
                        serde_json::to_value(reason)
                            .ok()
                            .and_then(|value| value.as_str().map(str::to_string))
                            .unwrap_or_else(|| "rejected".to_string()),
                    )
                }
                Ok(SendInputResult::StartedTurn { completion, .. }) => {
                    let _ = tx.send(NetEvent::RuntimeInput {
                        turn,
                        text: text_of(&prompt),
                        outcome: RuntimeInputOutcome::StartedTurn,
                    });
                    let started = std::time::Instant::now();
                    let result = completion
                        .wait(&CancelToken::new())
                        .map_err(|error| error.to_string())
                        .and_then(|result| result.map_err(|error| error.to_string()));
                    let end = turn_end(result, &cancel);
                    let millis = u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX);
                    let _ = tx.send(NetEvent::Ended {
                        turn: screen_turn.load(std::sync::atomic::Ordering::SeqCst),
                        millis,
                        end,
                    });
                    return;
                }
                Err(error) => RuntimeInputOutcome::NotQueued(error.to_string()),
            };
            let _ = tx.send(NetEvent::RuntimeInput {
                turn,
                text: text_of(&prompt),
                outcome,
            });
        })
    }

    /// Stops the provider model runtime (the screen leaves or the session is replaced).
    pub fn dispose(&self) {
        *self
            .session_events
            .tx
            .lock()
            .unwrap_or_else(|p| p.into_inner()) = None;
        self.model_runtime.dispose();
    }
}

/// The sequence of the input threads' names.
static INPUT_SEQUENCE: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);

fn text_of(prompt: &PromptInput) -> String {
    match prompt {
        PromptInput::Text(text) => text.clone(),
        _ => String::new(),
    }
}

/// What the core's admission did with a prompt sent during a turn
/// ([`ChatRuntime::send_input`]).
#[derive(Debug, Clone, PartialEq)]
pub enum RuntimeInputOutcome {
    /// Queued (`Input queued.`): the runtime starts it after the active turn.
    Queued {
        /// `pendingInputId`.
        pending_input_id: String,
        /// `queueLength`.
        queue_length: i64,
    },
    /// The session was idle: the input started a turn of its own at once.
    StartedTurn,
    /// Not queued (`Input not queued: <reason>.`): the text goes back into the input box.
    NotQueued(String),
}

impl RuntimeInputOutcome {
    /// The status line the original sets (app-submit.ts).
    pub fn status(&self) -> String {
        match self {
            RuntimeInputOutcome::Queued { queue_length, .. } if *queue_length > 1 => {
                format!("Input queued ({queue_length} pending).")
            }
            RuntimeInputOutcome::Queued { .. } => "Input queued.".to_string(),
            RuntimeInputOutcome::StartedTurn => "Input started a turn.".to_string(),
            RuntimeInputOutcome::NotQueued(reason) => format!("Input not queued: {reason}."),
        }
    }
}

/// The screen's step after a runtime turn for the prompts it holds (`held`: those the runtime's
/// admission queued during the turn). The original's runtime clears its queue at the turn's end
/// and sends the queued prompt in no request (lanes/t18/queue_probe.ts, with and without a tool
/// call after the pause: `queued`, `queueLength 1`, then 1 or 2 requests without it and no event
/// in the 2 s after `turn_complete`); the screen keeps it, as path A does
/// (`chat::queue_after_turn`): after a completed turn the first held prompt starts the next
/// turn, after a stopped or failed one they all go back into the input box.
pub fn held_after_turn(
    held: &mut Vec<String>,
    end: &TurnEnd,
    typed: &str,
) -> crate::chat::QueueStep {
    crate::chat::queue_after_turn(held, end, typed)
}

/// The environment record of the process, for the model adapter (`process.env`).
pub fn process_env() -> EnvRecord {
    let mut env = EnvRecord::new();
    let all: BTreeMap<String, String> = zc_shared::port_env::process_env();
    for (key, value) in all {
        env.insert(key, value);
    }
    env
}

/// (run 4) Item 1: path B reads the configuration sources path A read (`env`: the process
/// environment `ScreenConfig::load` was given) and takes the configured provider's protocol,
/// headers and context window. The endpoint (`endpoint`: the screen's options after
/// `configure_options`, so `--base-url` / `--model` win as on path A) gives the headers; the
/// configuration's endpoint gives the protocol and window when it is the one of `model`.
pub fn configure_extras(
    extras: &mut ChatRuntimeExtras,
    config: &crate::chat_config::ScreenConfig,
    endpoint: &crate::chat_client::Endpoint,
    model: &str,
    env: Vec<(String, String)>,
) {
    extras.config_env = Some(env);
    extras.provider_id = Some(endpoint.provider_id.clone());
    extras.project_memory = project_memory_explicitly_on(config);
    extras.headers = endpoint.headers.clone();
    extras.reasoning = endpoint.reasoning.clone();
    extras.max_output_tokens = endpoint.max_output_tokens;
    if let Some(configured) = config.endpoint()
        && configured.provider_id == endpoint.provider_id
        && configured.model_id.as_deref() == Some(model)
    {
        extras.api_type = Some(configured.api_type);
        extras.context_window = configured.context_window;
    }
}

/// (run 4) The notice of a runtime rebuilt for a model the provider does not list: with saved
/// messages (`resumed`) the new runtime reads the session's history from the store at its first
/// turn; without, its history starts empty.
pub fn rebuilt_runtime_notice(model: &str, resumed: bool) -> String {
    if resumed {
        format!("runtime: a new runtime for model {model} (it resumes the session's saved history)")
    } else {
        format!(
            "runtime: a new runtime for model {model} (its history starts empty: nothing saved)"
        )
    }
}

/// Cancels a runtime turn's token with the user's reason (Escape).
pub fn interrupt_turn(cancel: &CancelToken) {
    cancel.cancel(CancelReason::User);
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::Value;

    fn input(model: &str) -> ChatRuntimeInput {
        ChatRuntimeInput {
            session_id: "sess_a".to_string(),
            working_directory: "/w".to_string(),
            home: "/h".to_string(),
            storage_root: "/s".to_string(),
            base_url: "http://127.0.0.1:9/v1".to_string(),
            api_key: None,
            model: model.to_string(),
            env: EnvRecord::default(),
            execution_port: None,
            file_system_port: None,
            http_client_port: None,
            bash_background_lifecycle: None,
        }
    }

    /// The registry's input format of `id`, and the rest of its configuration.
    fn registered(input: &ChatRuntimeInput, extras: &ChatRuntimeExtras, id: &str) -> [Value; 2] {
        let registry = screen_registry(input, extras).unwrap();
        let model = registry.get_model(extras.provider(), id).unwrap();
        let mut config = serde_json::to_value(model.config.complete()).unwrap();
        let format = config["properties"]["inputFormat"].take();
        [format, config]
    }

    /// The extras of a session whose endpoint is configured with the one model `id` of `config`.
    fn configured(id: &str, config: &Value) -> ChatRuntimeExtras {
        let personal = json!({"providerRules": [{
            "providerId": "local", "providerName": "local",
            "config": {
                "group": "standard-personal", "access": {"type": "api-key", "apiKey": "k"},
                "api": {"type": "openai-chat-completions", "baseUrl": "http://127.0.0.1:9/v1"},
                "personalModelIds": [id]
            }
        }]});
        let rules = json!({
            "modelRules": [{"modelMatch": ".*", "config": config}], "modelApiRules": [],
            "providerSiteRules": [], "templateModelRules": [], "builtinProviderModelRules": []
        });
        let resolution = ProviderConfigResolver::new()
            .resolve(&ProviderConfigResolverInput {
                personal_providers: parse_personal_provider_config_map(&personal).unwrap(),
                zcode_builtin_model_rules: parse_zcode_builtin_model_config_rules(&rules).unwrap(),
                ..ProviderConfigResolverInput::default()
            })
            .unwrap();
        ChatRuntimeExtras {
            provider_id: Some("local".to_string()),
            providers: resolution.registry_providers,
            ..ChatRuntimeExtras::default()
        }
    }

    /// Every row of lanes/t23/builtin_rules_probe.out: the input format is the original's, for the
    /// session's own model and for another model of the endpoint; nothing else of the session's
    /// model differs from what a model without a rule gets.
    #[test]
    fn a_model_takes_what_the_built_in_rules_say() {
        let record = include_str!("../../../lanes/t23/builtin_rules_probe.out");
        let plain = ChatRuntimeExtras::default();
        let [_, rest_of_any] = registered(&input("some-model"), &plain, "some-model");
        let mut count = 0;
        let mut different = Vec::new();
        for line in record.lines() {
            let row: Value = serde_json::from_str(line).unwrap();
            let id = row["id"].as_str().unwrap();
            let expected = &row["config"]["properties"]["inputFormat"];
            let mut extras = if row["own"].is_null() {
                ChatRuntimeExtras::default()
            } else {
                configured(id, &row["config"])
            };
            let [own, rest] = registered(&input(id), &extras, id);
            extras.models.push(id.to_string());
            let [other, _] = registered(&input("session-model"), &extras, id);
            count += 1;
            for (what, holds) in [
                ("own", own == *expected),
                ("other", other == *expected),
                ("rest", rest == rest_of_any),
            ] {
                if !holds {
                    different.push(format!("{} {id}: {what}", row["kind"].as_str().unwrap()));
                }
            }
        }
        assert_eq!((count, different), (68, Vec::new()));
    }
}
