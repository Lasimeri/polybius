//! STAND-IN, not a port: to be replaced by create_app.rs
//! (crates/zc-bootstrap/src/app/create_app.rs; ruling R-T23-2, lanes/t23/STATUS.md). This file
//! ends as the port of `apps/zcode-cli/packages/cli/src/bootstrap-loader.ts` (8 lines: the CLI's
//! access to the bootstrap module, a lazy `import("@zcode/bootstrap")`) and nothing more.
//!
//! In Rust the bootstrap crate is linked, so there is nothing to load lazily. This file holds
//! instead the part of the bootstrap module the headless prompt path calls and that the
//! bootstrap crate does not offer yet: [`create_zcode_app`], the assembly `createZCodeApp`
//! (bootstrap/src/app/create-app.ts) performs for a CLI prompt, built from the ported pieces
//! (configuration, `resolve_app_runtime_config`, the model adapter behind the provider model
//! runtime, `assemble_agent_runtime_deps`, the input facade, the SQLite session store and the
//! resume boundary).
//!
//! DEVIATION (to move into crates/zc-bootstrap/src/app/create_app.rs, which is another lane's
//! file; lanes/t23/REQUESTS.md): the app object here covers what `prompt-command.ts` uses
//! (`runtime`, `sessionId`, `traceId`, `submitPrompt`, `close`). Not assembled, each the
//! runtime's default as on the chat screen's runtime path: plugins and plugin hooks, MCP
//! servers, bundled skills, workspace hook trust admission, subagent profiles, the workflow
//! bridges, the session mailbox, logging to file.
//!
//! The 21 functions of [`ZCodeApp`] beside `close` carry the names and answers of the trait
//! `ZCodeApp` of zc-bootstrap (app/types.rs), so that the switch to the app object is the change of
//! one import and one call; the stand-in does not implement that trait.

use std::sync::Arc;

use zc_adapters::config::config_factory::{ConfigFactoryOptions, create_config};
use zc_adapters::config::file_config_adapter::resolve_path;
use zc_adapters::exec::NodeExecutionAdapterOptions;
use zc_adapters::exec::bash_shell_provider::{
    EffectiveBashShellResolveOptions, resolve_effective_bash_shell_selection,
};
use zc_adapters::exec::node_execution_adapter::create_node_execution_adapter;
use zc_adapters::fs::index::{NodeFileSystemAdapter, NodeFileSystemAdapterOptions};
use zc_adapters::http::index::{
    NodeHttpClientAdapterOptions, create_node_web_fetch_http_client_adapter,
};
use zc_adapters::image::index::create_jimp_image_processor_adapter;
use zc_adapters::pdf::index::{
    PopplerPdfDocumentAdapterOptions, create_poppler_pdf_document_adapter,
};
use zc_adapters::storage::index::{NodeToolArtifactStoreOptions, create_node_tool_artifact_store};
use zc_bootstrap::app::create_app::{CreateAgentRuntimeInput, assemble_agent_runtime_deps};
use zc_bootstrap::app::input_facade::{CreateInputFacadeDeps, InputFacade, create_input_facade};
use zc_bootstrap::app::paths::get_cli_storage_root;
use zc_bootstrap::app::process_provider_registry_runtime::ProcessProviderRegistryRuntime;
use zc_bootstrap::app::provider_registry_model_runtime::{
    ApiProviderModelRuntime, ApiProviderModelRuntimeOptions,
};
use zc_bootstrap::app::runtime_config::{ResolveAppRuntimeConfigInput, resolve_app_runtime_config};
use zc_bootstrap::app::session_facade::{
    CreateSessionFacadeDeps, SessionFacade, SetModeResult, SetTargetOptions, create_session_facade,
};
use zc_bootstrap::app::session_store::{open_startup_session_store, read_session_model_selection};
use zc_bootstrap::app::types::{
    ModelSelectionMode, PrepareUserExecutionBoundary, PromptInput, SetLocaleResult,
    SubmitPromptOptions, WorkflowCommandOutcome, ZCodeAppOptions, ZCodeAppRuntimeConfigInput,
};
use zc_bootstrap::app::workflow_facade::{CreateWorkflowFacadeDeps, create_workflow_facade};
use zc_bootstrap::app::workflow_methods::{WorkflowFacade, WorkflowOptions, WorkflowStartInput};
use zc_bootstrap::builtin_prompt_command::{
    ResolveZCodeBuiltinPromptCommandOptions, resolve_zcode_builtin_prompt_command,
};
use zc_bootstrap::custom_command_prompt::resolve_zcode_custom_command_prompt;
use zc_bootstrap::custom_commands::ListZCodeCustomCommandsOptions;
use zc_bootstrap::model_config::{
    RuntimeExecutionConfigOptions, create_runtime_ai_sdk_model_execution_config,
};
use zc_bootstrap::model_factory::{CreateModelAdapterOptions, create_model_adapter};
use zc_bootstrap::plugins::ZCodePluginsHost;
use zc_bootstrap::runtime_platform_headers::RuntimePlatformFacts;
use zc_bootstrap::startup_logging::{StartupTimer, startup_now};
use zc_contracts::config::index::{SupportedLocale, UiLocale, UiThemePreference};
use zc_contracts::interfaces::input_history_port::{InputHistoryEntry, InputHistoryKind};
use zc_contracts::interfaces::permission_port::PermissionBrokerPort;
use zc_contracts::interfaces::session_port::CollaborationMode;
use zc_contracts::interfaces::session_store_port::SessionStorePort;
use zc_contracts::interfaces::shared::{SessionId, create_session_id};
use zc_contracts::interfaces::tool_artifact_store_port::ToolArtifactStorePort;
use zc_contracts::logging::logger::{LogContext, Logger};
use zc_contracts::tools::target::{GoalStatus, SessionGoal};
use zc_contracts::tracing::tracer::{CreateRootTraceContextOptions, create_root_trace_context};
use zc_core::permission::service::{PermissionConfig, PermissionService};
use zc_core::runtime::agent_runtime::AgentRuntime;
use zc_core::runtime::internal_methods::{AgentRuntimeCoreMethods, ShellSelectionArg};
use zc_core::runtime::types::{ModelStreamingMode, ResumeSessionOptions, RuntimeError, TurnResult};
use zc_shared::runtime_env::EnvRecord;

/// A logger that keeps nothing (the original logs to its log file; not ported here).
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

/// What [`create_zcode_app`] takes (the fields of `ZCodeAppOptions` the CLI sets).
pub struct CreateZCodeAppInput<'a> {
    /// `env`.
    pub env: &'a EnvRecord,
    /// The home directory (`os.homedir()`).
    pub home: &'a str,
    /// `permissionBroker`.
    pub permission_broker: Arc<dyn PermissionBrokerPort>,
    /// What the custom commands of plugins take from this run.
    pub plugins_host: ZCodePluginsHost,
    /// The process provider registry (`providerRegistry`, `configuredDefaultModelSelection`).
    pub provider_registry: &'a ProcessProviderRegistryRuntime,
    /// `resume`.
    pub resume: bool,
    /// `runtimeConfig`.
    pub runtime_config: ZCodeAppRuntimeConfigInput,
    /// `sessionId`.
    pub session_id: Option<String>,
    /// `version`.
    pub version: String,
}

/// The app object the headless path uses.
pub struct ZCodeApp {
    /// `runtime`.
    runtime: Arc<AgentRuntime>,
    /// `sessionId`.
    session_id: String,
    /// `traceId`.
    trace_id: String,
    facade: Arc<InputFacade>,
    session: Arc<SessionFacade>,
    workflows: WorkflowFacade,
    model_runtime: ApiProviderModelRuntime,
}

impl ZCodeApp {
    /// `sessionId`.
    pub fn session_id(&self) -> &SessionId {
        &self.session_id
    }

    /// `traceId`.
    pub fn trace_id(&self) -> &str {
        &self.trace_id
    }

    /// `runtime`.
    pub fn runtime(&self) -> &Arc<AgentRuntime> {
        &self.runtime
    }

    /// `submitPrompt(prompt, options?)`.
    pub fn submit_prompt(
        &self,
        prompt: &PromptInput,
        options: Option<SubmitPromptOptions>,
    ) -> Result<TurnResult, RuntimeError> {
        self.facade.submit_prompt(prompt, options)
    }

    /// `recordInputHistory(input, kind?)`.
    pub fn record_input_history(
        &self,
        input: &PromptInput,
        kind: Option<InputHistoryKind>,
    ) -> Option<InputHistoryEntry> {
        self.facade.record_input_history(input, kind)
    }

    /// `continueActiveTarget(options?)`.
    pub fn continue_active_target(
        &self,
        options: Option<SubmitPromptOptions>,
    ) -> Result<Option<TurnResult>, RuntimeError> {
        self.facade.continue_active_target(options)
    }

    /// `getMode()`.
    pub fn get_mode(&self) -> CollaborationMode {
        self.session.get_mode()
    }

    /// `getModel()`.
    pub fn get_model(&self) -> String {
        self.session.get_model()
    }

    /// `getLocale()`.
    pub fn get_locale(&self) -> SupportedLocale {
        self.session.get_locale()
    }

    /// `getTheme()`.
    pub fn get_theme(&self) -> UiThemePreference {
        self.session.get_theme()
    }

    /// `getThoughtLevel()`.
    pub fn get_thought_level(&self) -> Option<String> {
        self.session.get_thought_level()
    }

    /// `readTarget()`.
    pub fn read_target(&self) -> Result<Option<SessionGoal>, RuntimeError> {
        self.session.read_target()
    }

    /// `setTarget(input)`.
    pub fn set_target(&self, input: SetTargetOptions) -> Result<SessionGoal, RuntimeError> {
        self.session.set_target(input)
    }

    /// `updateTargetStatus(status)`.
    pub fn update_target_status(
        &self,
        status: GoalStatus,
    ) -> Result<Option<SessionGoal>, RuntimeError> {
        self.session.update_target_status(status)
    }

    /// `clearTarget()`.
    pub fn clear_target(&self) -> Result<bool, RuntimeError> {
        self.session.clear_target()
    }

    /// `setMode(mode)`.
    pub fn set_mode(&self, mode: CollaborationMode) -> Result<SetModeResult, RuntimeError> {
        self.session.set_mode(mode)
    }

    /// `setLocale(locale)`.
    pub fn set_locale(&self, locale: UiLocale) -> Result<SetLocaleResult, RuntimeError> {
        self.session.set_locale(locale)
    }

    /// `expertWorkflowStatus(options?)`.
    pub fn expert_workflow_status(&self, options: &WorkflowOptions) -> WorkflowCommandOutcome {
        self.workflows.expert_workflow_status(options)
    }

    /// `resumeExpertWorkflow(options?)`.
    pub fn resume_expert_workflow(&self, options: &WorkflowOptions) -> WorkflowCommandOutcome {
        self.workflows.resume_expert_workflow(options)
    }

    /// `stopExpertWorkflow(options?)`.
    pub fn stop_expert_workflow(&self, options: &WorkflowOptions) -> WorkflowCommandOutcome {
        self.workflows.stop_expert_workflow(options)
    }

    /// `runExpertWorkflow(input, options?)`.
    pub fn run_expert_workflow(
        &self,
        input: &WorkflowStartInput,
        options: &WorkflowOptions,
    ) -> WorkflowCommandOutcome {
        self.workflows.run_expert_workflow(input, options)
    }

    /// `close()`: closes the session with its store and disposes the model runtime (the runtime
    /// itself is released with its last reference).
    pub fn close(&self) {
        self.session.close();
        self.model_runtime.dispose();
    }
}

/// `createZCodeApp(options)` for the headless prompt path (see the module text).
pub fn create_zcode_app(input: CreateZCodeAppInput<'_>) -> Result<ZCodeApp, String> {
    let working_directory = input
        .runtime_config
        .working_directory
        .clone()
        .ok_or_else(|| "runtimeConfig.workingDirectory is required".to_string())?;
    let session_id = input
        .session_id
        .clone()
        .unwrap_or_else(|| create_session_id(None));
    let trace_context = create_root_trace_context(CreateRootTraceContextOptions {
        session_id: Some(session_id.clone()),
        ..CreateRootTraceContextOptions::default()
    });
    let env_pairs: Vec<(String, String)> = input
        .env
        .iter()
        .map(|(name, value)| (name.clone(), value.clone()))
        .collect();
    let config_result = Arc::new(create_config(&ConfigFactoryOptions {
        skip_user_config: false,
        working_directory: Some(working_directory.clone()),
        env: env_pairs,
        home: input.home.to_string(),
        ..ConfigFactoryOptions::default()
    }));
    let startup_timer = Arc::new(StartupTimer::new(
        Arc::new(QuietLogger),
        LogContext::default(),
        Arc::new(startup_now),
        None,
    ));
    let session_store = Arc::new(open_startup_session_store(
        &config_result,
        input.home,
        &startup_timer,
    )?);
    let store_port: Arc<dyn SessionStorePort> = session_store.clone();
    let registry = input.provider_registry.runtime.registry_service.clone();
    let options = ZCodeAppOptions {
        model_selection_mode: Some(ModelSelectionMode::CliDefault),
        session_id: Some(session_id.clone()),
        resume: Some(input.resume),
        version: Some(input.version.clone()),
        trace_context: Some(trace_context.clone()),
        runtime_config: Some(input.runtime_config.clone()),
        session_store: Some(store_port.clone()),
        configured_default_model_selection: input
            .provider_registry
            .configured_default_model_selection
            .clone(),
        permission_broker: Some(input.permission_broker.clone()),
        skip_user_config: Some(false),
        ..ZCodeAppOptions::new(registry, input.env.clone())
    };
    let storage_root = resolve_path(&config_result.config.storage.dir, input.home);
    let cli_storage_root = get_cli_storage_root(&storage_root);
    let resolved = resolve_app_runtime_config(ResolveAppRuntimeConfigInput {
        cli_storage_root: cli_storage_root.clone(),
        config_result: &config_result,
        options: &options,
        persisted_mode: None,
        built_in_mcp_servers: None,
        built_in_subagent_model_selection_overrides: None,
        plugin_hooks: None,
        plugin_mcp_servers: None,
        plugin_runtime_features: None,
        subagent_output_root_dir: format!("{cli_storage_root}/agents"),
        subagent_profiles: None,
        storage_root: Some(storage_root.clone()),
        working_directory: working_directory.clone(),
        workspace_identity: None,
    })
    .map_err(|error| error.to_string())?;
    let mut runtime_config = resolved.runtime_config;
    runtime_config.model_streaming = Some(ModelStreamingMode::On);
    // `customCommandPromptResolver` (original lines 807 to 826): the built-in prompt commands, then
    // the custom ones.
    let plugins_host = input.plugins_host;
    let custom_commands = ListZCodeCustomCommandsOptions {
        env: Some(input.env.clone()),
        logger: Some(Arc::new(QuietLogger)),
        working_directory: Some(working_directory.clone()),
        ..ListZCodeCustomCommandsOptions::default()
    };
    let prompt_commands = ResolveZCodeBuiltinPromptCommandOptions {
        dynamic_workflow_enabled: runtime_config.dynamic_workflow_enabled,
        working_directory: working_directory.clone(),
    };
    let execution_config = create_runtime_ai_sdk_model_execution_config(
        input.env,
        &RuntimeExecutionConfigOptions {
            app_version: Some(input.version.clone()),
            endpoint_routing_port: None,
            network: None,
            source_title: None,
            argv: Vec::new(),
            platform: RuntimePlatformFacts::current(),
            // `Intl.DateTimeFormat().resolvedOptions()`: see locale.rs for the language.
            locale: Some(crate::locale::INTL_LOCALE.to_string()),
            time_zone: Some(zc_libs::tz::Tz::local().name().to_string()),
        },
    )
    .map_err(|error| error.to_string())?;
    let adapter = create_model_adapter(CreateModelAdapterOptions {
        env: Some(input.env.clone()),
        logger: None,
        model_io_dir: None,
        model_io_full_retention_enabled: None,
        stream_idle_timeout_ms: Some(config_result.config.model_stream.idle_timeout_ms as f64),
        status_sink: None,
        execution_config,
    });
    let model_runtime = ApiProviderModelRuntime::new(ApiProviderModelRuntimeOptions {
        registry: options.provider_registry.clone(),
        model_adapter: Arc::new(adapter),
    });
    model_runtime.start();
    let execution_port = create_node_execution_adapter(NodeExecutionAdapterOptions {
        output_root_dir: Some(format!("{storage_root}/cli/exec")),
        process_env: Some(input.env.clone()),
        ..NodeExecutionAdapterOptions::default()
    });
    let artifact_store: Arc<dyn ToolArtifactStorePort> = Arc::new(create_node_tool_artifact_store(
        &NodeToolArtifactStoreOptions {
            image_cache_root_dir: format!("{storage_root}/cli/image-cache"),
            pdf_cache_root_dir: Some(format!("{storage_root}/cli/pdf-cache")),
            root_dir: format!("{storage_root}/cli/artifacts"),
            video_cache_root_dir: format!("{storage_root}/cli/video-cache"),
        },
    ));
    let permission = &config_result.config.permission;
    let permission_service = Arc::new(PermissionService::new(PermissionConfig {
        allowed_tools: permission.allowed_tools.iter().cloned().collect(),
        disallowed_tools: permission.disallowed_tools.iter().cloned().collect(),
        auto_approve_high_risk: permission.auto_approve_high_risk,
        allow_medium_risk_in_auto_mode: permission.allow_medium_risk_in_auto,
    }));
    let resume_store = store_port.clone();
    let resume_registry = options.provider_registry.clone();
    let runtime_input = CreateAgentRuntimeInput {
        session_id: session_id.clone(),
        runtime_config,
        options,
        config_result,
        session_store: Some(store_port),
        session_mailbox_port: None,
        logger: None,
        execution_port: Some(execution_port.clone()),
        workspace_hook_admission: None,
        workspace_hook_snapshot: None,
        file_system_port: Some(Arc::new(NodeFileSystemAdapter::new(
            NodeFileSystemAdapterOptions::default(),
        ))),
        http_client_port: Some(create_node_web_fetch_http_client_adapter(
            NodeHttpClientAdapterOptions {
                env: Some(input.env.clone()),
                ..NodeHttpClientAdapterOptions::default()
            },
        )),
        image_processor_port: Some(Arc::new(create_jimp_image_processor_adapter())),
        pdf_document_port: Some(Arc::new(create_poppler_pdf_document_adapter(
            PopplerPdfDocumentAdapterOptions {
                execution_port,
                temp_root: None,
            },
        ))),
        artifact_store: Some(artifact_store.clone()),
        mcp_port: None,
        model_factory: model_runtime.model_factory(),
        model_io_dir: None,
        permission_service: Some(permission_service),
        app_version: Some(input.version.clone()),
        trace_context: trace_context.clone(),
        home_directory: Some(input.home.to_string()),
        extra_resolved_skill_roots: Vec::new(),
        disabled_skill_paths: Vec::new(),
        workflow_port: None,
    };
    let deps = assemble_agent_runtime_deps(&runtime_input);
    let runtime = AgentRuntime::new(
        runtime_input.session_id.clone(),
        runtime_input.runtime_config.clone(),
        deps,
    )
    .map_err(|error| error.to_string())?;
    // create-app.ts `prepareUserExecutionBoundary` -> `prepareResume`: a resumed session's
    // conversation is read from the store once, before the first user execution.
    let resume_pending = Arc::new(std::sync::atomic::AtomicBool::new(input.resume));
    let resume_runtime = Arc::downgrade(&runtime);
    let boundary_trace = trace_context.clone();
    let mode_override = input.runtime_config.mode;
    let resume_session_id = session_id.clone();
    let shell_env = input.env.clone();
    let prepare: PrepareUserExecutionBoundary = Arc::new(move |options| {
        let Some(runtime) = resume_runtime.upgrade() else {
            return Ok(());
        };
        // `initializeSessionShellEnvironment`: the Bash shell is settled once, before the resume
        // and the context, so that the shell the model is told is the one Bash runs.
        let env = shell_env.clone();
        runtime.initialize_session_shell_environment_if_needed(ShellSelectionArg::Lazy(
            Box::new(move || {
                resolve_effective_bash_shell_selection(&EffectiveBashShellResolveOptions {
                    env: &env,
                    platform: &RuntimePlatformFacts::current().platform,
                    exists: None,
                    override_: None,
                })
                .selection
            }),
        ))?;
        if !resume_pending.load(std::sync::atomic::Ordering::SeqCst) {
            return Ok(());
        }
        let trace = options
            .and_then(|options| options.trace_context.clone())
            .unwrap_or_else(|| boundary_trace.clone());
        // `restorePersistedModelSelection`: a resumed runtime starts without a model; the
        // session's own last choice is bound when the registry still knows it. A choice that
        // cannot be read counts as none.
        let selection = read_session_model_selection(resume_store.as_ref(), &resume_session_id)
            .unwrap_or_default()
            .filter(|selection| resume_registry.validate_selection(selection).is_ok());
        runtime.set_session_model_selection(selection);
        runtime.resume_from_store(Some(ResumeSessionOptions {
            abort_signal: options.and_then(|options| options.abort_signal.clone()),
            mode_override,
            trace_context: Some(trace.clone()),
            ..ResumeSessionOptions::default()
        }))?;
        runtime.activate_paused_target_after_resume(&trace)?;
        resume_pending.store(false, std::sync::atomic::Ordering::SeqCst);
        Ok(())
    });
    let owned_store = session_store.clone();
    let session = create_session_facade(CreateSessionFacadeDeps {
        cli_default_selection: None,
        close_dynamic_workflow_runs: None,
        close_script_workflows: None,
        close_node_repl_browser_broker: None,
        close_session_store: Some(Arc::new(move || {
            owned_store.close().map_err(|error| error.to_string())
        })),
        config_result: runtime_input.config_result.clone(),
        configured_mcp_servers: resolved.configured_mcp_servers,
        configured_default_model_selection: runtime_input
            .options
            .configured_default_model_selection
            .clone(),
        execution_port: None,
        home: input.home.to_string(),
        local_setting_store: None,
        logger: Arc::new(QuietLogger),
        mcp_port: None,
        owns_execution_port: false,
        owns_mcp_port: false,
        prepare_user_execution_boundary: prepare.clone(),
        prepare_resume: prepare.clone(),
        project_id: AgentRuntimeCoreMethods::get_project_id(&*runtime),
        provider_registry: runtime_input.options.provider_registry.clone(),
        resolve_ui_locale: Arc::new(|locale| {
            let name = serde_json::to_value(locale).unwrap_or_default();
            zc_i18n::locale::resolve_locale(name.as_str(), Some(crate::locale::INTL_LOCALE))
        }),
        runtime: runtime.clone(),
        session_id: session_id.clone(),
        session_store: session_store.clone(),
        trace_context: trace_context.clone(),
        untrusted_project_mcp_servers: resolved.untrusted_project_mcp_servers,
        working_directory: working_directory.clone(),
    });
    let workflows = create_workflow_facade(CreateWorkflowFacadeDeps {
        cli_storage_root: cli_storage_root.clone(),
        on_workflow_event: None,
        parent: runtime_input,
        prepare_user_execution_boundary: prepare.clone(),
        runtime: runtime.clone(),
        storage_root,
        working_directory,
    });
    let facade = create_input_facade(CreateInputFacadeDeps {
        cli_default_selection: None,
        artifact_store: Some(artifact_store),
        custom_command_prompt_resolver: Some(Arc::new(move |text, _| {
            if let Some(prompt) = resolve_zcode_builtin_prompt_command(text, &prompt_commands) {
                return Ok(Some(prompt));
            }
            Ok(resolve_zcode_custom_command_prompt(
                text,
                &custom_commands,
                &plugins_host,
            )?)
        })),
        input_history_store: None,
        logger: Arc::new(QuietLogger),
        prepare_user_execution_boundary: prepare,
        runtime: runtime.clone(),
        session_id: session_id.clone(),
        trace_context: trace_context.clone(),
    });
    Ok(ZCodeApp {
        runtime,
        session_id,
        trace_id: trace_context.trace_id,
        facade: Arc::new(facade),
        session: Arc::new(session),
        workflows,
        model_runtime,
    })
}
