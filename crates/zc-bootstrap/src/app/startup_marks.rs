//! Port of `apps/zcode-cli/packages/bootstrap/src/app/startup-marks.ts` (176 lines): the plugins
//! of a start and the lines the start of the app writes into the log.
//!
//! Differences from the TypeScript:
//! - `resolveStartupPlugins` takes the [`ZCodePluginsHost`] of plugins.rs for what the original
//!   reads from its process: the environment when none is given, the working directory relative
//!   paths are resolved against, and the bundled plugins (none in this build).
//! - The set of suppressed bundled plugins is not handed to `resolve_official_plugin_roots`: the
//!   original never reads it there (see bundled_plugins.rs).
//! - A mode that is absent is left out of the context, as JSON leaves out `undefined`.
//!
//! Rows: lanes/t23/startup_marks_probe.out, kinds `marks`, `config` and `plugins`.

use serde_json::{Map, Value, json};
use zc_adapters::config::config_factory::ConfigResult;
use zc_adapters::plugins::index::discover_node_plugins_sync;
use zc_adapters::plugins::source_errors::PluginError;
use zc_contracts::JsRecord;
use zc_contracts::hooks::index::HookEventMatchers;
use zc_contracts::interfaces::mcp_port::McpServerConfig;
use zc_contracts::logging::logger::{LogContext, Logger};
use zc_contracts::plugins::index::{PluginDiscoverRequest, PluginLoadOutcome};
use zc_core::runtime::types::AgentRuntimeConfig;
use zc_rt::CancelToken;
use zc_shared::runtime_env::EnvRecord;

use super::bundled_plugins::{OfficialPluginRootsInput, resolve_official_plugin_roots};
use super::official_plugin_definitions::default_enabled_official_plugin_ids;
use super::paths::get_plugin_storage_root;
use super::types::ZCodeAppOptions;
use super::visualize_skill_gate::filter_visualize_skill_roots;
use crate::plugins::ZCodePluginsHost;
use crate::startup_logging::{StartupTimer, StartupTimerLogOptions};

/// The input of [`resolve_startup_plugins`].
pub struct ResolveStartupPluginsInput<'a> {
    pub cli_storage_root: &'a str,
    pub config_result: &'a ConfigResult,
    /// The host's environment when absent.
    pub env: Option<&'a EnvRecord>,
    pub logger: Option<&'a dyn Logger>,
    /// Read: `official_plugin_roots`, `plugin_storage_root`, `include_visualize`.
    pub options: &'a ZCodeAppOptions,
    pub startup_timer: &'a StartupTimer,
    pub working_directory: &'a str,
}

/// `resolveStartupPlugins`: loads the plugins the app starts with and marks the stage.
pub fn resolve_startup_plugins(
    input: &ResolveStartupPluginsInput<'_>,
    host: &ZCodePluginsHost,
) -> Result<PluginLoadOutcome, PluginError> {
    let plugin_storage_root = input
        .options
        .plugin_storage_root
        .clone()
        .unwrap_or_else(|| get_plugin_storage_root(input.cli_storage_root));
    let roots = OfficialPluginRootsInput {
        extra_roots: input
            .options
            .official_plugin_roots
            .as_deref()
            .unwrap_or_default(),
        logger: input.logger,
        storage_root: &plugin_storage_root,
    };
    let roots = resolve_official_plugin_roots(&roots, &host.bundled)
        .map_err(|error| PluginError::new(error.message))?;
    let env = input.env.unwrap_or(&host.marketplaces.env).iter();
    let env = env.map(|(name, value)| (name.clone(), Some(value.clone())));
    let request = PluginDiscoverRequest {
        config: input.config_result.config.plugins.clone(),
        env: Some(env.collect()),
        // Only the caller of the loader can turn the official plugins on that are on by default.
        // The commands do (plugins.rs) and the app must too: otherwise `polybius plugins list`
        // shows skill-creator as on and `/skill skill-creator` finds nothing.
        official_plugins_enabled_by_default: Some(
            default_enabled_official_plugin_ids().into_iter().collect(),
        ),
        official_plugin_roots: Some(roots),
        storage_root: plugin_storage_root.clone(),
        trace: None,
        working_directory: input.working_directory.to_string(),
    };
    let mut outcome =
        discover_node_plugins_sync(&request, &host.marketplaces.cwd, &CancelToken::new())?;
    let include_visualize = input.options.include_visualize.unwrap_or(false);
    outcome.skill_roots = filter_visualize_skill_roots(&outcome.skill_roots, include_visualize);
    let enabled = outcome.plugins.iter().filter(|plugin| plugin.enabled);
    input.startup_timer.mark(
        "ZCode plugins resolved",
        StartupTimerLogOptions {
            context: context_of(json!({
                "commandRootCount": outcome.command_roots.len(),
                "diagnosticCount": outcome.diagnostics.len(),
                "enabledPluginCount": enabled.count(),
                "hookCount": count_hooks(&outcome.hooks),
                "mcpServerCount": outcome.mcp_servers.len(),
                "pluginCount": outcome.plugins.len(),
                "pluginStorageRoot": plugin_storage_root,
                "skillRootCount": outcome.skill_roots.len(),
            })),
            event: "bootstrap.app.startup.plugins.completed",
            stage: "resolve_plugins",
        },
    );
    Ok(outcome)
}

/// The hooks of every matcher of every event.
fn count_hooks(hooks: &HookEventMatchers) -> usize {
    [
        &hooks.session_start,
        &hooks.user_prompt_submit,
        &hooks.pre_tool_use,
        &hooks.permission_request,
        &hooks.post_tool_use,
        &hooks.post_tool_use_failure,
        &hooks.stop,
    ]
    .into_iter()
    .flatten()
    .flatten()
    .map(|matcher| matcher.hooks.len())
    .sum()
}

/// A context of keys that `LogContext` does not name.
fn context_of(value: Value) -> Option<LogContext> {
    let extra = match value {
        Value::Object(extra) => extra,
        _ => Map::new(),
    };
    Some(LogContext {
        extra,
        ..LogContext::default()
    })
}

/// `startAppStartup`.
pub fn start_app_startup(
    has_injected_model_adapter: bool,
    resume: bool,
    startup_timer: &StartupTimer,
) {
    startup_timer.start(
        "ZCode app startup started",
        StartupTimerLogOptions {
            context: context_of(json!({
                "hasInjectedModelAdapter": has_injected_model_adapter,
                "resume": resume,
            })),
            event: "bootstrap.app.startup.started",
            stage: "start",
        },
    );
}

/// `markConfigurationLoaded`.
pub fn mark_configuration_loaded(config_result: &ConfigResult, startup_timer: &StartupTimer) {
    startup_timer.mark(
        "ZCode app configuration loaded",
        StartupTimerLogOptions {
            context: context_of(json!({
                "configSourceEnv": config_result.sources.env,
                "configSourceProject": config_result.sources.project.loaded,
                "configSourceUser": config_result.sources.user.loaded,
            })),
            event: "bootstrap.app.startup.config.completed",
            stage: "load_config",
        },
    );
}

/// The input of [`mark_storage_adapters_initialized`].
pub struct StorageAdaptersMark<'a> {
    pub cli_storage_root: &'a str,
    pub has_injected_artifact_store: bool,
    pub has_injected_session_store: bool,
    pub storage_root: &'a str,
}

/// `markStorageAdaptersInitialized`.
pub fn mark_storage_adapters_initialized(
    input: &StorageAdaptersMark<'_>,
    startup_timer: &StartupTimer,
) {
    startup_timer.mark(
        "ZCode storage adapters initialized",
        StartupTimerLogOptions {
            context: context_of(json!({
                "hasInjectedArtifactStore": input.has_injected_artifact_store,
                "hasInjectedSessionStore": input.has_injected_session_store,
                "cliStorageRoot": input.cli_storage_root,
                "storageRoot": input.storage_root,
            })),
            event: "bootstrap.app.startup.storage.completed",
            stage: "initialize_storage",
        },
    );
}

/// The input of [`mark_mcp_adapter_initialized`].
pub struct McpAdapterMark<'a> {
    pub configured_mcp_servers: &'a JsRecord<McpServerConfig>,
    pub has_injected_mcp_port: bool,
    pub mcp_enabled: bool,
    pub trusted_mcp_server_count: usize,
}

/// `markMcpAdapterInitialized`.
pub fn mark_mcp_adapter_initialized(input: &McpAdapterMark<'_>, startup_timer: &StartupTimer) {
    startup_timer.mark(
        "ZCode MCP adapter initialized",
        StartupTimerLogOptions {
            context: context_of(json!({
                "hasInjectedMcpPort": input.has_injected_mcp_port,
                "mcpEnabled": input.mcp_enabled,
                "mcpServerCount": input.configured_mcp_servers.len(),
                "trustedMcpServerCount": input.trusted_mcp_server_count,
            })),
            event: "bootstrap.app.startup.mcp.completed",
            stage: "initialize_mcp",
        },
    );
}

/// `markRuntimeConstructed`.
pub fn mark_runtime_constructed(
    has_injected_model_adapter: bool,
    session_id: &str,
    startup_timer: &StartupTimer,
) {
    let context = context_of(json!({ "hasInjectedModelAdapter": has_injected_model_adapter }));
    startup_timer.mark(
        "ZCode runtime constructed",
        StartupTimerLogOptions {
            context: context.map(|context| LogContext {
                session_id: Some(session_id.to_string()),
                ..context
            }),
            event: "bootstrap.app.startup.runtime.completed",
            stage: "create_runtime",
        },
    );
}

/// `completeAppStartup`.
pub fn complete_app_startup(
    session_id: &str,
    working_directory: &str,
    startup_timer: &StartupTimer,
) {
    let context = context_of(json!({ "workingDirectory": working_directory }));
    startup_timer.complete(
        "ZCode app startup completed",
        StartupTimerLogOptions {
            context: context.map(|context| LogContext {
                session_id: Some(session_id.to_string()),
                ..context
            }),
            event: "bootstrap.app.startup.completed",
            stage: "total",
        },
    );
}

/// `debugRuntimeConfigResolved`.
pub fn debug_runtime_config_resolved(
    config_result: &ConfigResult,
    logger: &dyn Logger,
    runtime_config: &AgentRuntimeConfig,
) {
    let permission = &config_result.config.permission;
    let mut extra = Map::new();
    if let Some(mode) = &runtime_config.mode {
        extra.insert("mode".to_string(), json!(mode));
    }
    for (key, value) in [
        (
            "permissionAllowedToolCount",
            json!(permission.allowed_tools.len()),
        ),
        (
            "permissionDisallowedToolCount",
            json!(permission.disallowed_tools.len()),
        ),
        ("permissionSourceEnv", json!(config_result.sources.env)),
        (
            "permissionSourceUserConfig",
            json!(config_result.sources.user.loaded),
        ),
    ] {
        extra.insert(key.to_string(), value);
    }
    let context = LogContext {
        module: Some("bootstrap".to_string()),
        extra,
        ..LogContext::default()
    };
    logger.debug("Runtime config resolved", Some(&context));
}

#[cfg(test)]
mod tests {
    use std::path::Path;
    use std::sync::Arc;

    use zc_adapters::config::config_factory::{ConfigFactoryOptions, create_config};
    use zc_shared::project_names::PROJECT_DIR_NAME;

    use super::*;
    use crate::app::official_plugin_cache_fs::probe::scratch;
    use crate::plugins::tests::{mask, outcome_json, plugins_host, write_files};
    use crate::startup_logging::tests::{Recorder, assert_events, marks_timer, rows};

    /// The row with the name of the project's directory.
    fn named(row: &Value) -> Value {
        let text = row.to_string().replace("PROJECTDIR", PROJECT_DIR_NAME);
        serde_json::from_str(&text).expect("a row")
    }

    fn config_of(root: &str, row: &Value) -> ConfigResult {
        let env = row.get("env").and_then(Value::as_object);
        create_config(&ConfigFactoryOptions {
            env: env
                .into_iter()
                .flatten()
                .map(|(name, value)| (name.clone(), value.as_str().expect("a text").to_string()))
                .collect(),
            user_config_path: Some(format!("{root}/user/config.json")),
            project_config_path: (row["project"] == true).then(|| format!("{root}/own.json")),
            working_directory: Some(format!("{root}/work")),
            home: format!("{root}/home"),
            ..ConfigFactoryOptions::default()
        })
    }

    /// The recorded events with the directory of the case masked.
    fn masked(recorder: &Recorder, root: &str) -> Vec<Value> {
        let events = json!(*recorder.0.lock().expect("the events")).to_string();
        serde_json::from_str(&mask(&events, root)).expect("events")
    }

    #[test]
    fn the_marks_write_the_lines_of_the_original() {
        for row in rows("marks", 8) {
            let recorder = Arc::new(Recorder::default());
            let timer = marks_timer(recorder.clone());
            let input = &row["input"];
            let flag = |key: &str| input[key].as_bool().expect("a flag");
            let text = |key: &str| input[key].as_str().expect("a text");
            match row["call"].as_str() {
                Some("startAppStartup") => {
                    start_app_startup(flag("hasInjectedModelAdapter"), flag("resume"), &timer);
                }
                Some("markStorageAdaptersInitialized") => mark_storage_adapters_initialized(
                    &StorageAdaptersMark {
                        cli_storage_root: text("cliStorageRoot"),
                        has_injected_artifact_store: flag("hasInjectedArtifactStore"),
                        has_injected_session_store: flag("hasInjectedSessionStore"),
                        storage_root: text("storageRoot"),
                    },
                    &timer,
                ),
                Some("markMcpAdapterInitialized") => mark_mcp_adapter_initialized(
                    &McpAdapterMark {
                        configured_mcp_servers: &serde_json::from_value(
                            input["configuredMcpServers"].clone(),
                        )
                        .expect("servers"),
                        has_injected_mcp_port: flag("hasInjectedMcpPort"),
                        mcp_enabled: flag("mcpEnabled"),
                        trusted_mcp_server_count: input["trustedMcpServerCount"]
                            .as_u64()
                            .expect("a count")
                            as usize,
                    },
                    &timer,
                ),
                Some("markRuntimeConstructed") => mark_runtime_constructed(
                    flag("hasInjectedModelAdapter"),
                    text("sessionId"),
                    &timer,
                ),
                Some("completeAppStartup") => {
                    complete_app_startup(text("sessionId"), text("workingDirectory"), &timer);
                }
                other => panic!("{other:?}"),
            }
            assert_events(&recorder.0.lock().expect("the events"), &row);
        }
    }

    #[test]
    fn the_configuration_is_described_as_in_the_original() {
        let scratch = scratch("startup-config");
        for row in rows("config", 8) {
            let row = named(&row);
            let root = scratch.join(row["case"].as_str().expect("a name"));
            write_files(&root, &row["files"]);
            let root = root.display().to_string();
            let config_result = config_of(&root, &row);
            let recorder = Arc::new(Recorder::default());
            mark_configuration_loaded(&config_result, &marks_timer(recorder.clone()));
            let runtime_config = AgentRuntimeConfig {
                mode: Some(serde_json::from_value(row["mode"].clone()).expect("a mode")),
                ..AgentRuntimeConfig::default()
            };
            debug_runtime_config_resolved(&config_result, recorder.as_ref(), &runtime_config);
            assert_events(&masked(&recorder, &root), &row);
        }
    }

    #[test]
    fn the_plugins_of_the_start_are_those_of_the_original() {
        let scratch = scratch("startup-plugins");
        for row in rows("plugins", 14) {
            let row = named(&row);
            let root = scratch.join(row["case"].as_str().expect("a name"));
            write_files(Path::new(&root), &row["files"]);
            let root = root.display().to_string();
            let given = row["options"].to_string().replace("SCRATCH", &root);
            let given: Value = serde_json::from_str(&given).expect("options");
            let mut options = crate::app::runtime_config::tests::options(false);
            options.official_plugin_roots = given
                .get("officialPluginRoots")
                .map(|roots| serde_json::from_value(roots.clone()).expect("roots"));
            options.plugin_storage_root = given
                .get("pluginStorageRoot")
                .and_then(Value::as_str)
                .map(str::to_string);
            options.include_visualize = given.get("includeVisualize").and_then(Value::as_bool);
            let recorder = Arc::new(Recorder::default());
            let timer = marks_timer(recorder.clone());
            let outcome = resolve_startup_plugins(
                &ResolveStartupPluginsInput {
                    cli_storage_root: &format!("{root}/store/cli"),
                    config_result: &config_of(&root, &row),
                    env: Some(&EnvRecord::default()),
                    logger: Some(recorder.as_ref()),
                    options: &options,
                    startup_timer: &timer,
                    working_directory: &format!("{root}/work"),
                },
                &plugins_host(&root),
            );
            let outcome = outcome_json(outcome.expect("the plugins")).to_string();
            let outcome: Value = serde_json::from_str(&mask(&outcome, &root)).expect("an outcome");
            assert_eq!(outcome, row["value"], "{}", row["case"]);
            assert_events(&masked(&recorder, &root), &row);
        }
    }
}
