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
use zc_bootstrap::app::create_app::{CreateAgentRuntimeInput, create_agent_runtime};
use zc_bootstrap::app::input_facade::{CreateInputFacadeDeps, InputFacade, create_input_facade};
use zc_bootstrap::app::provider_registry_model_runtime::{
    ApiProviderModelRuntime, ApiProviderModelRuntimeOptions,
};
use zc_bootstrap::app::runtime_config::{ResolveAppRuntimeConfigInput, resolve_app_runtime_config};
use zc_bootstrap::app::types::{PromptInput, SubmitPromptOptions, ZCodeAppOptions};
use zc_bootstrap::model_config::{
    RuntimeExecutionConfigOptions, create_runtime_ai_sdk_model_execution_config,
};
use zc_bootstrap::model_factory::{CreateModelAdapterOptions, create_model_adapter};
use zc_bootstrap::runtime_platform_headers::RuntimePlatformFacts;
use zc_contracts::events::session_events::SessionEvent;
use zc_contracts::interfaces::execution_port::ExecutionPort;
use zc_contracts::interfaces::file_system_port::FileSystemPort;
use zc_contracts::interfaces::http_client_port::HttpClientPort;
use zc_contracts::interfaces::permission_port::PermissionBrokerPort;
use zc_contracts::logging::logger::{LogContext, Logger};
use zc_contracts::model::model::ModelSelection;
use zc_contracts::tracing::tracer::TraceContext;
use zc_core::runtime::agent_runtime::AgentRuntime;
use zc_core::runtime::types::ModelStreamingMode;
use zc_provider::config::schema::{
    parse_personal_model_config_rules, parse_personal_provider_config_map,
    parse_provider_config_map, parse_zcode_builtin_model_config_rules,
};
use zc_provider::registry::ProviderRegistry;
use zc_provider::resolver::{ProviderConfigResolver, ProviderConfigResolverInput};
use zc_rt::{CancelReason, CancelToken, Sender};
use zc_shared::runtime_env::EnvRecord;

use crate::chat_client::{NetEvent, TurnEnd};
use crate::chat_runtime_broker::ScreenBroker;

/// The environment variable that turns the runtime path on (`1`).
pub const RUNTIME_ENV: &str = "POLYBIUS_RUNTIME";

/// The provider id the screen's endpoint is registered under.
pub const RUNTIME_PROVIDER_ID: &str = "personal:polybius";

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
}

/// The runtime of one chat session and its turn driver.
pub struct ChatRuntime {
    session_id: String,
    runtime: Arc<AgentRuntime>,
    facade: Arc<InputFacade>,
    model_runtime: ApiProviderModelRuntime,
    broker: Arc<ScreenBroker>,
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
fn screen_registry(input: &ChatRuntimeInput) -> Result<Arc<ProviderRegistry>, String> {
    let model_rules = json!({
        "modelRules": [{
            "modelMatch": ".*",
            "config": {
                "enabled": true,
                "properties": {
                    "requiresMfjsToolSchema": false, "contextWindow": 128000,
                    "inputFormat": {
                        "supportsText": true, "supportsImage": false, "supportsVideo": false,
                        "supportsAudio": false, "supportsPdf": false
                    },
                    "outputFormat": {"supportsText": true},
                    "supportsToolCall": true, "supportsJsonSchemaOutput": false,
                    "supportsNativeWebSearch": false, "supportsMidConversationSystem": true
                },
                "optionSpecs": {
                    "reasoningLevel": {"values": ["default"], "map": "{}"},
                    "maxOutputTokens": {"max": 32768, "map": "{}"}
                }
            }
        }],
        "modelApiRules": [], "providerSiteRules": [], "templateModelRules": [],
        "builtinProviderModelRules": []
    });
    let personal = json!({"providerRules": [{
        "providerId": RUNTIME_PROVIDER_ID, "providerName": "polybius",
        "config": {
            "group": "standard-personal",
            "access": {
                "type": "api-key",
                "apiKey": input.api_key.clone().unwrap_or_else(|| "none".to_string())
            },
            "api": {"type": "openai-chat-completions", "baseUrl": input.base_url},
            "personalModelIds": [input.model]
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
                &json!({"providerModelRules": [], "manualProviderModelRules": []}),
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
    Ok(Arc::new(
        ProviderRegistry::new(resolution.registry_providers).map_err(|e| text(&e))?,
    ))
}

/// The app options of the screen's runtime (`ZCodeAppOptions`): the registry and the
/// permission broker; everything else is the original's default.
fn app_options(
    input: &ChatRuntimeInput,
    registry: Arc<ProviderRegistry>,
    broker: Option<Arc<dyn PermissionBrokerPort>>,
    env: &EnvRecord,
) -> ZCodeAppOptions {
    let selection: Option<ModelSelection> =
        serde_json::from_value(json!({"providerId": RUNTIME_PROVIDER_ID, "modelId": input.model}))
            .ok();
    ZCodeAppOptions {
        model_selection_mode: None,
        additional_directories: None,
        session_id: None,
        resume: None,
        version: None,
        trace_context: None,
        runtime_config: None,
        source_title: None,
        event_store: None,
        session_store: None,
        session_mailbox_port: None,
        input_history_store: None,
        provider_registry: registry,
        resolve_effective_model_selection: None,
        configured_default_model_selection: selection,
        model_io_full_retention_enabled: None,
        provider_endpoint_routing_port: None,
        provider_runtime_headers_port: None,
        official_plugin_roots: None,
        plugin_storage_root: None,
        execution_port: None,
        browser_control_port: None,
        file_system_port: None,
        http_client_port: None,
        image_processor_port: None,
        pdf_document_port: None,
        artifact_store: None,
        context_source_port: None,
        include_visualize: None,
        skill_port: None,
        mcp_port: None,
        permission_broker: broker,
        event_sink: None,
        env: env.clone(),
        platform: None,
        project_config_path: None,
        skip_user_config: Some(true),
        user_config_path: None,
        ui_detected_locale: None,
        automation_port: None,
        topic_resource_port: None,
        workspace_hook_trust_enabled: None,
    }
}

fn trace(trace_id: &str) -> Result<TraceContext, String> {
    serde_json::from_value(json!({"traceId": trace_id})).map_err(|error| error.to_string())
}

/// Builds the runtime and the input facade of one chat session. Nothing contacts the endpoint
/// here; the first request is the first turn's.
pub fn build_chat_runtime(input: &ChatRuntimeInput) -> Result<ChatRuntime, String> {
    let registry = screen_registry(input)?;
    let broker = ScreenBroker::new();
    let port: Arc<dyn PermissionBrokerPort> = broker.clone();
    let options = app_options(input, registry.clone(), Some(port), &input.env);
    let config_result = Arc::new(create_config(&ConfigFactoryOptions {
        skip_user_config: true,
        working_directory: Some(input.working_directory.clone()),
        home: input.home.clone(),
        ..ConfigFactoryOptions::default()
    }));
    let resolved = resolve_app_runtime_config(ResolveAppRuntimeConfigInput {
        cli_storage_root: input.storage_root.clone(),
        config_result: &config_result,
        options: &options,
        persisted_mode: None,
        built_in_mcp_servers: None,
        built_in_subagent_model_selection_overrides: None,
        plugin_hooks: None,
        plugin_mcp_servers: None,
        plugin_runtime_features: None,
        subagent_output_root_dir: format!("{}/subagents", input.storage_root),
        subagent_profiles: None,
        storage_root: None,
        working_directory: input.working_directory.clone(),
        workspace_identity: None,
    })
    .map_err(|error| format!("runtime configuration: {error}"))?;
    let mut resolved = resolved;
    // tui-prompt-handler.ts `runtimeConfig.modelStreaming: "on"` (its `titleGeneration` is not
    // passed: the screen names its sessions itself).
    resolved.runtime_config.model_streaming = Some(ModelStreamingMode::On);
    if resolved.runtime_config.model_selection.is_none() {
        return Err(format!(
            "runtime configuration: the registry does not select {RUNTIME_PROVIDER_ID}/{}",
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
        registry,
        model_adapter: Arc::new(adapter),
    });
    model_runtime.start();
    let trace_context = trace("trace_polybius")?;
    let runtime = create_agent_runtime(&CreateAgentRuntimeInput {
        session_id: input.session_id.clone(),
        runtime_config: resolved.runtime_config,
        options,
        config_result,
        session_store: None,
        session_mailbox_port: None,
        logger: None,
        execution_port: input.execution_port.clone(),
        workspace_hook_admission: None,
        workspace_hook_snapshot: None,
        file_system_port: input.file_system_port.clone(),
        http_client_port: input.http_client_port.clone(),
        image_processor_port: None,
        pdf_document_port: None,
        artifact_store: None,
        mcp_port: None,
        model_factory: model_runtime.model_factory(),
        model_io_dir: None,
        permission_service: None,
        app_version: Some(env!("CARGO_PKG_VERSION").to_string()),
        trace_context: trace_context.clone(),
        home_directory: Some(input.home.clone()),
        extra_resolved_skill_roots: Vec::new(),
        disabled_skill_paths: Vec::new(),
    })
    .map_err(|error| format!("runtime: {error}"))?;
    let facade = create_input_facade(CreateInputFacadeDeps {
        cli_default_selection: None,
        artifact_store: None,
        custom_command_prompt_resolver: None,
        input_history_store: None,
        logger: Arc::new(QuietLogger),
        prepare_user_execution_boundary: Arc::new(|_options| Ok(())),
        runtime: runtime.clone(),
        session_id: input.session_id.clone(),
        trace_context,
    });
    Ok(ChatRuntime {
        session_id: input.session_id.clone(),
        runtime,
        facade: Arc::new(facade),
        model_runtime,
        broker,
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

    /// The runtime itself.
    pub fn runtime(&self) -> &Arc<AgentRuntime> {
        &self.runtime
    }

    /// Runs `text` as turn `turn` on a named thread: every session event goes to `tx` as
    /// `NetEvent::Session`, the last event is `NetEvent::Ended`. `cancel` is the turn's Escape.
    pub fn spawn_prompt(&self, turn: u64, text: &str, cancel: CancelToken, tx: Sender<NetEvent>) {
        let facade = self.facade.clone();
        let broker = self.broker.clone();
        broker.activate(tx.clone(), turn, cancel.clone());
        let prompt = PromptInput::Text(text.to_string());
        let name = format!("polybius-runtime-turn-{turn}");
        drop(zc_rt::registry::spawn(&name, move || {
            let started = std::time::Instant::now();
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
            let end = turn_end(result, &cancel);
            let millis = u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX);
            let _ = tx.send(NetEvent::Ended { turn, millis, end });
        }));
    }

    /// Stops the provider model runtime (the screen leaves or the session is replaced).
    pub fn dispose(&self) {
        self.model_runtime.dispose();
    }
}

/// The environment record of the process, for the model adapter (`process.env`).
pub fn process_env() -> EnvRecord {
    let mut env = EnvRecord::new();
    let all: BTreeMap<String, String> = std::env::vars().collect();
    for (key, value) in all {
        env.insert(key, value);
    }
    env
}

/// Cancels a runtime turn's token with the user's reason (Escape).
pub fn interrupt_turn(cancel: &CancelToken) {
    cancel.cancel(CancelReason::User);
}
