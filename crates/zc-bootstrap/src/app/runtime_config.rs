//! Port of `apps/zcode-cli/packages/bootstrap/src/app/runtime-config.ts` (300 lines): the
//! runtime configuration the app builds from its options and the merged configuration.
//!
//! Differences from the TypeScript:
//! - The input object is [`ResolveAppRuntimeConfigInput`]; the plugin hooks
//!   (`Partial<Record<HookEventName, HookMatcherConfig[]>>`) are a [`HookEventMatchers`], so
//!   they are walked in the event order of that struct, not in insertion order.
//! - `process.env` is `options.env`.
//! - A selection error of the registry (the original throws) is returned.
//! - Sets are `BTreeSet` where only membership is read; `trustedOfficialCuaServerNames` keeps
//!   the original's insertion order.
//! - `runtimeConfigLogContext` returns a JSON object with the original's keys in its order
//!   (`undefined` values left out, as `JSON.stringify` does).

use std::collections::BTreeSet;

use serde_json::{Map, Value};
use zc_adapters::config::config_factory::ConfigResult;
use zc_contracts::config::index::ModelAnomalyGuardConfigPatch;
use zc_contracts::hooks::index::{
    HookConfig, HookConfigSource, HookConfigSourceKind, HookEventMatchers, HookEventName,
    HookMatcherConfig, HooksRuntimeConfig,
};
use zc_contracts::interfaces::context_source_port::UserInstructionsOptions;
use zc_contracts::interfaces::mcp_port::McpServerConfig;
use zc_contracts::interfaces::session_port::CollaborationMode;
use zc_contracts::interfaces::shared::JsRecord;
use zc_core::runtime::types::{
    AgentRuntimeConfig, AgentRuntimeMcpConfig, AgentRuntimeSubagentsConfig, MemoryRuntimeConfig,
    RuntimeError, RuntimeFeatures, TitleGenerationConfig, ToolConcurrencyConfig,
};
use zc_core::tool::bash_timeout_policy::resolve_bash_timeout_policy;
use zc_provider::model_selection_config::{
    InitialModelSelectionResolution, ResolveInitialModelSelectionInput,
    resolve_initial_model_selection,
};
use zc_shared::node::gen_ui_paths::GEN_UI_OUTPUT_ROOT_ENV;
use zc_shared::subagent_profile::AgentProfile;
use zc_shared::subagent_runtime_config::BuiltInModelSelectionOverrides;

use super::embedded_search_backend::resolve_default_embedded_search_backend;
use super::paths::get_project_memory_root;
use super::provider_registry_selection::{
    ResolvedRegistrySelection, resolve_registry_owned_model_selection,
};
use super::types::ZCodeAppOptions;
use crate::mcp_config::{omit_mcp_servers, resolve_trusted_official_cua_server_names};

/// `ResolvedAppRuntimeConfig`.
#[derive(Debug, Clone)]
pub struct ResolvedAppRuntimeConfig {
    /// `configuredMcpServers`.
    pub configured_mcp_servers: JsRecord<McpServerConfig>,
    /// `runtimeConfig`.
    pub runtime_config: AgentRuntimeConfig,
    /// `untrustedProjectMcpServers`.
    pub untrusted_project_mcp_servers: BTreeSet<String>,
}

/// `ResolvedInitialRegistrySelection`. The original also carries `selectionOptions` (a copy of
/// the selection's options); nothing reads it, so it is not kept.
struct ResolvedInitialRegistrySelection {
    resolved: ResolvedRegistrySelection,
}

/// The input of [`resolve_app_runtime_config`].
#[derive(Clone)]
pub struct ResolveAppRuntimeConfigInput<'a> {
    /// `cliStorageRoot`.
    pub cli_storage_root: String,
    /// `configResult`.
    pub config_result: &'a ConfigResult,
    /// `options`.
    pub options: &'a ZCodeAppOptions,
    /// `persistedMode`.
    pub persisted_mode: Option<CollaborationMode>,
    /// `builtInMcpServers`.
    pub built_in_mcp_servers: Option<JsRecord<McpServerConfig>>,
    /// `builtInSubagentModelSelectionOverrides`.
    pub built_in_subagent_model_selection_overrides: Option<BuiltInModelSelectionOverrides>,
    /// `pluginHooks`.
    pub plugin_hooks: Option<HookEventMatchers>,
    /// `pluginMcpServers`.
    pub plugin_mcp_servers: Option<JsRecord<McpServerConfig>>,
    /// `pluginRuntimeFeatures`.
    pub plugin_runtime_features: Option<RuntimeFeatures>,
    /// `subagentOutputRootDir`.
    pub subagent_output_root_dir: String,
    /// `subagentProfiles`.
    pub subagent_profiles: Option<Vec<AgentProfile>>,
    /// `storageRoot`.
    pub storage_root: Option<String>,
    /// `workingDirectory`.
    pub working_directory: String,
    /// `workspaceIdentity`.
    pub workspace_identity: Option<String>,
}

const HOOK_EVENT_NAMES: [HookEventName; 7] = [
    HookEventName::SessionStart,
    HookEventName::UserPromptSubmit,
    HookEventName::PreToolUse,
    HookEventName::PermissionRequest,
    HookEventName::PostToolUse,
    HookEventName::PostToolUseFailure,
    HookEventName::Stop,
];

/// The workspace has two Rust types of the one TypeScript `McpServerConfig`
/// (`zc_contracts::interfaces::mcp_port` for the configuration, `zc_shared::mcp` for the
/// runtime config); a record moves between them through its JSON form.
fn convert_mcp_servers<A: serde::Serialize, B: serde::de::DeserializeOwned>(
    servers: JsRecord<A>,
) -> Result<JsRecord<B>, RuntimeError> {
    servers
        .into_iter()
        .map(|(name, server)| {
            serde_json::to_value(&server)
                .and_then(serde_json::from_value)
                .map(|server| (name, server))
                .map_err(|error| RuntimeError::new(error.to_string()))
        })
        .collect()
}

fn non_negative(value: i64) -> Option<u64> {
    u64::try_from(value).ok()
}

/// `resolveAppRuntimeConfig(input)`.
pub fn resolve_app_runtime_config(
    input: ResolveAppRuntimeConfigInput<'_>,
) -> Result<ResolvedAppRuntimeConfig, RuntimeError> {
    let options = input.options;
    let config = &input.config_result.config;
    let requested = options.runtime_config.clone().unwrap_or_default();
    let working_directory = input.working_directory.clone();
    let user_instructions =
        requested
            .user_instructions
            .clone()
            .unwrap_or_else(|| UserInstructionsOptions {
                working_directory: working_directory.clone(),
                project_root: None,
                priority_files: None,
                max_bytes: None,
            });
    let registry_selection = resolve_initial_registry_selection(options)?;
    // Restoring history is not starting execution: a stale or missing selection stays unbound
    // and is never completed with the configured default.
    let registry_selected = registry_selection
        .as_ref()
        .map(|selection| selection.resolved.selection.clone());
    let initial_model_selection = if options.resume == Some(true) {
        registry_selected
    } else {
        requested.model_selection.clone().or(registry_selected)
    };
    // A blank session is created first and the selection of this submission applied after;
    // forcing an initial default would make creation fail for users without a configured
    // default. An unbound runtime may exist; execution still checks the complete selection in
    // admission and the model factory, never silently picking the registry's first entry here.
    let title_generation = requested.title_generation.clone().map(|requested_title| {
        // The title sidecar's 15 s default times out on slow models and proxy chains; the
        // entry layer fills 60 s. An empty titleGeneration enables the default title
        // generation whose model follows the session's current model.
        TitleGenerationConfig {
            timeout_ms: Some(requested_title.timeout_ms.unwrap_or(60_000)),
            ..requested_title
        }
    });
    // The mcp.servers of a protocol session/create carry only the user configuration of the
    // UI MCP settings, not plugin MCPs. Built-in host servers merge last and keep their
    // identity, so that no user or third party can hijack mcp__node_repl__* with a server of
    // the same name; a plain plugin MCP may still be overridden by explicit user config.
    let plugin_mcp_servers = input.plugin_mcp_servers.clone().unwrap_or_default();
    let mut configured_mcp_servers = plugin_mcp_servers.clone();
    let requested_servers = match requested.mcp.as_ref().and_then(|mcp| mcp.servers.clone()) {
        Some(servers) => convert_mcp_servers(servers)?,
        None => config.mcp.servers.clone(),
    };
    for (name, server) in requested_servers {
        configured_mcp_servers.insert(name, server);
    }
    for (name, server) in input.built_in_mcp_servers.clone().unwrap_or_default() {
        configured_mcp_servers.insert(name, server);
    }
    let trusted_official_cua_server_names =
        resolve_trusted_official_cua_server_names(&configured_mcp_servers, &plugin_mcp_servers);
    let mut cua_bridge_server_names: BTreeSet<String> =
        trusted_official_cua_server_names.iter().cloned().collect();
    if input
        .plugin_runtime_features
        .as_ref()
        .and_then(|features| features.computer_use)
        == Some(true)
        && configured_mcp_servers.contains_key("node_repl")
    {
        // node_repl needs broker injection but is not a CUA MCP server. Injection
        // eligibility and the official CUA image authority stay apart; adding it to
        // trustedOfficialCuaServerNames would send every generic node_repl result into the
        // exact-raster gate and break browser screenshots and console logs.
        cua_bridge_server_names.insert("node_repl".to_string());
    }
    // Product decision: workspace MCP works out of the box; project-scoped MCP is trusted
    // by default and connects automatically.
    let untrusted_project_mcp_servers: BTreeSet<String> = BTreeSet::new();
    let auto_connect_mcp_servers = omit_mcp_servers(
        &configured_mcp_servers,
        &untrusted_project_mcp_servers,
        &cua_bridge_server_names,
        &options.env,
    );
    let requested_subagents = requested.subagents.clone().unwrap_or_default();
    let runtime_built_in_model_selection_overrides = requested_subagents
        .built_in_model_selection_overrides
        .clone()
        .unwrap_or_default();
    let base_overrides = input
        .built_in_subagent_model_selection_overrides
        .clone()
        .unwrap_or_default();
    let requested_anomaly = requested.model_anomaly_guard.unwrap_or_default();
    let requested_memory = requested.memory.clone().unwrap_or_default();
    let env = &options.env;
    let runtime_config = AgentRuntimeConfig {
        gen_ui_output_root: env.get(GEN_UI_OUTPUT_ROOT_ENV).cloned(),
        bash_timeout_policy: Some(
            requested
                .bash_timeout_policy
                .unwrap_or_else(|| resolve_bash_timeout_policy(|name| env.get(name).cloned())),
        ),
        mode: Some(
            requested
                .mode
                .or(input.persisted_mode)
                .unwrap_or(config.permission.mode),
        ),
        model_selection: initial_model_selection,
        // Only the explicit session tool surface is accepted (ZCode Protocol session/create or
        // CLI --allowed-tools/--disallowed-tools). config.permission.allowedTools is never a
        // fallback: that key means "approval-free list", and projecting it onto the
        // registration surface would drop every other tool for old configurations.
        tool_allowlist: requested.tool_allowlist.clone(),
        tool_disallowlist: requested.tool_disallowlist.clone(),
        embedded_search_backend: Some(
            requested
                .embedded_search_backend
                .clone()
                .unwrap_or_else(|| resolve_default_embedded_search_backend(env)),
        ),
        runtime_features: input.plugin_runtime_features.clone(),
        language: requested.language.clone(),
        title_generation,
        working_directory: Some(working_directory.clone()),
        additional_directories: options.additional_directories.clone(),
        user_instructions: Some(user_instructions),
        skill_metadata_budget: requested
            .skill_metadata_budget
            .or_else(|| non_negative(config.skills.metadata_budget)),
        tool_concurrency: Some(ToolConcurrencyConfig {
            max_concurrency: requested
                .tool_concurrency
                .as_ref()
                .and_then(|concurrency| concurrency.max_concurrency)
                .or_else(|| non_negative(config.tool_concurrency.max_concurrency)),
        }),
        model_anomaly_guard: Some(ModelAnomalyGuardConfigPatch {
            tool_call_warning_threshold: requested_anomaly
                .tool_call_warning_threshold
                .or(config.model_anomaly_guard.tool_call_warning_threshold),
            repeated_tool_call_warning_threshold: requested_anomaly
                .repeated_tool_call_warning_threshold
                .or(Some(
                    config
                        .model_anomaly_guard
                        .repeated_tool_call_warning_threshold,
                )),
            max_budget_warnings_per_turn: requested_anomaly.max_budget_warnings_per_turn.or(Some(
                config.model_anomaly_guard.max_budget_warnings_per_turn,
            )),
        }),
        mcp: Some(AgentRuntimeMcpConfig {
            enabled: Some(
                requested
                    .mcp
                    .as_ref()
                    .and_then(|mcp| mcp.enabled)
                    .unwrap_or(config.features.mcp),
            ),
            servers: Some(convert_mcp_servers(auto_connect_mcp_servers)?),
            trusted_official_cua_server_names: Some(trusted_official_cua_server_names),
        }),
        hooks: merge_runtime_hooks(
            match &requested.hooks {
                Some(hooks) => Some(with_hook_config_source(
                    hooks,
                    &HookConfigSource {
                        kind: HookConfigSourceKind::Internal,
                        path: None,
                    },
                )),
                None => Some(config.hooks.clone()),
            },
            input.plugin_hooks.as_ref(),
        ),
        subagents: Some(AgentRuntimeSubagentsConfig {
            enabled: Some(
                requested_subagents
                    .enabled
                    .unwrap_or(config.features.subagent),
            ),
            output_root_dir: Some(
                requested_subagents
                    .output_root_dir
                    .clone()
                    .unwrap_or_else(|| input.subagent_output_root_dir.clone()),
            ),
            built_in_model_selection_overrides: Some(BuiltInModelSelectionOverrides {
                explore: runtime_built_in_model_selection_overrides
                    .explore
                    .clone()
                    .or(base_overrides.explore),
                general_purpose: runtime_built_in_model_selection_overrides
                    .general_purpose
                    .clone()
                    .or(base_overrides.general_purpose),
            }),
            profiles: Some(
                requested_subagents
                    .profiles
                    .clone()
                    .unwrap_or_default()
                    .into_iter()
                    .chain(input.subagent_profiles.clone().unwrap_or_default())
                    .collect(),
            ),
            ..requested_subagents
        }),
        memory: Some(MemoryRuntimeConfig {
            cli_storage_root: Some(input.cli_storage_root.clone()),
            enabled: Some(requested_memory.enabled.unwrap_or(config.features.memory)),
            extraction_enabled: requested_memory.extraction_enabled,
            storage_root: input.storage_root.clone().filter(|root| !root.is_empty()),
            use_: Some(requested_memory.use_.unwrap_or(config.memory.use_)),
            workspace_identity: input
                .workspace_identity
                .as_deref()
                .map(|identity| identity.trim_matches(zc_json::number::is_js_whitespace))
                .filter(|identity| !identity.is_empty())
                .map(str::to_string),
        }),
        ..requested
    };
    Ok(ResolvedAppRuntimeConfig {
        configured_mcp_servers,
        runtime_config,
        untrusted_project_mcp_servers,
    })
}

fn with_hook_config_source(
    config: &HooksRuntimeConfig,
    source: &HookConfigSource,
) -> HooksRuntimeConfig {
    let mut events = config.events.clone();
    for event_name in HOOK_EVENT_NAMES {
        if let Some(matchers) = events.slot_mut(event_name) {
            for matcher in matchers.iter_mut() {
                for hook in matcher.hooks.iter_mut() {
                    let slot = match hook {
                        HookConfig::Command(command) => &mut command.source,
                        HookConfig::Process(process) => &mut process.source,
                    };
                    if slot.is_none() {
                        *slot = Some(source.clone());
                    }
                }
            }
        }
    }
    HooksRuntimeConfig {
        events,
        ..config.clone()
    }
}

fn resolve_initial_registry_selection(
    options: &ZCodeAppOptions,
) -> Result<Option<ResolvedInitialRegistrySelection>, RuntimeError> {
    let registry = options.provider_registry.as_ref();
    let resume = options.resume == Some(true);
    if let Some(selection) = options
        .runtime_config
        .as_ref()
        .and_then(|config| config.model_selection.as_ref())
    {
        if resume && !registry.validate_selection(selection).is_ok() {
            return Ok(None);
        }
        let resolved = resolve_registry_owned_model_selection(registry, selection, None)?;
        return Ok(resolved.map(|resolved| ResolvedInitialRegistrySelection { resolved }));
    }
    if resume {
        return Ok(None);
    }
    let view = registry.get_view();
    let initial = resolve_initial_model_selection(&ResolveInitialModelSelectionInput {
        configured_default: options.configured_default_model_selection.as_ref(),
        registry: &view,
    });
    let selection = match initial {
        InitialModelSelectionResolution::None => return Ok(None),
        InitialModelSelectionResolution::ConfiguredDefault { selection }
        | InitialModelSelectionResolution::RegistryFallback { selection } => selection,
    };
    let resolved = resolve_registry_owned_model_selection(registry, &selection, None)?;
    Ok(resolved.map(|resolved| ResolvedInitialRegistrySelection { resolved }))
}

fn merge_runtime_hooks(
    base: Option<HooksRuntimeConfig>,
    plugin_hooks: Option<&HookEventMatchers>,
) -> Option<HooksRuntimeConfig> {
    let Some(plugin_hooks) = plugin_hooks else {
        return base;
    };
    if HOOK_EVENT_NAMES.iter().all(|event| {
        plugin_hooks
            .get(*event)
            .is_none_or(|matchers| matchers.is_empty())
    }) {
        return base;
    }
    let mut merged_events = base
        .as_ref()
        .map(|base| base.events.clone())
        .unwrap_or_default();
    for event_name in HOOK_EVENT_NAMES {
        let Some(matchers) = plugin_hooks.get(event_name) else {
            continue;
        };
        if matchers.is_empty() {
            continue;
        }
        let slot = merged_events.slot_mut(event_name);
        let mut merged: Vec<HookMatcherConfig> = slot.take().unwrap_or_default();
        merged.extend(matchers.iter().cloned());
        *slot = Some(merged);
    }
    Some(HooksRuntimeConfig {
        enabled: true,
        events: merged_events,
        max_output_bytes: base.as_ref().map_or(32768, |base| base.max_output_bytes),
        timeout_ms: base.as_ref().map_or(60000, |base| base.timeout_ms),
    })
}

/// `runtimeConfigLogContext(runtimeConfig, workingDirectory)`.
pub fn runtime_config_log_context(
    runtime_config: &AgentRuntimeConfig,
    working_directory: &str,
) -> Map<String, Value> {
    let memory = runtime_config.memory.as_ref();
    let memory_root = memory
        .and_then(|memory| memory.cli_storage_root.as_deref())
        .filter(|root| !root.is_empty())
        .map(|root| {
            get_project_memory_root(
                root,
                working_directory,
                memory.and_then(|memory| memory.workspace_identity.as_deref()),
            )
        });
    let mut context = Map::new();
    let mut put = |key: &str, value: Value| {
        context.insert(key.to_string(), value);
    };
    put(
        "mcpEnabled",
        Value::Bool(runtime_config.mcp.as_ref().and_then(|mcp| mcp.enabled) != Some(false)),
    );
    put(
        "memoryEnabled",
        Value::Bool(memory.and_then(|memory| memory.enabled) != Some(false)),
    );
    put(
        "memoryExtractionEnabled",
        Value::Bool(memory.and_then(|memory| memory.extraction_enabled) != Some(false)),
    );
    if let Some(memory_root) = memory_root {
        put("memoryRoot", Value::String(memory_root));
    }
    put(
        "memoryUse",
        Value::Bool(memory.and_then(|memory| memory.use_) != Some(false)),
    );
    if let Some(mode) = runtime_config
        .mid_conversation_system
        .as_ref()
        .and_then(|mcs| serde_json::to_value(mcs.mode).ok())
        .filter(|mode| !mode.is_null())
    {
        put("mcsMode", mode);
    }
    if let Some(mode) = runtime_config.mode {
        put("mode", Value::String(mode.as_str().to_string()));
    }
    if let Some(selection) = &runtime_config.model_selection {
        put(
            "model",
            Value::String(format!("{}/{}", selection.provider_id, selection.model_id)),
        );
    }
    let features = runtime_config.runtime_features.as_ref();
    put(
        "runtimeFeatureBrowserUse",
        Value::Bool(features.and_then(|features| features.browser_use) == Some(true)),
    );
    put(
        "runtimeFeatureNodeRepl",
        Value::Bool(features.and_then(|features| features.node_repl) == Some(true)),
    );
    put(
        "workingDirectory",
        Value::String(working_directory.to_string()),
    );
    context
}

#[cfg(test)]
pub(crate) mod tests {
    use std::sync::Arc;

    use serde_json::json;
    use zc_adapters::config::config_factory::{ConfigFactoryOptions, create_config};
    use zc_provider::config::schema::{
        parse_personal_model_config_rules, parse_personal_provider_config_map,
        parse_provider_config_map, parse_zcode_builtin_model_config_rules,
    };
    use zc_provider::registry::ProviderRegistry;
    use zc_provider::resolver::{ProviderConfigResolver, ProviderConfigResolverInput};
    use zc_shared::runtime_env::EnvRecord;

    use super::*;

    /// Printed by lanes/t17/runtime_config_probe.ts (the original, 2026-12-21).
    const PINNED: [(&str, &str); 3] = [
        (
            "none",
            r#"{"mode":"build","embeddedSearchBackend":{"kind":"native-binaries","findCommand":"bfs","grepCommand":"ugrep","rgCommand":"rg"},"bashTimeoutPolicy":{"defaultTimeoutMs":120000,"maxTimeoutMs":600000},"workingDirectory":"/work","userInstructions":{"workingDirectory":"/work"},"skillMetadataBudget":20000,"toolConcurrency":{"maxConcurrency":10},"modelAnomalyGuard":{"maxBudgetWarningsPerTurn":3,"repeatedToolCallWarningThreshold":3},"mcp":{"enabled":true,"servers":{},"trustedOfficialCuaServerNames":[]},"subagents":{"enabled":true,"outputRootDir":"/subagents","builtInModelSelectionOverrides":{},"profiles":[]},"memory":{"cliStorageRoot":"/cli-root","enabled":true,"use":true},"hooksEnabled":false}"#,
        ),
        (
            "personal",
            r#"{"mode":"build","modelSelection":{"providerId":"personal:a","modelId":"m1","options":{"reasoningLevel":"high"}},"embeddedSearchBackend":{"kind":"native-binaries","findCommand":"bfs","grepCommand":"ugrep","rgCommand":"rg"},"bashTimeoutPolicy":{"defaultTimeoutMs":120000,"maxTimeoutMs":600000},"workingDirectory":"/work","userInstructions":{"workingDirectory":"/work"},"skillMetadataBudget":20000,"toolConcurrency":{"maxConcurrency":10},"modelAnomalyGuard":{"maxBudgetWarningsPerTurn":3,"repeatedToolCallWarningThreshold":3},"mcp":{"enabled":true,"servers":{},"trustedOfficialCuaServerNames":[]},"subagents":{"enabled":true,"outputRootDir":"/subagents","builtInModelSelectionOverrides":{},"profiles":[]},"memory":{"cliStorageRoot":"/cli-root","enabled":true,"use":true},"hooksEnabled":false}"#,
        ),
        (
            "project-mode",
            r#"{"mode":"edit","embeddedSearchBackend":{"kind":"native-binaries","findCommand":"bfs","grepCommand":"ugrep","rgCommand":"rg"},"bashTimeoutPolicy":{"defaultTimeoutMs":120000,"maxTimeoutMs":600000},"workingDirectory":"/work","userInstructions":{"workingDirectory":"/work"},"skillMetadataBudget":20000,"toolConcurrency":{"maxConcurrency":10},"modelAnomalyGuard":{"maxBudgetWarningsPerTurn":3,"repeatedToolCallWarningThreshold":3},"mcp":{"enabled":true,"servers":{},"trustedOfficialCuaServerNames":[]},"subagents":{"enabled":true,"outputRootDir":"/subagents","builtInModelSelectionOverrides":{},"profiles":[]},"memory":{"cliStorageRoot":"/cli-root","enabled":true,"use":true},"hooksEnabled":false}"#,
        ),
    ];

    fn registry(with_provider: bool) -> Arc<ProviderRegistry> {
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
                        "reasoningLevel": {
                            "values": ["low", "high"],
                            "map": "{'reasoning': {'effort': reasoningLevel}}"
                        },
                        "maxOutputTokens": {"max": 8192, "map": "{'max_tokens': maxOutputTokens}"}
                    }
                }
            }],
            "modelApiRules": [], "providerSiteRules": [], "templateModelRules": [],
            "builtinProviderModelRules": []
        });
        let personal = if with_provider {
            json!({"providerRules": [{
                "providerId": "personal:a", "providerName": "A",
                "config": {
                    "group": "standard-personal",
                    "access": {"type": "api-key", "apiKey": "sk-placeholder"},
                    "api": {"type": "openai-chat-completions", "baseUrl": "http://127.0.0.1:9/v1"},
                    "personalModelIds": ["m1"]
                }
            }]})
        } else {
            json!({"providerRules": []})
        };
        let resolution = ProviderConfigResolver::new()
            .resolve(&ProviderConfigResolverInput {
                zcode_builtin_providers: parse_provider_config_map(&json!([])).expect("empty map"),
                personal_providers: parse_personal_provider_config_map(&personal)
                    .expect("personal providers parse"),
                zcode_builtin_model_rules: parse_zcode_builtin_model_config_rules(&model_rules)
                    .expect("model rules parse"),
                personal_models: parse_personal_model_config_rules(
                    &json!({"providerModelRules": [], "manualProviderModelRules": []}),
                )
                .expect("personal models parse"),
                account_providers: parse_provider_config_map(&json!([])).expect("empty map"),
                ..ProviderConfigResolverInput::default()
            })
            .expect("resolution succeeds");
        Arc::new(ProviderRegistry::new(resolution.registry_providers).expect("registry builds"))
    }

    /// App options over a registry without providers or with `personal:a/m1`.
    pub(crate) fn options(with_provider: bool) -> ZCodeAppOptions {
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
            provider_registry: registry(with_provider),
            resolve_effective_model_selection: None,
            configured_default_model_selection: None,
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
            permission_broker: None,
            event_sink: None,
            env: EnvRecord::new(),
            platform: None,
            project_config_path: None,
            skip_user_config: None,
            user_config_path: None,
            ui_detected_locale: None,
            automation_port: None,
            topic_resource_port: None,
            workspace_hook_trust_enabled: None,
        }
    }

    /// The keys the probe prints, in its order.
    fn projection(config: &AgentRuntimeConfig) -> String {
        let mut out = Map::new();
        let mut put = |key: &str, value: Option<Value>| {
            if let Some(value) = value {
                out.insert(key.to_string(), value);
            }
        };
        let to = |value: &dyn erased::Ser| value.json();
        put("mode", config.mode.map(|mode| json!(mode.as_str())));
        put(
            "modelSelection",
            config.model_selection.as_ref().map(|s| to(s)),
        );
        put(
            "toolAllowlist",
            config.tool_allowlist.as_ref().map(|s| json!(s)),
        );
        put(
            "embeddedSearchBackend",
            config.embedded_search_backend.as_ref().map(|s| to(s)),
        );
        put(
            "bashTimeoutPolicy",
            config.bash_timeout_policy.map(|policy| {
                json!({
                    "defaultTimeoutMs": zc_json::number::canonical(policy.default_timeout_ms),
                    "maxTimeoutMs": zc_json::number::canonical(policy.max_timeout_ms),
                })
            }),
        );
        put(
            "workingDirectory",
            config.working_directory.as_ref().map(|s| json!(s)),
        );
        put(
            "userInstructions",
            config.user_instructions.as_ref().map(|s| to(s)),
        );
        put(
            "skillMetadataBudget",
            config.skill_metadata_budget.map(|n| json!(n)),
        );
        put(
            "toolConcurrency",
            config
                .tool_concurrency
                .as_ref()
                .map(|c| json!({"maxConcurrency": c.max_concurrency})),
        );
        // The merged object of the original takes the key order of the configuration
        // (`maxBudgetWarningsPerTurn` first); `ModelAnomalyGuardConfigPatch` of zc-contracts
        // serializes in its declaration order, so the values are printed in the original's
        // order here (see lanes/t17/STATUS.md, deviations).
        put(
            "modelAnomalyGuard",
            config.model_anomaly_guard.as_ref().map(|guard| {
                let mut map = Map::new();
                let mut set = |key: &str, value: Option<i64>| {
                    if let Some(value) = value {
                        map.insert(key.to_string(), json!(value));
                    }
                };
                set(
                    "toolCallWarningThreshold",
                    guard.tool_call_warning_threshold,
                );
                set(
                    "maxBudgetWarningsPerTurn",
                    guard.max_budget_warnings_per_turn,
                );
                set(
                    "repeatedToolCallWarningThreshold",
                    guard.repeated_tool_call_warning_threshold,
                );
                Value::Object(map)
            }),
        );
        put(
            "mcp",
            config.mcp.as_ref().map(|mcp| {
                json!({
                    "enabled": mcp.enabled,
                    "servers": mcp.servers.as_ref().map(|s| to(s)),
                    "trustedOfficialCuaServerNames": mcp.trusted_official_cua_server_names,
                })
            }),
        );
        put(
            "subagents",
            config.subagents.as_ref().map(|subagents| {
                json!({
                    "enabled": subagents.enabled,
                    "outputRootDir": subagents.output_root_dir,
                    "builtInModelSelectionOverrides":
                        subagents.built_in_model_selection_overrides.as_ref().map(|s| to(s)),
                    "profiles": subagents.profiles.as_ref().map(|p| p.len()).map(|_| json!([])),
                })
            }),
        );
        put(
            "memory",
            config.memory.as_ref().map(|memory| {
                let mut map = Map::new();
                map.insert("cliStorageRoot".into(), json!(memory.cli_storage_root));
                map.insert("enabled".into(), json!(memory.enabled));
                if let Some(value) = memory.extraction_enabled {
                    map.insert("extractionEnabled".into(), json!(value));
                }
                if let Some(value) = &memory.storage_root {
                    map.insert("storageRoot".into(), json!(value));
                }
                map.insert("use".into(), json!(memory.use_));
                if let Some(value) = &memory.workspace_identity {
                    map.insert("workspaceIdentity".into(), json!(value));
                }
                Value::Object(map)
            }),
        );
        put(
            "titleGeneration",
            config.title_generation.as_ref().map(|_| json!({})),
        );
        put(
            "genUiOutputRoot",
            config.gen_ui_output_root.as_ref().map(|s| json!(s)),
        );
        put(
            "hooksEnabled",
            config.hooks.as_ref().map(|hooks| json!(hooks.enabled)),
        );
        zc_json::stringify::to_string(&Value::Object(out))
    }

    mod erased {
        pub trait Ser {
            fn json(&self) -> serde_json::Value;
        }
        impl<T: serde::Serialize> Ser for T {
            fn json(&self) -> serde_json::Value {
                serde_json::to_value(self).expect("serializable test value")
            }
        }
    }

    /// A scratch directory beside the test executable.
    pub(crate) fn scratch(name: &str) -> String {
        let exe = std::env::current_exe().expect("the test executable has a path");
        let dir = exe
            .parent()
            .expect("the test executable has a directory")
            .join(format!("t17-runtime-config-{}", std::process::id()))
            .join(name);
        std::fs::create_dir_all(&dir).expect("scratch directory");
        dir.display().to_string()
    }

    #[test]
    fn runtime_config_equals_the_original_for_three_inputs() {
        for (name, expected) in PINNED {
            let working_directory = scratch(name);
            let project_config_path = (name == "project-mode").then(|| {
                let path = format!("{working_directory}/zcode.json");
                std::fs::write(&path, r#"{"permission":{"mode":"edit"}}"#)
                    .expect("project config written");
                path
            });
            let config_result = create_config(&ConfigFactoryOptions {
                skip_user_config: true,
                working_directory: Some(working_directory.clone()),
                project_config_path,
                home: scratch("home"),
                ..ConfigFactoryOptions::default()
            });
            let options = options(name == "personal");
            let resolved = resolve_app_runtime_config(ResolveAppRuntimeConfigInput {
                cli_storage_root: "/cli-root".to_string(),
                config_result: &config_result,
                options: &options,
                persisted_mode: None,
                built_in_mcp_servers: None,
                built_in_subagent_model_selection_overrides: None,
                plugin_hooks: None,
                plugin_mcp_servers: None,
                plugin_runtime_features: None,
                subagent_output_root_dir: "/subagents".to_string(),
                subagent_profiles: None,
                storage_root: None,
                working_directory: "/work".to_string(),
                workspace_identity: None,
            })
            .expect("the runtime config resolves");
            assert_eq!(projection(&resolved.runtime_config), expected, "{name}");
        }
    }
}
