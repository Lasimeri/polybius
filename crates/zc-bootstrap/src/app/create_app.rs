//! Port of part of `apps/zcode-cli/packages/bootstrap/src/app/create-app.ts` (1,300 lines):
//! `decodePromptAttachmentDataUrl` (original lines 120 to 151), the opening of `createZCodeApp`
//! (lines 153 to 203, [`open_zcode_app`]), its storage roots (lines 208 to 213,
//! [`resolve_zcode_app_storage`]), its agents, plugins and bundled skills (lines 214 to 252,
//! [`load_zcode_app_plugins`]), its session store, the project's saved mode and the runtime
//! configuration (lines 253 to 278, [`open_zcode_app_session`]), the browser broker of node_repl
//! (lines 279 to 303, [`connect_zcode_app_browser_broker`]), the startup mark of the runtime
//! configuration and the plugins a conversation can refer to (lines 304 to 312,
//! [`complete_zcode_app_runtime_config`]), the construction of the agent runtime,
//! `new AgentRuntime(sessionId, runtimeConfig, {...})` (lines 740 to 793), with the model factory of
//! lines 561 to 570, and of the failure path (lines 1290 to 1298, [`fail_zcode_app_startup`]) what
//! the ported ranges need.
//!
//! `createZCodeApp` is ported in steps, one function for each range of its lines. A step hands on
//! a struct whose members carry the names of the original's locals, and keeps the order of every
//! statement that can be seen from outside.
//!
//! The deps the original assembles above line 740 are the input
//! [`CreateAgentRuntimeInput`]; [`assemble_agent_runtime_deps`] maps them onto
//! `AgentRuntimeDeps` field by field in the original's order, and [`create_agent_runtime`]
//! constructs the runtime.
//!
//! Dep fields left `None` (with the reason at the field):
//! - `modelRequestAdmission`, `workflowPort`, `dynamicWorkflowRunPort`,
//!   `dynamicWorkflowSnippetPort`, `modelCatalogPort`: their builders are skeletons
//!   (app/workflow_concurrency_governor.rs, app/script_workflow_runtime.rs,
//!   app/dynamic_workflow_run_service.rs, app/dynamic_workflow_snippet_service.rs,
//!   app/model_catalog_port.rs).
//! - `offPeakPort`: docs/PORTING.md section 7.
//!
//! Different from the TypeScript: a broker whose socket cannot be bound logs that before the range
//! ends, not on a later turn of the event loop, so its line stands before that of a failed start.
//!
//! Not ported yet (original line ranges of `createZCodeApp`): 313 to 559 (ports, hooks, the model
//! adapter), 571 to 739 (the workflow bridges), 794 to 1289 (startup completion and the app
//! object), 1291 (the disposal of the model runtime).

use std::collections::BTreeSet;
use std::error::Error;
use std::mem;
use std::sync::Arc;

use serde_json::{Map, json};
use zc_adapters::config::config_factory::{ConfigFactoryOptions, ConfigResult, create_config};
use zc_adapters::config::file_config_adapter::resolve_path;
use zc_adapters::context::index::{
    NodeContextSourceAdapterOptions, create_node_context_source_adapter, resolve,
};
use zc_adapters::logging::index::{NodeLoggerFactoryOptions, create_node_logger_factory};
use zc_adapters::skills::index::{NodeSkillAdapterOptions, create_node_skill_adapter};
use zc_adapters::skills::roots::SkillRootResolutionOptions;
use zc_contracts::events::in_memory_session_event_store::create_in_memory_session_event_store;
use zc_contracts::hooks::workspace_hook_trust::WorkspaceHookBundleSnapshot;
use zc_contracts::interfaces::execution_port::ExecutionPort;
use zc_contracts::interfaces::file_system_port::FileSystemPort;
use zc_contracts::interfaces::http_client_port::HttpClientPort;
use zc_contracts::interfaces::image_processor_port::ImageProcessorPort;
use zc_contracts::interfaces::mcp_port::{McpPort, McpServerConfig};
use zc_contracts::interfaces::pdf_document_port::PdfDocumentPort;
use zc_contracts::interfaces::session_mailbox_port::SessionMailboxPort;
use zc_contracts::interfaces::session_port::CollaborationMode;
use zc_contracts::interfaces::session_store_port::{LocalSettingStorePort, SessionStorePort};
use zc_contracts::interfaces::shared::{JsRecord, ProjectId, SessionId, create_session_id};
use zc_contracts::interfaces::tool_artifact_store_port::ToolArtifactStorePort;
use zc_contracts::logging::logger::{LogContext, Logger, LoggerFactory};
use zc_contracts::plugins::index::{PluginLoadOutcome, PluginReferenceCatalog};
use zc_contracts::skills::index::{SkillPort, SkillRoot};
use zc_contracts::tracing::tracer::{
    CreateRootTraceContextOptions, TraceContext, create_root_trace_context,
    trace_context_to_log_context,
};
use zc_core::hooks::workspace_hook_runtime_admission::WorkspaceHookRuntimeAdmissionPort;
use zc_core::permission::service::PermissionService;
use zc_core::plugin_reference::catalog::build_plugin_reference_catalog;
use zc_core::runtime::agent_runtime::AgentRuntime;
use zc_core::runtime::deps::join;
use zc_core::runtime::helpers::attachment_data_url::is_strict_base64_payload;
use zc_core::runtime::types::{
    AgentRuntimeConfig, AgentRuntimeDeps, RuntimeError, RuntimeFeatures, RuntimeModelFactory,
};
use zc_json::number::is_js_whitespace;
use zc_libs::codec::base64_decode_lenient;
use zc_rt::{CancelReason, CancelToken};
use zc_shared::official_platform_policy::{
    read_official_service_switches_from_env, set_official_service_switches,
};
use zc_shared::remote_workspace_identity::is_remote_workspace_identity;
use zc_shared::runtime_env::{EnvRecord, ZCodeRuntimeEnv, resolve_zcode_runtime_env};

use zc_shared::subagent_profile::AgentProfile;

use super::app_config_options::{create_config_cli_overrides, resolve_effective_config_result};
use super::built_in_node_repl::{
    BUILT_IN_NODE_REPL_SERVER_NAME, resolve_built_in_node_repl_mcp_servers,
};
use super::bundled_skills::{ResolveBundledSkillRootsOptions, resolve_bundled_skill_roots};
use super::node_repl_browser_broker::{
    CreateNodeReplBrowserBrokerInput, NodeReplBrowserBroker, create_node_repl_browser_broker,
    inject_node_repl_browser_broker,
};
use super::paths::{get_cli_storage_root, get_model_io_dir, project_id_from_directory};
use super::plugin_runtime_features::resolve_plugin_runtime_features;
use super::runtime_config::{
    ResolveAppRuntimeConfigInput, convert_mcp_servers, resolve_app_runtime_config,
    runtime_config_log_context,
};
use super::session_store::{
    as_local_setting_store, open_startup_session_store, read_project_permission_mode,
};
use super::startup_marks::{
    ResolveStartupPluginsInput, mark_configuration_loaded, resolve_startup_plugins,
    start_app_startup,
};
use super::types::{PromptAttachmentContent, ZCodeAppOptions};
use crate::plugins::ZCodePluginsHost;
use crate::startup_logging::{StartupClock, StartupTimer, StartupTimerLogOptions};
use crate::subagents::{
    LoadPluginAgentProfilesInput, LoadZCodeAgentProfilesInput, LoadZCodeAgentProfilesResult,
    load_plugin_agent_templates, load_zcode_agent_profiles, resolve_plugin_agent_profiles,
};

/// `decodePromptAttachmentDataUrl`: the bytes and the media type of a media attachment that is
/// stored as a base64 data URL. `fallback_mime` stands in for a header without a media type.
///
/// The original keeps this function private. It is public here only until the app object's
/// `readPromptAttachment` (original lines 1042 to 1059), its one caller, is ported.
pub fn decode_prompt_attachment_data_url(
    content: &str,
    fallback_mime: &str,
    max_bytes: i64,
) -> Result<PromptAttachmentContent, RuntimeError> {
    let comma_index = content.find(',');
    let has_scheme = content
        .get(.."data:".len())
        .is_some_and(|scheme| scheme.eq_ignore_ascii_case("data:"));
    let header = comma_index
        .filter(|_| has_scheme)
        .map(|comma_index| &content["data:".len()..comma_index]);
    let mut header_parts = header.into_iter().flat_map(|header| header.split(';'));
    let media_type = header_parts
        .next()
        .map(|part| part.trim_matches(is_js_whitespace))
        .filter(|media_type| !media_type.is_empty())
        .unwrap_or(fallback_mime);
    let media_type = media_type.split(';').next().unwrap_or_default();
    let media_type = media_type.to_lowercase();
    let payload = comma_index.map_or("", |comma_index| &content[comma_index + 1..]);
    let is_base64 = header_parts.next_back().is_some_and(|part| {
        part.trim_matches(is_js_whitespace)
            .eq_ignore_ascii_case("base64")
    });
    if !is_base64 || !is_strict_base64_payload(payload) {
        return Err(RuntimeError::new("fault.attachment.previewArtifactInvalid"));
    }
    if !media_type.starts_with("image/")
        && !media_type.starts_with("video/")
        && media_type != "application/pdf"
    {
        return Err(RuntimeError::new("fault.attachment.previewNotMedia"));
    }
    let bytes = base64_decode_lenient(payload);
    if i64::try_from(bytes.len()).unwrap_or(i64::MAX) > max_bytes {
        return Err(RuntimeError::new("fault.attachment.previewTooLarge"));
    }
    Ok(PromptAttachmentContent { bytes, media_type })
}

/// What the original asks its own process for while it opens the app.
pub struct ZCodeAppProcess<'a> {
    /// `process.env`: not `options.env`, which a host may hand in changed.
    pub env: &'a EnvRecord,
    /// The home directory.
    pub home: &'a str,
    /// The locale `Intl` answers.
    pub intl_locale: Option<&'a str>,
    /// `startupNow`.
    pub startup_clock: StartupClock,
}

/// The locals of `createZCodeApp` that its opening (original lines 153 to 203) hands on, by their
/// names there.
pub struct ZCodeAppOpening {
    /// `appVersion`.
    pub app_version: String,
    /// `sessionId`.
    pub session_id: SessionId,
    /// `traceContext`.
    pub trace_context: TraceContext,
    /// `workingDirectory`: absolute and normalized.
    pub working_directory: String,
    /// `configResult`, with a locale instead of `auto`.
    pub config_result: Arc<ConfigResult>,
    /// `loggerFactory`.
    pub logger_factory: Arc<dyn LoggerFactory>,
    /// `logger`, of the module `bootstrap`.
    pub logger: Arc<dyn Logger>,
    /// `startupTimer`.
    pub startup_timer: Arc<StartupTimer>,
    /// `modelLogger`, of the module `adapters.model`.
    pub model_logger: Arc<dyn Logger>,
}

/// The opening of `createZCodeApp`, original lines 153 to 203: the switches of the process, the
/// ids, the configuration, the loggers and the first two lines of the startup.
///
/// The error of a call without a provider registry (lines 157 to 159) has no counterpart: the
/// options cannot be made without one. Public only until `create_zcode_app` stands.
pub fn open_zcode_app(options: &ZCodeAppOptions, process: &ZCodeAppProcess<'_>) -> ZCodeAppOpening {
    // CLI and headless: the features of the official platform are off by default; the variables
    // ZCODIUM_ENABLE_OFFICIAL_* turn them on.
    set_official_service_switches(&json!(read_official_service_switches_from_env(process.env)));

    let startup_started_at = (process.startup_clock)();
    let app_version = options.version.clone().unwrap_or_else(|| "0.0.0".into());
    let session_id = options
        .session_id
        .clone()
        .unwrap_or_else(|| create_session_id(None));
    let trace_context = options.trace_context.clone().unwrap_or_else(|| {
        create_root_trace_context(CreateRootTraceContextOptions {
            session_id: Some(session_id.clone()),
            ..CreateRootTraceContextOptions::default()
        })
    });
    let runtime_config = options.runtime_config.as_ref();
    // An empty path resolves to the working directory of the process, as no path does.
    let working_directory = runtime_config
        .and_then(|config| config.working_directory.as_deref())
        .unwrap_or_default();
    let working_directory = resolve(working_directory).display().to_string();
    let config_result = resolve_effective_config_result(
        &Arc::new(create_config(&ConfigFactoryOptions {
            env: options.env.clone().into_iter().collect(),
            project_config_path: options.project_config_path.clone(),
            working_directory: Some(working_directory.clone()),
            workspace_identity: runtime_config
                .and_then(|config| config.memory.as_ref())
                .and_then(|memory| memory.workspace_identity.clone()),
            skip_user_config: options.skip_user_config.unwrap_or_default(),
            user_config_path: options.user_config_path.clone(),
            cli_overrides: create_config_cli_overrides(options).map(|overrides| json!(overrides)),
            logger_factory: None,
            home: process.home.into(),
        })),
        options,
        process.intl_locale,
    );
    let logger_factory = options.logger_factory.clone().unwrap_or_else(|| {
        Arc::new(create_node_logger_factory(NodeLoggerFactoryOptions {
            env: Some(options.env.clone()),
            ..NodeLoggerFactoryOptions::default()
        }))
    });
    // The literal members win over an attribute of the trace context with their name.
    let log_context = |module: &str| {
        let mut context = trace_context_to_log_context(&trace_context);
        context.extra.remove("module");
        context.module = Some(module.into());
        context
    };
    let logger = logger_factory
        .create_logger("zcode")
        .child(&log_context("bootstrap"));
    let mut startup_context = log_context("bootstrap");
    startup_context
        .extra
        .insert("startupKind".into(), json!("zcode_app"));
    let startup_timer = Arc::new(StartupTimer::new(
        logger.clone(),
        startup_context,
        process.startup_clock.clone(),
        Some(startup_started_at),
    ));
    start_app_startup(
        options.model_adapter.is_some(),
        options.resume == Some(true),
        &startup_timer,
    );
    mark_configuration_loaded(&config_result, &startup_timer);
    let model_logger = logger_factory
        .create_logger("zcode")
        .child(&log_context("adapters.model"));
    ZCodeAppOpening {
        app_version,
        session_id,
        trace_context,
        working_directory,
        config_result,
        logger_factory,
        logger,
        startup_timer,
        model_logger,
    }
}

/// The locals of `createZCodeApp` that its lines 208 to 213 hand on, by their names there.
pub struct ZCodeAppStorage {
    /// `storageRoot`: the data root.
    pub storage_root: String,
    /// `cliStorageRoot`.
    pub cli_storage_root: String,
    /// `modelIoDir`.
    pub model_io_dir: String,
}

/// The storage roots of `createZCodeApp`, original lines 208 to 213. They name directories and
/// make none. Public only until `create_zcode_app` stands.
pub fn resolve_zcode_app_storage(
    options: &ZCodeAppOptions,
    process: &ZCodeAppProcess<'_>,
    config_result: &ConfigResult,
) -> ZCodeAppStorage {
    let storage_root = resolve_path(&config_result.config.storage.dir, process.home);
    let cli_storage_root = get_cli_storage_root(&storage_root);
    let model_io_dir = get_model_io_dir(
        &cli_storage_root,
        resolve_zcode_runtime_env(&options.env, None) == ZCodeRuntimeEnv::Development,
    );
    ZCodeAppStorage {
        storage_root,
        cli_storage_root,
        model_io_dir,
    }
}

/// What ends the start of the app: the original throws whatever its callee threw.
pub type ZCodeAppError = Box<dyn Error + Send + Sync>;

/// The locals of `createZCodeApp` that its lines 214 to 252 hand on, by their names there.
pub struct ZCodeAppPlugins {
    /// `zcodeSubagentProfileOutcome`: the agents of the user and of the project.
    pub zcode_subagent_profile_outcome: LoadZCodeAgentProfilesResult,
    /// `pluginOutcome`.
    pub plugin_outcome: PluginLoadOutcome,
    /// `bundledSkillRoots`.
    pub bundled_skill_roots: Vec<SkillRoot>,
    /// `pluginRuntimeFeatures`.
    pub plugin_runtime_features: RuntimeFeatures,
    /// `builtInMcpServers`.
    pub built_in_mcp_servers: JsRecord<McpServerConfig>,
    /// `subagentProfiles`: the agents of the user and of the project, then those of the plugins.
    pub subagent_profiles: Vec<AgentProfile>,
}

/// The agents, the plugins and the bundled skills of `createZCodeApp`, original lines 214 to 252.
/// Public only until `create_zcode_app` stands.
pub fn load_zcode_app_plugins(
    options: &ZCodeAppOptions,
    host: &ZCodePluginsHost,
    opening: &ZCodeAppOpening,
    storage: &ZCodeAppStorage,
) -> Result<ZCodeAppPlugins, ZCodeAppError> {
    let logger = Some(opening.logger.as_ref());
    let zcode_subagent_profile_outcome = load_zcode_agent_profiles(
        LoadZCodeAgentProfilesInput {
            // The added directories widen what is discovered; configuration, hooks and MCP still
            // come from the chain of the working directory.
            additional_directories: options
                .additional_directories
                .as_deref()
                .unwrap_or_default(),
            logger,
            storage_root: &storage.storage_root,
            working_directory: &opening.working_directory,
        },
        &CancelToken::new(),
    )?;
    let zcode_subagent_profiles = &zcode_subagent_profile_outcome.resolved.profiles;
    let plugin_outcome = resolve_startup_plugins(
        &ResolveStartupPluginsInput {
            cli_storage_root: &storage.cli_storage_root,
            config_result: &opening.config_result,
            env: Some(&options.env),
            logger,
            options,
            startup_timer: &opening.startup_timer,
            working_directory: &opening.working_directory,
        },
        host,
    )?;
    // The skill pack that comes with the program belongs to no plugin: the user can neither switch
    // it off nor remove it.
    let bundled_skill_roots = resolve_bundled_skill_roots(
        &ResolveBundledSkillRootsOptions {
            cli_storage_root: storage.cli_storage_root.clone(),
            logger: Some(opening.logger.clone()),
        },
        &host.bundled,
    )?;
    let plugin_templates = load_plugin_agent_templates(&plugin_outcome.plugins, logger);
    let reserved_profile_names = zcode_subagent_profiles.iter();
    let reserved_profile_names: Vec<String> = reserved_profile_names
        .map(|profile| profile.name.clone())
        .collect();
    let plugin_subagent_profiles = resolve_plugin_agent_profiles(
        &LoadPluginAgentProfilesInput {
            logger,
            plugins: &plugin_outcome.plugins,
            reserved_profile_names: &reserved_profile_names,
            model_selection_overrides: &zcode_subagent_profile_outcome
                .resolved
                .plugin_agent_model_selection_overrides,
        },
        &plugin_templates,
    )
    .resolved
    .profiles;
    let plugin_runtime_features = resolve_plugin_runtime_features(&plugin_outcome.plugins);
    let built_in_mcp_servers = resolve_built_in_node_repl_mcp_servers(
        &plugin_outcome.plugins,
        &opening.working_directory,
        &host.bundled.process,
    );
    // The user's directory was migrated in place before the loader ran: old identities of a
    // project or of a plugin get no way around that in memory.
    let mut subagent_profiles = zcode_subagent_profiles.clone();
    subagent_profiles.extend(plugin_subagent_profiles);
    Ok(ZCodeAppPlugins {
        zcode_subagent_profile_outcome,
        plugin_outcome,
        bundled_skill_roots,
        plugin_runtime_features,
        built_in_mcp_servers,
        subagent_profiles,
    })
}

/// The locals of `createZCodeApp` that its lines 253 to 278 hand on, by their names there.
pub struct ZCodeAppSession {
    /// `ownsSessionStore`: no store was handed in, the app closes the one it opened.
    pub owns_session_store: bool,
    /// `sessionStore`.
    pub session_store: Arc<dyn SessionStorePort>,
    /// `localSettingStore`: the session store, when it keeps local settings.
    pub local_setting_store: Option<Arc<dyn LocalSettingStorePort>>,
    /// `projectID`.
    pub project_id: ProjectId,
    /// `persistedMode`: read only where the options name no mode.
    pub persisted_mode: Option<CollaborationMode>,
    /// `configuredMcpServers`.
    pub configured_mcp_servers: JsRecord<McpServerConfig>,
    /// `runtimeConfig`.
    pub runtime_config: AgentRuntimeConfig,
    /// `untrustedProjectMcpServers`.
    pub untrusted_project_mcp_servers: BTreeSet<String>,
}

/// The session store, the project's saved mode and the runtime configuration of `createZCodeApp`,
/// original lines 253 to 278. Public only until `create_zcode_app` stands.
pub fn open_zcode_app_session(
    options: &ZCodeAppOptions,
    process: &ZCodeAppProcess<'_>,
    opening: &ZCodeAppOpening,
    storage: &ZCodeAppStorage,
    plugins: &ZCodeAppPlugins,
) -> Result<ZCodeAppSession, ZCodeAppError> {
    let owns_session_store = options.session_store.is_none();
    let session_store = match &options.session_store {
        Some(given) => given.clone(),
        None => Arc::new(open_startup_session_store(
            &opening.config_result,
            process.home,
            &opening.startup_timer,
        )?),
    };
    let local_setting_store = as_local_setting_store(&session_store);
    let project_id = project_id_from_directory(&opening.working_directory);
    let requested = options.runtime_config.as_ref();
    let persisted_mode = if requested.is_some_and(|config| config.mode.is_some()) {
        None
    } else {
        read_project_permission_mode(local_setting_store.as_deref(), &project_id)?
    };
    let resolved = resolve_app_runtime_config(ResolveAppRuntimeConfigInput {
        cli_storage_root: storage.cli_storage_root.clone(),
        config_result: &opening.config_result,
        options,
        persisted_mode,
        plugin_hooks: Some(plugins.plugin_outcome.hooks.clone()),
        plugin_mcp_servers: Some(plugins.plugin_outcome.mcp_servers.clone()),
        built_in_mcp_servers: Some(plugins.built_in_mcp_servers.clone()),
        plugin_runtime_features: Some(plugins.plugin_runtime_features.clone()),
        built_in_subagent_model_selection_overrides: Some(
            plugins
                .zcode_subagent_profile_outcome
                .resolved
                .built_in_model_selection_overrides
                .clone(),
        ),
        subagent_output_root_dir: join(&[&storage.cli_storage_root, "agents"]),
        subagent_profiles: Some(plugins.subagent_profiles.clone()),
        storage_root: Some(storage.storage_root.clone()),
        working_directory: opening.working_directory.clone(),
        workspace_identity: requested
            .and_then(|config| config.memory.as_ref()?.workspace_identity.clone()),
    })?;
    Ok(ZCodeAppSession {
        owns_session_store,
        session_store,
        local_setting_store,
        project_id,
        persisted_mode,
        configured_mcp_servers: resolved.configured_mcp_servers,
        runtime_config: resolved.runtime_config,
        untrusted_project_mcp_servers: resolved.untrusted_project_mcp_servers,
    })
}

/// The brokers of `createZCodeApp`, by the names of its lines 204 and 205.
#[derive(Default)]
pub struct ZCodeAppBrowserBroker {
    /// `nodeReplBrowserBroker`: the one in use, the host's or the app's own.
    pub node_repl_browser_broker: Option<Arc<NodeReplBrowserBroker>>,
    /// `ownedNodeReplBrowserBroker`: the one made here, which the app closes.
    pub owned_node_repl_browser_broker: Option<Arc<NodeReplBrowserBroker>>,
}

/// The browser broker of `createZCodeApp`, original lines 279 to 303: both sets of servers of
/// `session` tell the node_repl server where the broker listens. A broker whose socket cannot be
/// bound has logged that, and the start goes on. Public only until `create_zcode_app` stands.
pub fn connect_zcode_app_browser_broker(
    options: &ZCodeAppOptions,
    opening: &ZCodeAppOpening,
    plugins: &ZCodeAppPlugins,
    session: &mut ZCodeAppSession,
) -> Result<ZCodeAppBrowserBroker, ZCodeAppError> {
    let create = create_node_repl_browser_broker;
    connect_browser_broker(options, opening, plugins, session, create)
}

/// [`connect_zcode_app_browser_broker`] with the maker of an owned broker handed in.
fn connect_browser_broker(
    options: &ZCodeAppOptions,
    opening: &ZCodeAppOpening,
    plugins: &ZCodeAppPlugins,
    session: &mut ZCodeAppSession,
    create: impl FnOnce(CreateNodeReplBrowserBrokerInput) -> NodeReplBrowserBroker,
) -> Result<ZCodeAppBrowserBroker, ZCodeAppError> {
    let Some(browser_control_port) = &options.browser_control_port else {
        return Ok(ZCodeAppBrowserBroker::default());
    };
    if plugins.plugin_runtime_features.browser_use != Some(true) {
        return Ok(ZCodeAppBrowserBroker::default());
    }
    let Some(mcp) = &mut session.runtime_config.mcp else {
        return Ok(ZCodeAppBrowserBroker::default());
    };
    let servers: JsRecord<McpServerConfig> =
        convert_mcp_servers(mcp.servers.clone().unwrap_or_default())?;
    let node_repl = servers.get(BUILT_IN_NODE_REPL_SERVER_NAME);
    if !matches!(node_repl, Some(McpServerConfig::Stdio(_))) {
        return Ok(ZCodeAppBrowserBroker::default());
    }
    let (broker, owned) = match &options.node_repl_browser_broker {
        Some(given) => (given.clone(), None),
        None => {
            let owned = Arc::new(create(CreateNodeReplBrowserBrokerInput {
                browser_control_port: browser_control_port.clone(),
                logger: opening.logger.clone(),
                platform: options.platform.clone(),
            }));
            (owned.clone(), Some(owned))
        }
    };
    let configured = mem::take(&mut session.configured_mcp_servers);
    session.configured_mcp_servers = inject_node_repl_browser_broker(configured, Some(&broker));
    let servers = inject_node_repl_browser_broker(servers, Some(&broker));
    mcp.servers = Some(convert_mcp_servers(servers)?);
    Ok(ZCodeAppBrowserBroker {
        node_repl_browser_broker: Some(broker),
        owned_node_repl_browser_broker: owned,
    })
}

/// The runtime configuration is told to the startup log and gets the plugins a conversation can
/// refer to, original lines 304 to 312. The answer is the original's `pluginReferenceCatalog`.
/// Public only until `create_zcode_app` stands.
pub fn complete_zcode_app_runtime_config(
    opening: &ZCodeAppOpening,
    plugins: &ZCodeAppPlugins,
    session: &mut ZCodeAppSession,
) -> PluginReferenceCatalog {
    opening.startup_timer.mark(
        "ZCode runtime configuration resolved",
        StartupTimerLogOptions {
            context: Some(LogContext {
                extra: runtime_config_log_context(
                    &session.runtime_config,
                    &opening.working_directory,
                ),
                ..LogContext::default()
            }),
            event: "bootstrap.app.startup.runtime_config.completed",
            stage: "resolve_runtime_config",
        },
    );
    // The identities are frozen once, as the app is made: a cold resume makes a new app and with it
    // a new catalog, a session that runs does not take up a new plugin.
    let plugin_reference_catalog = build_plugin_reference_catalog(&plugins.plugin_outcome.plugins);
    session.runtime_config.plugin_reference_catalog = Some(plugin_reference_catalog.clone());
    plugin_reference_catalog
}

/// The failure path of the whole `createZCodeApp`, original lines 1290 to 1298; the later ranges
/// add to it. Its statements in the original's order:
/// 1. `providerModelRuntime?.dispose()` (line 1291): NOT PORTED, it comes with lines 541 to 570.
/// 2. `void ownedNodeReplBrowserBroker?.close()` (line 1292): the original starts the closing and
///    does not wait for it, and its first effect comes after the error line: the socket is still
///    there when that is written (app_broker_probe.out). Here it follows the error line, and it does
///    not wait for the clients either.
/// 3. `startupTimer.fail(..)` (lines 1293 to 1297). The caller hands the error on (line 1298).
pub fn fail_zcode_app_startup(
    opening: &ZCodeAppOpening,
    broker: &ZCodeAppBrowserBroker,
    error: &(dyn Error + 'static),
) {
    opening.startup_timer.fail(
        "ZCode app startup failed",
        error,
        StartupTimerLogOptions {
            context: Some(LogContext {
                session_id: Some(opening.session_id.to_string()),
                extra: Map::from_iter([(
                    "workingDirectory".to_string(),
                    json!(opening.working_directory),
                )]),
                ..LogContext::default()
            }),
            event: "bootstrap.app.startup.failed",
            stage: "total",
        },
    );
    if let Some(owned) = &broker.owned_node_repl_browser_broker {
        let no_wait = CancelToken::new();
        no_wait.cancel(CancelReason::Shutdown);
        // Nobody waits for the closing in the original, and nobody hears of its error.
        let _ = owned.close(&no_wait);
    }
}

/// The deps `createZCodeApp` has assembled when it constructs the runtime.
#[derive(Clone)]
pub struct CreateAgentRuntimeInput {
    /// `sessionId`.
    pub session_id: SessionId,
    /// `runtimeConfig` (from `resolveAppRuntimeConfig`).
    pub runtime_config: AgentRuntimeConfig,
    /// `options`.
    pub options: ZCodeAppOptions,
    /// `configResult`.
    pub config_result: Arc<ConfigResult>,
    /// `sessionStore`.
    pub session_store: Option<Arc<dyn SessionStorePort>>,
    /// `sessionMailboxPort`.
    pub session_mailbox_port: Option<Arc<dyn SessionMailboxPort>>,
    /// `logger`.
    pub logger: Option<Arc<dyn Logger>>,
    /// `executionPort`.
    pub execution_port: Option<Arc<dyn ExecutionPort>>,
    /// `workspaceHookRuntimeSecurity?.admission`.
    pub workspace_hook_admission: Option<Arc<dyn WorkspaceHookRuntimeAdmissionPort>>,
    /// `workspaceHookRuntimeSecurity?.snapshot`.
    pub workspace_hook_snapshot: Option<WorkspaceHookBundleSnapshot>,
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
    /// `mcpPort`.
    pub mcp_port: Option<Arc<dyn McpPort>>,
    /// `modelFactory` (`providerModelRuntime.modelFactory`).
    pub model_factory: RuntimeModelFactory,
    /// `modelIoDir`.
    pub model_io_dir: Option<String>,
    /// `permissionService`.
    pub permission_service: Option<Arc<PermissionService>>,
    /// `appVersion`.
    pub app_version: Option<String>,
    /// `traceContext`.
    pub trace_context: TraceContext,
    /// The home directory the default skill roots resolve against.
    pub home_directory: Option<String>,
    /// `pluginOutcome.skillRoots` followed by `bundledSkillRoots`.
    pub extra_resolved_skill_roots: Vec<SkillRoot>,
    /// The disabled skill paths: `collectDisabledPaths(configResult.config.skillOverrides)`
    /// and, when dynamic workflows are off, the dynamic workflow skill paths. Computed by the
    /// caller: skill_command_overrides.rs and app/bundled_skills.rs are not ported.
    pub disabled_skill_paths: Vec<String>,
}

/// The skill port of the runtime: the options' port or a Node skill adapter when skills are
/// enabled, nothing otherwise.
fn resolve_skill_port(input: &CreateAgentRuntimeInput) -> Option<Arc<dyn SkillPort>> {
    let config = &input.config_result.config;
    if !(config.features.skill && config.skills.enabled) {
        return None;
    }
    if let Some(skill_port) = &input.options.skill_port {
        return Some(skill_port.clone());
    }
    Some(Arc::new(create_node_skill_adapter(
        NodeSkillAdapterOptions {
            roots: SkillRootResolutionOptions {
                home_directory: input.home_directory.clone(),
                additional_directories: input.options.additional_directories.clone(),
                extra_roots: Some(config.skills.roots.clone()),
                extra_resolved_roots: Some(input.extra_resolved_skill_roots.clone()),
                ..Default::default()
            },
            disabled_paths: input.disabled_skill_paths.clone(),
        },
    )))
}

/// The `AgentRuntimeDeps` object of `new AgentRuntime(sessionId, runtimeConfig, {...})`.
pub fn assemble_agent_runtime_deps(input: &CreateAgentRuntimeInput) -> AgentRuntimeDeps {
    let options = &input.options;
    let workspace_identity = input
        .runtime_config
        .memory
        .as_ref()
        .and_then(|memory| memory.workspace_identity.clone())
        .unwrap_or_default();
    AgentRuntimeDeps {
        get_agent_definitions: None,
        load_agent_definitions: None,
        agent_telemetry: None,
        agent_telemetry_causation: None,
        agent_telemetry_causation_mode: None,
        app_version: input.app_version.clone(),
        event_store: options
            .event_store
            .clone()
            .unwrap_or_else(|| Arc::new(create_in_memory_session_event_store(None))),
        session_store: input.session_store.clone(),
        session_mailbox_port: input.session_mailbox_port.clone(),
        model_factory: input.model_factory.clone(),
        resolve_effective_model_selection: options.resolve_effective_model_selection.clone(),
        model_io_dir: input.model_io_dir.clone(),
        provider_runtime_headers_port: options.provider_runtime_headers_port.clone(),
        permission_service: input.permission_service.clone(),
        permission_broker: options.permission_broker.clone(),
        tool_scheduler: None,
        tool_registry: None,
        tool_executor: None,
        hook_runner: None,
        workspace_hook_admission: input.workspace_hook_admission.clone(),
        workspace_hook_snapshot: input.workspace_hook_snapshot.clone(),
        execution_port: input.execution_port.clone(),
        browser_control_port: options.browser_control_port.clone(),
        file_system_port: input.file_system_port.clone(),
        http_client_port: input.http_client_port.clone(),
        image_processor_port: input.image_processor_port.clone(),
        pdf_document_port: input.pdf_document_port.clone(),
        skill_port: resolve_skill_port(input),
        mcp_port: input.mcp_port.clone(),
        subagent_port: None,
        coordinator_response_port: None,
        workflow_submit_port: None,
        workflow_submit_schema: None,
        workflow_escalate_port: None,
        // WAITS ON: crates/zc-bootstrap/src/app/workflow_concurrency_governor.rs
        // (getWorkflowConcurrencyGovernor().observer()); without it no admission gate.
        model_request_admission: None,
        // docs/PORTING.md section 7: the off-peak lifecycle callback is not ported.
        on_off_peak_lifecycle_event: None,
        // WAITS ON: crates/zc-bootstrap/src/app/script_workflow_runtime.rs
        // (createScriptWorkflowBridge(...).workflowPort); without it no workflow tools.
        workflow_port: None,
        // WAITS ON: crates/zc-bootstrap/src/app/dynamic_workflow_run_service.rs
        // (createDynamicWorkflowRunService); without it CreateWorkflow keeps its diagnostic.
        dynamic_workflow_run_port: None,
        // WAITS ON: crates/zc-bootstrap/src/app/dynamic_workflow_snippet_service.rs
        // (createDynamicWorkflowSnippetService); without it no workflow snippets.
        dynamic_workflow_snippet_port: None,
        // WAITS ON: crates/zc-bootstrap/src/app/model_catalog_port.rs (createModelCatalogPort);
        // without it model names in workflow runs are not resolved.
        model_catalog_port: None,
        runtime_task_registry: None,
        artifact_store: input.artifact_store.clone(),
        automation_port: options.automation_port.clone(),
        // docs/PORTING.md section 7: the off-peak port is an account feature, not ported.
        off_peak_port: None,
        topic_resource_port: None,
        context_source_port: Some(options.context_source_port.clone().unwrap_or_else(|| {
            Arc::new(create_node_context_source_adapter(
                NodeContextSourceAdapterOptions {
                    env: Some(options.env.clone()),
                },
            ))
        })),
        event_sink: options.event_sink.clone(),
        logger: input.logger.clone(),
        trace_context: Some(input.trace_context.clone()),
        context_builder: None,
        now: None,
        is_remote_workspace: Some(Arc::new(move || {
            is_remote_workspace_identity(&workspace_identity)
        })),
        memory_root: None,
    }
}

/// `runtime = new AgentRuntime(sessionId, runtimeConfig, {...})`.
pub fn create_agent_runtime(
    input: &CreateAgentRuntimeInput,
) -> Result<Arc<AgentRuntime>, RuntimeError> {
    AgentRuntime::new(
        input.session_id.clone(),
        input.runtime_config.clone(),
        assemble_agent_runtime_deps(input),
    )
}

#[cfg(test)]
mod tests {
    use std::fs::File;
    use std::io::{Read, Write};
    use std::os::fd::AsRawFd;
    use std::os::unix::net::UnixStream;
    use std::path::Path;
    use std::ptr;
    use std::sync::{Mutex, MutexGuard};

    use serde_json::Value;
    use zc_adapters::model::runner::AiSdkModelAdapter;
    use zc_adapters::storage::session_store::session_store::SqliteSessionStoreOptions;
    use zc_adapters::storage::session_store::sqlite_session_store::SqliteSessionStore;
    use zc_contracts::interfaces::browser_control_port::{
        BrowserBackendDescriptor, BrowserCommandResult, BrowserControlExecuteInput,
        BrowserControlListInput, BrowserControlPort,
    };
    use zc_contracts::interfaces::permission_port::PermissionRuleset;
    use zc_contracts::interfaces::session_port::PortError;
    use zc_contracts::interfaces::session_store_port::{
        AccountTargetUsageInput, CopyFrom, CreateSessionInput, CreateTargetInput,
        ListSessionsInput, MessageInfo, MessagePart, MessageWithParts, RevertSummary, SessionInfo,
        SessionRevert, SetTargetInput, UpdateSessionInput,
    };
    use zc_contracts::interfaces::shared::{MessageId, PartId};
    use zc_contracts::logging::logger::{LogContext, LogLevel};
    use zc_contracts::tools::target::{GoalStatus, SessionGoal};
    use zc_contracts::tools::todo::TodoItem;
    use zc_core::runtime::types::{
        AgentRuntimeMcpConfig, MemoryRuntimeConfig, MidConversationSystemConfig,
        RuntimeModelFactoryInput,
    };
    use zc_shared::data_root::ZCODE_DATA_ROOT_DIR_NAME;
    use zc_shared::official_platform_policy::get_official_service_switches;
    use zc_shared::project_names::PROJECT_DIR_NAME;

    use super::*;
    use crate::app::node_repl_browser_broker::{
        create_node_repl_browser_broker_at, create_node_repl_browser_broker_in,
    };
    use crate::app::provider_registry_model_runtime::{
        ApiProviderModelRuntime, ApiProviderModelRuntimeOptions,
    };
    use crate::app::runtime_config::tests::{options, scratch};
    use crate::model_config::{
        RuntimeExecutionConfigOptions, create_runtime_ai_sdk_model_execution_config,
    };
    use crate::model_factory::{CreateModelAdapterOptions, create_model_adapter};
    use crate::plugins::tests::{plugins_host, write_files};
    use crate::runtime_platform_headers::RuntimePlatformFacts;

    /// `open_zcode_app` sets the switches of the official platform, which the whole process
    /// shares: the tests that open the app run one at a time.
    fn switches_lock() -> MutexGuard<'static, ()> {
        static LOCK: Mutex<()> = Mutex::new(());
        LOCK.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    /// lanes/t23/attachment_decode_probe.out: the original's function on 63 contents.
    #[test]
    fn attachments_are_decoded_as_in_the_original() {
        let record = include_str!("../../../../lanes/t23/attachment_decode_probe.out");
        let (mut asked, mut wrong) = (0, Vec::new());
        for line in record.lines() {
            let row: Value = serde_json::from_str(line).expect("a row");
            let text = |key: &str| row[key].as_str().expect("a text");
            let max_bytes = row["max"].as_i64().expect("a limit");
            let got =
                decode_prompt_attachment_data_url(text("content"), text("fallback"), max_bytes);
            let (key, got) = match got {
                Ok(PromptAttachmentContent { bytes, media_type }) => {
                    let hex = bytes.iter().map(|byte| format!("{byte:02x}"));
                    let hex = hex.collect::<String>();
                    ("answer", json!({ "mediaType": media_type, "hex": hex }))
                }
                Err(error) => ("error", json!([error.name(), error.message()])),
            };
            asked += 1;
            if row[key] != got {
                wrong.push(text("name").to_string());
            }
        }
        let first = &wrong[..wrong.len().min(5)];
        assert!(wrong.is_empty(), "{} of {asked}: {first:?}", wrong.len());
        assert_eq!(asked, 63);
    }

    /// The loggers of the probe: each is known by its number.
    /// An error line also tells the text of its error, and whether the watched file is there.
    #[derive(Clone, Default)]
    struct Events(Arc<Mutex<(Vec<Value>, usize)>>, Arc<Mutex<Option<String>>>);

    impl Events {
        fn add(&self, event: Value) {
            self.0.lock().expect("the events").0.push(event);
        }

        /// The clock of the probes: 0, 10, 20 and so on, each reading an event.
        fn stepped_clock(&self) -> StartupClock {
            let events = self.clone();
            let readings = Mutex::new(0.0);
            Arc::new(move || {
                events.add(json!(["clock"]));
                let mut now = readings.lock().expect("the clock");
                *now += 10.0;
                *now - 10.0
            })
        }

        /// The next logger, once `event` has told of it.
        fn logger(&self, event: impl FnOnce(usize) -> Value) -> Arc<dyn Logger> {
            let mut events = self.0.lock().expect("the events");
            let number = events.1;
            events.1 += 1;
            events.0.push(event(number));
            let events = self.clone();
            Arc::new(NumberedLogger { number, events })
        }
    }

    impl LoggerFactory for Events {
        fn create_logger(&self, category: &str) -> Arc<dyn Logger> {
            self.logger(|number| json!(["create", category, number]))
        }
        fn with_context(&self, _context: &LogContext) -> Arc<dyn Logger> {
            unreachable!("the opening asks for no logger with a context")
        }
        fn set_level(&self, _level: LogLevel) {}
    }

    struct NumberedLogger {
        number: usize,
        events: Events,
    }

    impl NumberedLogger {
        fn add(&self, level: &str, message: &str, context: Option<&LogContext>) {
            self.events
                .add(json!([level, self.number, message, context]));
        }
    }

    impl Logger for NumberedLogger {
        fn debug(&self, message: &str, context: Option<&LogContext>) {
            self.add("debug", message, context);
        }
        fn info(&self, message: &str, context: Option<&LogContext>) {
            self.add("info", message, context);
        }
        fn warn(&self, message: &str, context: Option<&LogContext>) {
            self.add("warn", message, context);
        }
        fn error(
            &self,
            message: &str,
            error: Option<&(dyn std::error::Error + 'static)>,
            context: Option<&LogContext>,
        ) {
            let error = error.map(ToString::to_string);
            let watched = self.events.1.lock().expect("the watched file").clone();
            let is_there = watched.map(|path| Path::new(&path).exists());
            self.events.add(json!([
                "error",
                self.number,
                message,
                context,
                error,
                is_there
            ]));
        }
        fn child(&self, context: &LogContext) -> Arc<dyn Logger> {
            let of = self.number;
            self.events
                .logger(|number| json!(["child", of, context, number]))
        }
    }

    /// A member of a row's options, absent when the row has none.
    fn read<T: serde::de::DeserializeOwned>(value: &Value) -> Option<T> {
        (!value.is_null()).then(|| serde_json::from_value(value.clone()).expect("the type"))
    }

    /// The options of a row of app_opening_probe.out.
    fn opening_options(row: &Value, events: &Events) -> ZCodeAppOptions {
        let given = &row["options"];
        let config = &given["runtimeConfig"];
        let identity: Option<String> = read(&config["memory"]["workspaceIdentity"]);
        ZCodeAppOptions {
            session_id: read(&given["sessionId"]),
            resume: read(&given["resume"]),
            version: read(&given["version"]),
            trace_context: read(&given["traceContext"]),
            runtime_config: (!config.is_null()).then(|| AgentRuntimeConfig {
                working_directory: read(&config["workingDirectory"]),
                memory: identity.map(|identity| MemoryRuntimeConfig {
                    workspace_identity: Some(identity),
                    ..MemoryRuntimeConfig::default()
                }),
                mode: read(&config["mode"]),
                tool_allowlist: read(&config["toolAllowlist"]),
                tool_disallowlist: read(&config["toolDisallowlist"]),
                ..AgentRuntimeConfig::default()
            }),
            model_adapter: (row["adapter"] == true).then(|| Arc::new(adapter(EnvRecord::new()))),
            logger_factory: Some(Arc::new(events.clone())),
            project_config_path: read(&given["projectConfigPath"]),
            skip_user_config: read(&given["skipUserConfig"]),
            user_config_path: read(&given["userConfigPath"]),
            ui_locale: read(&given["uiLocale"]),
            ui_detected_locale: given.get("uiDetectedLocale").map(read),
            ..ZCodeAppOptions::new(
                options(false).provider_registry,
                read(&given["env"]).expect("an environment"),
            )
        }
    }

    /// The form of a generated id: x for each digit of base 16 in a run of nothing else.
    fn shape(id: &str) -> String {
        let runs = id.split_inclusive(['-', '_']).map(|run| {
            let digits = run.trim_end_matches(['-', '_']);
            let is_run = digits.chars().all(|c| matches!(c, '0'..='9' | 'a'..='f'));
            // A run is followed by a dash or by the end.
            if is_run && !run.ends_with('_') {
                run.replace(digits, &"x".repeat(digits.len()))
            } else {
                run.to_string()
            }
        });
        runs.collect()
    }

    /// lanes/t23/app_opening_probe.out: lines 153 to 203 of the original in 28 cases, the locals
    /// they hand on and what they do to the clock and to the loggers, in its order.
    #[test]
    fn the_app_opens_as_in_the_original() {
        let _one_at_a_time = switches_lock();
        let record = include_str!("../../../../lanes/t23/app_opening_probe.out");
        let cwd = std::env::current_dir().expect("a working directory");
        let above = cwd.parent().expect("a directory above").display();
        let (cwd, above) = (cwd.display().to_string(), above.to_string());
        let (mut asked, mut wrong) = (0, Vec::new());
        for line in record.lines() {
            let row: Value = serde_json::from_str(line).expect("a row");
            let case = row["case"].as_str().expect("a case").to_string();
            let place = scratch(&format!("app-opening-{case}"));
            let home = scratch("app-opening-home");
            let line = line
                .replace("SCRATCH", &place)
                .replace("DATAROOT", &format!("{home}/{ZCODE_DATA_ROOT_DIR_NAME}"))
                .replace("CWD", &cwd)
                .replace("ABOVE", &above);
            let mut row: Value = serde_json::from_str(&line).expect("a row");
            for (file, content) in row["files"].as_object().expect("files") {
                std::fs::write(format!("{place}/{file}"), content.to_string()).expect("a file");
            }
            let events = Events::default();
            let opening = open_zcode_app(
                &opening_options(&row, &events),
                &ZCodeAppProcess {
                    env: &read(&row["processEnv"]).unwrap_or_default(),
                    home: &home,
                    intl_locale: Some("en-US"),
                    startup_clock: events.stepped_clock(),
                },
            );
            let switches = get_official_service_switches();
            let seen = events.0.lock().expect("the events").0.clone();
            // A logger tells its number by a line of its own.
            let number = |logger: &Arc<dyn Logger>| {
                logger.debug("who", None);
                let events = events.0.lock().expect("the events");
                events.0.last().expect("the line")[1].clone()
            };
            let ZCodeAppOpening {
                trace_context,
                config_result,
                ..
            } = &opening;
            let sources = &config_result.sources;
            let snapshot = sources.project.workspace_hook_snapshot.as_ref();
            let mut got = json!({
                "appVersion": opening.app_version,
                "sessionId": opening.session_id,
                "traceContext": trace_context,
                "workingDirectory": opening.working_directory,
                "sameFactory": number(&opening.logger_factory.create_logger("who"))
                    == json!(4),
                "logger": number(&opening.logger),
                "modelLogger": number(&opening.model_logger),
                "config": {
                    "locale": config_result.config.ui.locale,
                    "permission": config_result.config.permission,
                    "env": sources.env,
                    "user": [sources.user.path, sources.user.loaded],
                    "project": [sources.project.path, sources.project.loaded],
                    "identity": snapshot.map(|snapshot| &snapshot.workspace_identity),
                },
                "switches": switches,
            });
            got = json!({ "events": seen, "answer": got });
            // The ids the step made itself: their form is the row's, their text is a word there.
            let mut text = got.to_string();
            for (word, id) in [
                ("SESSION", Some(&opening.session_id)),
                ("TRACE", Some(&trace_context.trace_id)),
                ("SPAN", trace_context.span_id.as_ref()),
            ] {
                if let Some(form) = row["shapes"][word].as_str() {
                    let id = id.expect("a generated id");
                    assert_eq!(shape(id), form, "{case}");
                    text = text.replace(id.as_str(), word);
                }
            }
            got = serde_json::from_str(&text).expect("JSON");
            asked += 1;
            for member in ["events", "answer"] {
                let (want, got) = (row[member].take(), &got[member]);
                let keys: Vec<String> = match &want {
                    Value::Array(_) => (0..9).map(|at| at.to_string()).collect(),
                    want => want.as_object().expect("locals").keys().cloned().collect(),
                };
                for key in keys {
                    let at = format!("/{key}");
                    if want.pointer(&at) != got.pointer(&at) {
                        wrong.push(format!("{case}: {member}{at}"));
                    }
                }
                if want.as_array().map(Vec::len) != got.as_array().map(Vec::len) {
                    wrong.push(format!("{case}: the number of the {member}"));
                }
            }
        }
        let first = &wrong[..wrong.len().min(5)];
        assert!(wrong.is_empty(), "{} in {asked}: {first:?}", wrong.len());
        assert_eq!(asked, 28);
    }

    /// lanes/t23/app_storage_probe.out: lines 208 to 213 of the original in 22 cases. One has no
    /// `options.env`, so the original reads the environment of the process; the port's option is
    /// required, and its host hands that environment in.
    #[test]
    fn the_storage_roots_are_those_of_the_original() {
        let record = include_str!("../../../../lanes/t23/app_storage_probe.out");
        let cwd = std::env::current_dir().expect("a working directory");
        let cwd = cwd.display().to_string();
        let place = scratch("app-storage");
        let home = scratch("app-storage-home");
        let process_env = EnvRecord::new();
        let process = ZCodeAppProcess {
            env: &process_env,
            home: &home,
            intl_locale: Some("en-US"),
            startup_clock: Arc::new(|| 0.0),
        };
        let (mut asked, mut wrong) = (0, Vec::new());
        for line in record.lines() {
            let line = line
                .replace("SCRATCH", &place)
                .replace("DATAROOT", &format!("{home}/{ZCODE_DATA_ROOT_DIR_NAME}"))
                .replace("CWD", &cwd)
                .replace("HOME", &home);
            let row: Value = serde_json::from_str(&line).expect("a row");
            let case = row["case"].as_str().expect("a case");
            let file = format!("{place}/{case}.json");
            let dir: Option<String> = read(&row["dir"]);
            let config = dir.map_or(json!({}), |dir| json!({ "storage": { "dir": dir } }));
            std::fs::write(&file, config.to_string()).expect("a file");
            let env = read(&row["env"]).or_else(|| read(&row["processEnv"]));
            let options = ZCodeAppOptions {
                user_config_path: Some(file),
                ..ZCodeAppOptions::new(options(false).provider_registry, env.expect("a map"))
            };
            let config_result = create_config(&ConfigFactoryOptions {
                user_config_path: options.user_config_path.clone(),
                working_directory: Some(place.clone()),
                env: options.env.clone().into_iter().collect(),
                home: home.clone(),
                ..ConfigFactoryOptions::default()
            });
            let storage = resolve_zcode_app_storage(&options, &process, &config_result);
            asked += 1;
            for (member, got) in [
                ("storageRoot", storage.storage_root),
                ("cliStorageRoot", storage.cli_storage_root),
                ("modelIoDir", storage.model_io_dir),
            ] {
                if row["answer"][member] != got {
                    wrong.push(format!("{case}: {member}"));
                }
            }
        }
        let first = &wrong[..wrong.len().min(5)];
        assert!(wrong.is_empty(), "{} in {asked}: {first:?}", wrong.len());
        assert_eq!(asked, 22);
    }

    /// lanes/t23/app_plugins_probe.out: lines 214 to 252 of the original in 12 cases, the locals
    /// they hand on and what they tell the clock and the logger, in its order.
    #[test]
    fn the_plugins_of_the_app_are_those_of_the_original() {
        let _one_at_a_time = switches_lock();
        let record = include_str!("../../../../lanes/t23/app_plugins_probe.out");
        let (mut asked, mut wrong) = (0, Vec::new());
        for line in record.lines() {
            let line = line.replace("PROJECTDIR", PROJECT_DIR_NAME);
            let mut row: Value = serde_json::from_str(&line).expect("a row");
            let case = row["case"].as_str().expect("a case").to_string();
            let place = scratch(&format!("app-plugins-{case}"));
            write_files(Path::new(&place), &row["files"]);
            let given = row["options"].to_string().replace("SCRATCH", &place);
            let given: Value = serde_json::from_str(&given).expect("options");
            let given = json!({
                "sessionId": "sess_a",
                "traceContext": { "traceId": "trace_a", "spanId": "span_a", "sessionId": "sess_a" },
                "env": {},
                "userConfigPath": format!("{place}/user/config.json"),
                "runtimeConfig": { "workingDirectory": format!("{place}/work") },
                "additionalDirectories": given["additionalDirectories"],
            });
            let events = Events::default();
            let mut options = opening_options(&json!({ "options": given }), &events);
            options.additional_directories = read(&given["additionalDirectories"]);
            let host = plugins_host(&place);
            let process = ZCodeAppProcess {
                env: &EnvRecord::new(),
                home: &host.home,
                intl_locale: Some("en-US"),
                startup_clock: events.stepped_clock(),
            };
            let opening = open_zcode_app(&options, &process);
            let storage = resolve_zcode_app_storage(&options, &process, &opening.config_result);
            let told = events.0.lock().expect("the events").0.len();
            let made = load_zcode_app_plugins(&options, &host, &opening, &storage);
            let made = made.expect("the plugins");
            let seen = events.0.lock().expect("the events").0[told..].to_vec();
            let agents = &made.zcode_subagent_profile_outcome;
            let mut outcome = crate::runtime_subagents::index::tests::members(&agents.resolved);
            outcome["diagnostics"] = json!(agents.diagnostics);
            let plugins = made.plugin_outcome.plugins.iter();
            let features = &made.plugin_runtime_features;
            let mut runtime_features = json!({});
            for (name, value) in [
                ("nodeRepl", json!(features.node_repl)),
                ("browserUse", json!(features.browser_use)),
                ("computerUse", json!(features.computer_use)),
                (
                    "browserDocumentationRoot",
                    json!(features.browser_documentation_root),
                ),
            ] {
                if !value.is_null() {
                    runtime_features[name] = value;
                }
            }
            let got = json!({
                "opening": told,
                "events": seen,
                "zcodeSubagentProfileOutcome": outcome,
                "pluginOutcome": plugins.map(|it| json!([it.id, it.enabled])).collect::<Vec<_>>(),
                "bundledSkillRoots": made.bundled_skill_roots,
                "pluginRuntimeFeatures": runtime_features,
                "builtInMcpServers": made.built_in_mcp_servers,
                "subagentProfiles": made.subagent_profiles,
            });
            let got: Value =
                serde_json::from_str(&got.to_string().replace(&place, "SCRATCH")).expect("JSON");
            asked += 1;
            for (member, got) in got.as_object().expect("members") {
                let want = match member.as_str() {
                    "opening" | "events" => row[member].take(),
                    local => row["answer"][local].take(),
                };
                if want != *got {
                    wrong.push(format!("{case}: {member}"));
                }
            }
        }
        let first = &wrong[..wrong.len().min(5)];
        assert!(wrong.is_empty(), "{} in {asked}: {first:?}", wrong.len());
        assert_eq!(asked, 12);
    }

    /// A session store that a host hands in: it answers for the project's mode alone.
    struct GivenStore {
        /// Whether it has the methods of a store of local settings.
        keeps_settings: bool,
        /// A mode, null, "PROMISE" or "THROWS".
        answer: Value,
        events: Events,
    }

    fn unasked<T>() -> Result<T, PortError> {
        Err(PortError::failed("this range asks no store for it"))
    }

    impl LocalSettingStorePort for GivenStore {
        fn get_project_permission_mode(
            &self,
            project_id: &ProjectId,
        ) -> Result<Option<CollaborationMode>, PortError> {
            self.events
                .add(json!(["store", "getProjectPermissionMode", project_id]));
            match self.answer.as_str() {
                Some("THROWS") => Err(PortError::failed("the mode cannot be read")),
                // The original counts a promise as no answer. The method here cannot give one.
                Some("PROMISE") => Ok(None),
                _ => Ok(read(&self.answer)),
            }
        }
        fn save_project_permission_mode(
            &self,
            _: CollaborationMode,
            _: &ProjectId,
        ) -> Result<CollaborationMode, PortError> {
            unasked()
        }
    }

    impl SessionStorePort for GivenStore {
        fn local_setting_store(self: Arc<Self>) -> Option<Arc<dyn LocalSettingStorePort>> {
            self.keeps_settings.then_some(self as _)
        }
        fn create_session(&self, _: &CreateSessionInput) -> Result<SessionInfo, PortError> {
            unasked()
        }
        fn update_session(&self, _: &UpdateSessionInput) -> Result<SessionInfo, PortError> {
            unasked()
        }
        fn get_session(&self, _: &SessionId) -> Result<Option<SessionInfo>, PortError> {
            unasked()
        }
        fn list_sessions(&self, _: &ListSessionsInput) -> Result<Vec<SessionInfo>, PortError> {
            unasked()
        }
        fn save_message(&self, _: &MessageInfo, _: Option<&CopyFrom>) -> Result<(), PortError> {
            unasked()
        }
        fn remove_message(&self, _: &SessionId, _: &MessageId) -> Result<(), PortError> {
            unasked()
        }
        fn save_part(&self, _: &MessagePart, _: Option<&CopyFrom>) -> Result<(), PortError> {
            unasked()
        }
        fn remove_part(&self, _: &SessionId, _: &MessageId, _: &PartId) -> Result<(), PortError> {
            unasked()
        }
        fn message_with_parts(
            &self,
            _: &SessionId,
            _: &MessageId,
        ) -> Result<Option<MessageWithParts>, PortError> {
            unasked()
        }
        fn messages(&self, _: &SessionId) -> Result<Vec<MessageWithParts>, PortError> {
            unasked()
        }
        fn read_todos(&self, _: &SessionId) -> Result<Vec<TodoItem>, PortError> {
            unasked()
        }
        fn update_todos(&self, _: &SessionId, _: &[TodoItem]) -> Result<(), PortError> {
            unasked()
        }
        fn read_target(&self, _: &SessionId) -> Result<Option<SessionGoal>, PortError> {
            unasked()
        }
        fn set_target(&self, _: &SetTargetInput) -> Result<SessionGoal, PortError> {
            unasked()
        }
        fn create_target(&self, _: &CreateTargetInput) -> Result<Option<SessionGoal>, PortError> {
            unasked()
        }
        fn update_target_status(
            &self,
            _: &SessionId,
            _: GoalStatus,
        ) -> Result<Option<SessionGoal>, PortError> {
            unasked()
        }
        fn account_target_usage(
            &self,
            _: &AccountTargetUsageInput,
        ) -> Result<Option<SessionGoal>, PortError> {
            unasked()
        }
        fn update_target_summary_title(
            &self,
            _: &SessionId,
            _: &str,
            _: &str,
        ) -> Result<Option<SessionGoal>, PortError> {
            unasked()
        }
        fn clear_target(&self, _: &SessionId) -> Result<bool, PortError> {
            unasked()
        }
        fn get_project_permission(
            &self,
            _: &ProjectId,
        ) -> Result<Option<PermissionRuleset>, PortError> {
            unasked()
        }
        fn save_project_permission(
            &self,
            _: &ProjectId,
            _: &PermissionRuleset,
        ) -> Result<PermissionRuleset, PortError> {
            unasked()
        }
        fn set_revert(
            &self,
            _: &SessionId,
            _: &SessionRevert,
            _: Option<&RevertSummary>,
        ) -> Result<(), PortError> {
            unasked()
        }
        fn clear_revert(&self, _: &SessionId) -> Result<(), PortError> {
            unasked()
        }
    }

    /// The members of the runtime configuration that app_session_store_probe.out holds.
    fn told_runtime_config(config: &AgentRuntimeConfig) -> Value {
        let memory = config.memory.as_ref().expect("the memory");
        let mut told_memory = json!({
            "cliStorageRoot": memory.cli_storage_root,
            "enabled": memory.enabled,
            "storageRoot": memory.storage_root,
            "use": memory.use_,
        });
        if let Some(identity) = &memory.workspace_identity {
            told_memory["workspaceIdentity"] = json!(identity);
        }
        let subagents = config.subagents.as_ref().expect("the subagents");
        let profiles = subagents.profiles.iter().flatten();
        json!({
            "mode": config.mode,
            "workingDirectory": config.working_directory,
            "additionalDirectories": config.additional_directories,
            "mcpServers": config.mcp.as_ref().and_then(|mcp| mcp.servers.clone()),
            "memory": told_memory,
            "hooks": config.hooks.as_ref().map(|hooks| json!({
                "enabled": hooks.enabled,
                "events": hooks.events,
            })),
            "subagents": {
                "outputRootDir": subagents.output_root_dir,
                "builtInModelSelectionOverrides": subagents.built_in_model_selection_overrides,
                "profiles": profiles.map(|profile| &profile.name).collect::<Vec<_>>(),
            },
        })
    }

    /// lanes/t23/app_session_store_probe.out: lines 253 to 278 of the original in 19 cases, with
    /// a store of its own, with stores handed in, and what each tells the clock and the logger.
    #[test]
    fn the_session_of_the_app_is_that_of_the_original() {
        let _one_at_a_time = switches_lock();
        let record = include_str!("../../../../lanes/t23/app_session_store_probe.out");
        let (mut asked, mut wrong) = (0, Vec::new());
        for line in record.lines() {
            let line = line.replace("PROJECTDIR", PROJECT_DIR_NAME);
            let row: Value = serde_json::from_str(&line).expect("a row");
            let case = row["case"].as_str().expect("a case").to_string();
            let place = scratch(&format!("app-session-{case}"));
            write_files(Path::new(&place), &row["files"]);
            for saved in row["saved"].as_array().expect("the saved modes") {
                let before = SqliteSessionStore::open(
                    &SqliteSessionStoreOptions {
                        db_path: Some(format!("{place}/db/s.sqlite")),
                        ..SqliteSessionStoreOptions::default()
                    },
                    None,
                )
                .expect("the store opens");
                let mode = read(&saved[1]).expect("a mode");
                let project = project_id_from_directory(saved[0].as_str().expect("a project"));
                let kept = before.save_project_permission_mode(mode, &project);
                kept.expect("the mode is saved");
                before.close().expect("the store closes");
            }
            let given = row["options"].to_string().replace("SCRATCH", &place);
            let given: Value = serde_json::from_str(&given).expect("options");
            let mut runtime_config = given["runtimeConfig"].clone();
            if runtime_config.is_null() {
                runtime_config = json!({});
            }
            runtime_config["workingDirectory"] = json!("/w/Project One");
            let events = Events::default();
            let mut options = opening_options(
                &json!({ "options": {
                    "sessionId": "sess_a",
                    "traceContext": {
                        "traceId": "trace_a", "spanId": "span_a", "sessionId": "sess_a",
                    },
                    "env": {},
                    "userConfigPath": format!("{place}/user/config.json"),
                    "runtimeConfig": runtime_config,
                }}),
                &events,
            );
            options.additional_directories = read(&given["additionalDirectories"]);
            options.session_store = row["store"]["has"].as_array().map(|has| {
                Arc::new(GivenStore {
                    keeps_settings: has.len() == 2,
                    answer: row["store"]["answer"].clone(),
                    events: events.clone(),
                }) as _
            });
            let host = plugins_host(&place);
            let process = ZCodeAppProcess {
                env: &EnvRecord::new(),
                home: &host.home,
                intl_locale: Some("en-US"),
                startup_clock: events.stepped_clock(),
            };
            let opening = open_zcode_app(&options, &process);
            let storage = resolve_zcode_app_storage(&options, &process, &opening.config_result);
            let plugins = load_zcode_app_plugins(&options, &host, &opening, &storage);
            let plugins = plugins.expect("the plugins");
            let told = events.0.lock().expect("the events").0.len();
            let made = open_zcode_app_session(&options, &process, &opening, &storage, &plugins);
            let seen = events.0.lock().expect("the events").0[told..].to_vec();
            let seen = seen.into_iter().map(|event| match event[0].as_str() {
                Some("clock" | "store") => event,
                _ => json!([event[0], event[2], event[3]["stage"], event[3]["phase"]]),
            });
            let seen = Value::Array(seen.collect());
            let got = match made {
                Err(error) if options.session_store.is_some() => {
                    // The error of a port prints its name before its message.
                    let error = error.to_string();
                    json!({ "events": seen, "error": error.split_once(": ") })
                }
                Err(_) => json!({ "events": seen, "error": "rejects" }),
                Ok(made) => {
                    let store = Arc::as_ptr(&made.session_store).cast::<()>();
                    let is_given = |given: &Arc<_>| Arc::ptr_eq(given, &made.session_store);
                    let settings = made.local_setting_store.as_ref().map(|settings| {
                        let same = Arc::as_ptr(settings).cast::<()>() == store;
                        if same { "the session store" } else { "another" }
                    });
                    json!({ "events": seen, "answer": {
                        "ownsSessionStore": made.owns_session_store,
                        "sessionStore": match &options.session_store {
                            Some(given) if is_given(given) => "given",
                            Some(_) => "another",
                            None => "opened",
                        },
                        "localSettingStore": settings,
                        "projectID": made.project_id,
                        "persistedMode": made.persisted_mode,
                        "configuredMcpServers": made.configured_mcp_servers,
                        "untrustedProjectMcpServers": made.untrusted_project_mcp_servers,
                        "runtimeConfig": told_runtime_config(&made.runtime_config),
                    }})
                }
            };
            let got = got.to_string().replace(&place, "SCRATCH");
            let got: Value = serde_json::from_str(&got).expect("JSON");
            asked += 1;
            for member in ["events", "error"] {
                if row[member] != got[member] {
                    wrong.push(format!("{case}: {member}"));
                }
            }
            for (member, want) in row["answer"].as_object().into_iter().flatten() {
                if *want != got["answer"][member] {
                    wrong.push(format!("{case}: {member}"));
                }
            }
        }
        let first = &wrong[..wrong.len().min(5)];
        assert!(wrong.is_empty(), "{} in {asked}: {first:?}", wrong.len());
        assert_eq!(asked, 19);
    }

    /// A model adapter that nothing asks.
    /// The browser control port of app_broker_probe.mjs: it knows one browser.
    struct OneBrowser;

    impl BrowserControlPort for OneBrowser {
        fn list(
            &self,
            _: &BrowserControlListInput,
            _: &CancelToken,
        ) -> Result<Vec<BrowserBackendDescriptor>, PortError> {
            let browser = json!([{
                "id": "iab-1", "generation": 7, "type": "iab", "name": "Browser",
                "capabilities": { "browser": [], "tab": [] },
            }]);
            Ok(serde_json::from_value(browser).expect("a browser"))
        }
        fn execute(
            &self,
            _: &BrowserControlExecuteInput,
            _: &CancelToken,
        ) -> Result<BrowserCommandResult, PortError> {
            unasked()
        }
    }

    /// What a broker answers to the list request of the probe.
    fn list_browsers(broker: &NodeReplBrowserBroker) -> String {
        let mut socket = UnixStream::connect(&broker.socket_path).expect("a connection");
        let request = json!({
            "id": "3f0c2a52-8a63-4d0e-9b55-0c6a6a1f7d11", "op": "list", "runtimeScope": "main",
            "sessionId": "s-1", "token": broker.token,
        });
        writeln!(socket, "{request}").expect("the request is sent");
        let mut answer = String::new();
        let read = socket.read_to_string(&mut answer);
        read.expect("the answer");
        answer
    }

    /// Both sets of servers in the form of the record, with its placeholders.
    fn told_servers(
        session: &ZCodeAppSession,
        broker: Option<&NodeReplBrowserBroker>,
        place: &str,
    ) -> Value {
        let mcp = session.runtime_config.mcp.as_ref().expect("the servers");
        let servers =
            json!({ "configured": session.configured_mcp_servers, "runtime": mcp.servers });
        let mut text = servers.to_string().replace(place, "SCRATCH");
        if let Some(broker) = broker {
            text = text.replace(&broker.socket_path, "SOCKET");
            text = text.replace(&broker.token, "TOKEN");
        }
        serde_json::from_str(&text).expect("JSON")
    }

    /// lanes/t23/app_broker_probe.out: lines 279 to 303 and the failure path of the original in 20
    /// cases, recorded under node v26.15.0 (24.14.0 is not measured).
    #[test]
    fn the_browser_broker_of_the_app_is_that_of_the_original() {
        let _one_at_a_time = switches_lock();
        let record = include_str!("../../../../lanes/t23/app_broker_probe.out");
        // The address of a socket holds 107 bytes: the scratch directory goes by a short name.
        let directory = File::open(scratch("app-broker-sockets")).expect("the directory");
        let sockets = format!("/proc/self/fd/{}", directory.as_raw_fd());
        let (mut asked, mut wrong) = (0, Vec::new());
        for line in record.lines() {
            let row: Value = serde_json::from_str(line).expect("a row");
            let case = row["case"].as_str().expect("a case").to_string();
            let place = scratch(&format!("app-broker-{case}"));
            write_files(Path::new(&place), &row["files"]);
            let events = Events::default();
            let mut options = opening_options(
                &json!({ "options": {
                    "sessionId": "sess_a",
                    "traceContext": {
                        "traceId": "trace_a", "spanId": "span_a", "sessionId": "sess_a",
                    },
                    "env": {},
                    "userConfigPath": format!("{place}/user/config.json"),
                    "runtimeConfig": { "workingDirectory": "/w/Project One" },
                }}),
                &events,
            );
            if let Some(servers) = row["options"]["runtimeConfig"]["mcp"].get("servers") {
                let config = options.runtime_config.as_mut().expect("the configuration");
                config.mcp = Some(AgentRuntimeMcpConfig {
                    servers: read(servers),
                    ..AgentRuntimeMcpConfig::default()
                });
            }
            options.session_store = Some(Arc::new(GivenStore {
                keeps_settings: false,
                answer: Value::Null,
                events: events.clone(),
            }));
            let port: Arc<dyn BrowserControlPort> = Arc::new(OneBrowser);
            options.browser_control_port = (row["port"] == true).then(|| port.clone());
            options.node_repl_browser_broker = (row["given"] == true).then(|| {
                let input = CreateNodeReplBrowserBrokerInput {
                    browser_control_port: port.clone(),
                    logger: Events::default().create_logger("given"),
                    platform: None,
                };
                Arc::new(create_node_repl_browser_broker_in(input, &sockets))
            });
            let host = plugins_host(&place);
            let process = ZCodeAppProcess {
                env: &EnvRecord::new(),
                home: &host.home,
                intl_locale: Some("en-US"),
                startup_clock: events.stepped_clock(),
            };
            let opening = open_zcode_app(&options, &process);
            let storage = resolve_zcode_app_storage(&options, &process, &opening.config_result);
            let plugins = load_zcode_app_plugins(&options, &host, &opening, &storage);
            let plugins = plugins.expect("the plugins");
            let session = open_zcode_app_session(&options, &process, &opening, &storage, &plugins);
            let mut session = session.expect("the session");
            let before = told_servers(&session, None, &place);
            let told = events.0.lock().expect("the events").0.len();
            let made =
                connect_browser_broker(&options, &opening, &plugins, &mut session, |input| {
                    let directory = match row["temporary"].as_str() {
                        Some("missing") => format!("{sockets}/none"),
                        Some("a file") => "/proc/self/exe".to_string(),
                        Some("taken") => {
                            let path = format!("{sockets}/taken.sock");
                            std::fs::write(&path, "").expect("the file is written");
                            return create_node_repl_browser_broker_at(input, path);
                        }
                        _ => sockets.clone(),
                    };
                    create_node_repl_browser_broker_in(input, &directory)
                })
                .expect("the range");
            let used = made.node_repl_browser_broker.as_deref();
            let owned = made.owned_node_repl_browser_broker.as_deref();
            let is_same = |other: &NodeReplBrowserBroker| used.is_some_and(|it| ptr::eq(it, other));
            let given = options.node_repl_browser_broker.as_deref();
            let mcp = session.runtime_config.mcp.as_ref().expect("the servers");
            let runtime_members = [
                ("enabled", mcp.enabled.is_some()),
                ("servers", mcp.servers.is_some()),
                (
                    "trustedOfficialCuaServerNames",
                    mcp.trusted_official_cua_server_names.is_some(),
                ),
            ];
            let mut after = told_servers(&session, used, &place);
            after["runtimeMembers"] = json!(
                runtime_members
                    .iter()
                    .filter_map(|(name, is_there)| is_there.then_some(name))
                    .collect::<Vec<_>>()
            );
            let mut got = json!({
                "browserUse": plugins.plugin_runtime_features.browser_use,
                "before": before,
                "after": after,
                "broker": match (given, owned) {
                    (Some(given), None) if is_same(given) => json!("given"),
                    (_, Some(owned)) if is_same(owned) => json!("owned"),
                    (_, None) if used.is_none() => Value::Null,
                    _ => json!("another"),
                },
            });
            if case == "owned" {
                got["exchange"] = json!(list_browsers(owned.expect("a broker")));
            }
            if row["fails"] == true {
                let path = owned.map(|owned| owned.socket_path.clone());
                *events.1.lock().expect("the watched file") = path.clone();
                let error = std::io::Error::other("the start fails here");
                fail_zcode_app_startup(&opening, &made, &error);
                got["closed"] = json!({
                    "givenCloses": given.map(|given| {
                        usize::from(!Path::new(&given.socket_path).exists())
                    }),
                    "socketAtTheLog": events.0.lock().expect("the events").0.last().expect("one")[5],
                    "socketAfter": path.map(|path| Path::new(&path).exists()),
                    "unhandled": [],
                });
            }
            let seen = events.0.lock().expect("the events").0[told..].to_vec();
            let seen = seen.into_iter().map(|event| {
                if event[0] == "clock" {
                    return event;
                }
                let mut error = event[4].as_str().map(str::to_string);
                if let (Some(text), Some(used)) = (&mut error, used) {
                    *text = text.replace(&used.socket_path, "SOCKET");
                }
                json!([event[0], event[2], error, event[3]])
            });
            got["events"] = Value::Array(seen.collect());
            let mut want = row.clone();
            if case == "fails-with-an-owned-broker-that-cannot-listen" {
                // The port binds before the range ends, the original on a later turn of its loop.
                let events = want["events"].as_array_mut().expect("the events");
                events.rotate_right(1);
            }
            asked += 1;
            for (member, got) in got.as_object().expect("members") {
                if want[member] != *got {
                    wrong.push(format!("{case}: {member}"));
                }
            }
        }
        let first = &wrong[..wrong.len().min(5)];
        assert!(wrong.is_empty(), "{} in {asked}: {first:?}", wrong.len());
        assert_eq!(asked, 20);
    }

    /// lanes/t23/app_runtime_config_probe.out: lines 304 to 312 of the original in 14 cases,
    /// recorded under node v26.15.0 (24.14.0 is not measured).
    #[test]
    fn the_runtime_configuration_of_the_app_is_told_as_in_the_original() {
        let _one_at_a_time = switches_lock();
        let record = include_str!("../../../../lanes/t23/app_runtime_config_probe.out");
        let (mut asked, mut wrong) = (0, Vec::new());
        for line in record.lines() {
            let row: Value = serde_json::from_str(line).expect("a row");
            let case = row["case"].as_str().expect("a case").to_string();
            let place = scratch(&format!("app-runtime-config-{case}"));
            write_files(Path::new(&place), &row["files"]);
            let events = Events::default();
            let mut options = opening_options(
                &json!({ "options": {
                    "sessionId": "sess_a",
                    "traceContext": {
                        "traceId": "trace_a", "spanId": "span_a", "sessionId": "sess_a",
                    },
                    "env": {},
                    "userConfigPath": format!("{place}/user/config.json"),
                    "runtimeConfig": { "workingDirectory": "/w/Project One" },
                }}),
                &events,
            );
            let given = &row["options"]["runtimeConfig"];
            let config = options.runtime_config.as_mut().expect("the configuration");
            config.mode = read(&given["mode"]);
            config.model_selection = read(&given["modelSelection"]);
            config.mcp = given.get("mcp").map(|mcp| AgentRuntimeMcpConfig {
                servers: read(&mcp["servers"]),
                ..AgentRuntimeMcpConfig::default()
            });
            config.memory = given.get("memory").map(|memory| MemoryRuntimeConfig {
                enabled: read(&memory["enabled"]),
                extraction_enabled: read(&memory["extractionEnabled"]),
                use_: read(&memory["use"]),
                workspace_identity: read(&memory["workspaceIdentity"]),
                ..MemoryRuntimeConfig::default()
            });
            config.mid_conversation_system =
                given
                    .get("midConversationSystem")
                    .map(|config| MidConversationSystemConfig {
                        mode: read(&config["mode"]),
                    });
            options.session_store = Some(Arc::new(GivenStore {
                keeps_settings: false,
                answer: Value::Null,
                events: events.clone(),
            }));
            let host = plugins_host(&place);
            let process = ZCodeAppProcess {
                env: &EnvRecord::new(),
                home: &host.home,
                intl_locale: Some("en-US"),
                startup_clock: events.stepped_clock(),
            };
            let opening = open_zcode_app(&options, &process);
            let storage = resolve_zcode_app_storage(&options, &process, &opening.config_result);
            let plugins = load_zcode_app_plugins(&options, &host, &opening, &storage);
            let plugins = plugins.expect("the plugins");
            let session = open_zcode_app_session(&options, &process, &opening, &storage, &plugins);
            let mut session = session.expect("the session");
            let had = session.runtime_config.plugin_reference_catalog.is_some();
            let told = events.0.lock().expect("the events").0.len();
            let catalog = complete_zcode_app_runtime_config(&opening, &plugins, &mut session);
            let seen = events.0.lock().expect("the events").0[told..].to_vec();
            let seen = seen.into_iter().map(|event| match event[0].as_str() {
                Some("clock") => event,
                _ => json!([event[0], event[2], event[3]]),
            });
            let got = json!({
                "had": had,
                "same": session.runtime_config.plugin_reference_catalog.as_ref() == Some(&catalog),
                "catalog": catalog,
                "events": seen.collect::<Vec<_>>(),
            });
            let got: Value = serde_json::from_str(&got.to_string().replace(&place, "SCRATCH"))
                .expect("the answer is JSON");
            asked += 1;
            for (member, got) in got.as_object().expect("members") {
                if row[member] != *got {
                    wrong.push(format!("{case}: {member}"));
                }
            }
        }
        let first = &wrong[..wrong.len().min(5)];
        assert!(wrong.is_empty(), "{} in {asked}: {first:?}", wrong.len());
        assert_eq!(asked, 14);
    }

    fn adapter(env: EnvRecord) -> AiSdkModelAdapter {
        let execution_config = create_runtime_ai_sdk_model_execution_config(
            &env,
            &RuntimeExecutionConfigOptions {
                app_version: Some("0.0.0".into()),
                endpoint_routing_port: None,
                network: None,
                source_title: None,
                argv: Vec::new(),
                platform: RuntimePlatformFacts {
                    platform: "linux".into(),
                    arch: "x64".into(),
                    os_release: None,
                },
                locale: None,
                time_zone: None,
            },
        )
        .expect("the execution config builds");
        create_model_adapter(CreateModelAdapterOptions {
            env: Some(env),
            logger: None,
            model_io_dir: None,
            model_io_full_retention_enabled: None,
            stream_idle_timeout_ms: None,
            status_sink: None,
            execution_config,
        })
    }

    /// Configuration, registry, model factory and runtime, assembled the way `createZCodeApp`
    /// assembles them; nothing contacts the provider (no request is made).
    #[test]
    fn the_runtime_is_constructed_from_the_assembled_deps() {
        let options = options(true);
        let working_directory = scratch("create-app");
        let config_result = Arc::new(create_config(&ConfigFactoryOptions {
            skip_user_config: true,
            working_directory: Some(working_directory.clone()),
            home: scratch("create-app-home"),
            ..ConfigFactoryOptions::default()
        }));
        let resolved = resolve_app_runtime_config(ResolveAppRuntimeConfigInput {
            cli_storage_root: scratch("create-app-cli"),
            config_result: &config_result,
            options: &options,
            persisted_mode: None,
            built_in_mcp_servers: None,
            built_in_subagent_model_selection_overrides: None,
            plugin_hooks: None,
            plugin_mcp_servers: None,
            plugin_runtime_features: None,
            subagent_output_root_dir: scratch("create-app-subagents"),
            subagent_profiles: None,
            storage_root: None,
            working_directory: working_directory.clone(),
            workspace_identity: None,
        })
        .expect("the runtime config resolves");
        let model_runtime = ApiProviderModelRuntime::new(ApiProviderModelRuntimeOptions {
            registry: options.provider_registry.clone(),
            model_adapter: Arc::new(adapter(EnvRecord::new())),
        });
        let model_factory = model_runtime.model_factory();
        let selection = resolved
            .runtime_config
            .model_selection
            .clone()
            .expect("the registry fallback selected a model");
        let before_start = model_factory(RuntimeModelFactoryInput {
            selection: selection.clone(),
            request_dependencies: None,
        });
        assert!(before_start.is_err(), "the factory refuses before start()");
        model_runtime.start();
        let model = model_factory(RuntimeModelFactoryInput {
            selection,
            request_dependencies: None,
        })
        .expect("the factory creates the model");
        assert_eq!(model.model_id().as_str(), "m1");
        let runtime = create_agent_runtime(&CreateAgentRuntimeInput {
            session_id: "ses_t17".to_string(),
            runtime_config: resolved.runtime_config,
            options: options.clone(),
            config_result,
            session_store: None,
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
            model_factory,
            model_io_dir: None,
            permission_service: None,
            app_version: Some("0.0.0".into()),
            trace_context: serde_json::from_value(serde_json::json!({"traceId": "trace_t17"}))
                .expect("a trace context"),
            home_directory: Some(scratch("create-app-home")),
            extra_resolved_skill_roots: Vec::new(),
            disabled_skill_paths: Vec::new(),
        });
        assert!(runtime.is_ok(), "the runtime constructs");
        model_runtime.dispose();
    }
}
