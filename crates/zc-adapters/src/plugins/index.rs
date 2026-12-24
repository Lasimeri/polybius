//! Port of `apps/zcode-cli/packages/adapters/src/plugins/index.ts` (996 lines): the plugin loader.
//! It finds the plugin directories, reads their manifests and gives what the enabled plugins
//! contribute: skill and command roots, hooks, MCP servers.
//!
//! DIFFERENCES OF FORM
//! - The original reads one thing from its process, the working directory (`resolve(rootPath)` of
//!   `config.dirs` and `officialPluginRoots`): here [`NodePluginAdapterOptions::cwd`].
//! - `options.signal` is a `&CancelToken`.
//! - `outcome.hooks` lists the events in the fixed order of `HookEventMatchers`, the original in
//!   the order in which they were met.
//! - `canRunPluginHooks` is `true` for every plugin in the original (its one parameter is unused):
//!   here [`PLUGIN_HOOKS_RUNNABLE`].
//! - A manifest member whose type the contract does not allow (a `description` that is a number)
//!   is absent in the metadata; the original hands it through unchecked.
//!
//! READ, NOT PROBED: a skill directory that cannot be read (no permission) counts 0 skills and
//! gives no diagnostic here; the skill adapter reports it when it scans.
//!
//! No account token is asked for here: a server with `auth: zcode_official` only carries its
//! declaration (mcp.rs).

use std::collections::HashSet;

use serde_json::{Map, Value};
use zc_contracts::commands::index::{CustomCommandRoot, CustomCommandScope, CustomCommandSource};
use zc_contracts::hooks::index::{
    HookConfig, HookEventMatchers, HookEventName, HookMatcherConfig, HookPluginContext,
    hook_matcher_config_schema,
};
use zc_contracts::interfaces::mcp_port::McpServerConfig;
use zc_contracts::interfaces::session_port::PortError;
use zc_contracts::interfaces::shared::JsRecord;
use zc_contracts::plugins::index::{
    PluginConfig, PluginDiagnostic, PluginDiagnosticCode, PluginDiagnosticSeverity,
    PluginDiscoverRequest, PluginHookDetail, PluginHookDetailType, PluginLoadOutcome,
    PluginManifest, PluginMetadata, PluginOperationOptions, PluginOptionValues, PluginPort,
    PluginSource, PluginUiSurfaceDefinition, ZCODE_INLINE_PLUGIN_MARKETPLACE,
    ZCODE_OFFICIAL_PLUGIN_MARKETPLACE,
};
use zc_contracts::skills::index::{SkillRoot, SkillScope, SkillSource};
use zc_json::number::is_js_whitespace;
use zc_json::stringify::js_entries;
use zc_rt::{CancelReason, CancelToken};

use super::helpers::{
    directory_exists, file_exists, is_missing_path, is_not_found_error, make_directories,
    parse_path_list, read_directory, read_text, resolve_inside, sanitize_plugin_id,
    throw_if_aborted,
};
use super::hook_sources::{PluginHookSource, hook_event_name, list_plugin_hook_sources};
use super::markdown_frontmatter::{lines_of, trim};
use super::mcp::{
    PluginEnv, ResolvePluginMcpServersInput, load_plugin_mcp_server_definitions,
    resolve_plugin_mcp_servers,
};
use super::official_marketplace::load_bundled_official_plugin_roots_sync;
use super::plugin_components::enumerate_plugin_components;
use super::source_errors::{PluginError, PluginErrorKind};
use super::types::{LoadedPlugin, PluginCandidate, PluginComponents, plugin_manifest_from_record};
use super::ui_surfaces::parse_plugin_ui_surfaces;
use crate::config::file_config_adapter::js_json_parse;
use crate::skills::roots::{join, resolve_path};
use crate::skills::scan::{ScanSkillFilesOptions, scan_skill_files_under_root_sync};

pub use super::marketplace::{
    DescribeMarketplacePluginResult, InstalledPluginRecord, KnownMarketplaceRecord,
    MarketplaceSource, PluginManifestDisplayMetadata, PluginMarketplaceEntry,
    PluginMarketplaceManifest, add_marketplace, apply_claude_plugin_icons,
    describe_marketplace_plugin, enrich_cached_claude_marketplace_icons,
    ensure_default_plugin_marketplaces, ensure_marketplace_manifest_available, get_plugin_data_dir,
    install_marketplace_plugin, list_installed_plugin_records, load_known_marketplaces_sync,
    load_marketplace_manifest_sync, normalize_author_value, parse_entry_store_listing,
    parse_marketplace_source_input, parse_plugin_icon_sources, read_plugin_source_identity_pin,
    read_plugin_source_sha, remove_marketplace, resolve_installed_plugin_root,
    uninstall_marketplace_plugin, update_marketplace, validate_local_plugin_path,
    validate_marketplace_plugin, validate_marketplace_source,
};
pub use super::official_marketplace::{
    write_bundled_official_marketplace_partition_sync,
    write_cdn_official_marketplace_partition_sync,
};
pub use super::source_errors::get_plugin_source_diagnostic_code;
pub use super::version_compare::{
    PluginUpdateStatus, compare_plugin_update, compare_plugin_versions,
};
pub use zc_contracts::plugins::index::{
    PluginComponentGroup, PluginComponentItem, PluginComponentKind,
};

/// The places of a manifest, in the order they are tried.
const MANIFEST_PATHS: [&str; 3] = [
    ".zcode-plugin/plugin.json",
    ".claude-plugin/plugin.json",
    ".codex-plugin/plugin.json",
];
const DEFAULT_VERSION: &str = "0.0.0";
const FIRST_PLUGIN_PRIORITY: i64 = 1_000;
const PRIORITY_STEP: i64 = 10;
/// The hooks of every plugin run, those of other marketplaces too. A trust per plugin would be
/// decided at the uses of this constant.
const PLUGIN_HOOKS_RUNNABLE: bool = true;

/// What the loader is made with.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NodePluginAdapterOptions {
    /// The directory relative plugin directories are resolved against.
    pub cwd: String,
    /// The storage directory when a request names none; only the data directories take it.
    pub storage_root: String,
}

/// The plugin loader.
#[derive(Debug, Clone)]
pub struct NodePluginAdapter {
    options: NodePluginAdapterOptions,
}

/// The loader of `options`.
pub fn create_node_plugin_adapter(options: NodePluginAdapterOptions) -> NodePluginAdapter {
    NodePluginAdapter { options }
}

/// One discovery with the storage directory of the request.
pub fn discover_node_plugins_sync(
    request: &PluginDiscoverRequest,
    cwd: &str,
    cancel: &CancelToken,
) -> Result<PluginLoadOutcome, PluginError> {
    create_node_plugin_adapter(NodePluginAdapterOptions {
        cwd: cwd.to_string(),
        storage_root: request.storage_root.clone(),
    })
    .discover_plugins_sync(request, cancel)
}

impl PluginPort for NodePluginAdapter {
    fn discover_plugins(
        &self,
        request: &PluginDiscoverRequest,
        _options: &PluginOperationOptions,
        cancel: &CancelToken,
    ) -> Result<PluginLoadOutcome, PortError> {
        self.discover_plugins_sync(request, cancel)
            .map_err(|error| match error.kind {
                PluginErrorKind::Cancelled => {
                    PortError::Cancelled(cancel.reason().unwrap_or(CancelReason::User))
                }
                _ => PortError::failed(error.message),
            })
    }
}

impl NodePluginAdapter {
    /// Loads the plugins of the request.
    pub fn discover_plugins_sync(
        &self,
        request: &PluginDiscoverRequest,
        cancel: &CancelToken,
    ) -> Result<PluginLoadOutcome, PluginError> {
        let mut outcome = PluginLoadOutcome {
            command_roots: Vec::new(),
            diagnostics: Vec::new(),
            hooks: HookEventMatchers::default(),
            mcp_servers: JsRecord::new(),
            plugin_listings_by_id: None,
            plugins: Vec::new(),
            skill_roots: Vec::new(),
        };
        if !request.config.enabled {
            return Ok(outcome);
        }
        let storage_root = match request.storage_root.as_str() {
            "" => &self.options.storage_root,
            root => root,
        };
        let data_root = join(storage_root, "data");
        let candidates = self.resolve_candidates(request, &mut outcome.diagnostics, cancel)?;
        let no_env = PluginEnv::new();
        let no_options = PluginOptionValues::new();
        let mut seen = HashSet::new();
        let mut priority = FIRST_PLUGIN_PRIORITY;

        for candidate in &candidates {
            throw_if_aborted(cancel)?;
            let diagnostics = &mut outcome.diagnostics;
            let Some(loaded) = load_plugin(candidate, diagnostics) else {
                continue;
            };
            // A bundled plugin the user removed is only marked in the configuration. It is dropped
            // here by its id, whether or not its cache is still on disk (an upgrade leaves old
            // directories behind). Plugins of other sources are not touched.
            if loaded.source == PluginSource::Official
                && request.config.suppressed_builtins.contains(&loaded.id)
            {
                continue;
            }
            if !seen.insert(loaded.id.clone()) {
                let message = format!("Duplicate plugin ignored: {}", loaded.id);
                diagnostics.push(diagnostic(
                    &loaded,
                    PluginDiagnosticCode::PluginDuplicateId,
                    message,
                    &loaded.root_path,
                    PluginDiagnosticSeverity::Warning,
                ));
                continue;
            }
            warn_unsupported_components(&loaded, diagnostics);

            // The id is not known when a candidate is made, so the list of the bundled plugins
            // that are on by default is asked here.
            let default_enabled = candidate.default_enabled
                || request
                    .official_plugins_enabled_by_default
                    .as_ref()
                    .is_some_and(|ids| ids.contains(&loaded.id));
            let enabled = resolve_enabled(&request.config, &loaded.id, default_enabled);
            let data_path = join(&data_root, &sanitize_plugin_id(&loaded.id));
            // The declared servers of a disabled plugin are shown too; only those of an enabled
            // one are started.
            let definitions = load_plugin_mcp_server_definitions(&loaded, diagnostics);
            let inspection = inspect_plugin_hooks(&loaded, &data_path, diagnostics);
            let options = request.config.options.get(&loaded.id);
            let options = options.unwrap_or(&no_options);
            let component = if enabled {
                resolve_enabled_components(
                    EnabledPlugin {
                        data_path: &data_path,
                        definitions: &definitions,
                        env: request.env.as_ref().unwrap_or(&no_env),
                        loaded: &loaded,
                        options,
                        priority,
                        working_directory: &request.working_directory,
                    },
                    inspection,
                    diagnostics,
                )?
            } else {
                PluginComponents {
                    hook_details: inspection.details,
                    ..PluginComponents::default()
                }
            };
            priority += PRIORITY_STEP;

            let declared_names: Vec<String> = definitions.keys().cloned().collect();
            // The panels do not depend on `enabled`: whoever lists them leaves out the others.
            let ui_surfaces = parse_plugin_ui_surfaces(&loaded, &declared_names, diagnostics);
            outcome.plugins.push(create_plugin_metadata(
                &loaded,
                &component,
                data_path,
                enabled,
                declared_names,
                options,
                ui_surfaces,
            ));
            for (name, server) in component.mcp_servers.iter() {
                outcome
                    .mcp_servers
                    .insert(name, McpServerConfig::clone(server));
            }
            merge_hook_events(&mut outcome.hooks, component.hooks);
            outcome.skill_roots.extend(component.skill_roots);
            outcome.command_roots.extend(component.command_roots);
        }
        Ok(outcome)
    }

    /// The directories in the order in which they count: the configured ones, the given official
    /// ones, the official cache, the installed ones.
    fn resolve_candidates(
        &self,
        request: &PluginDiscoverRequest,
        diagnostics: &mut Vec<PluginDiagnostic>,
        cancel: &CancelToken,
    ) -> Result<Vec<PluginCandidate>, PluginError> {
        let official = |root_path: String| PluginCandidate {
            default_enabled: false,
            marketplace: ZCODE_OFFICIAL_PLUGIN_MARKETPLACE.to_string(),
            root_path,
            source: PluginSource::Official,
        };
        let mut candidates: Vec<PluginCandidate> = request
            .config
            .dirs
            .iter()
            .map(|root_path| PluginCandidate {
                default_enabled: true,
                marketplace: ZCODE_INLINE_PLUGIN_MARKETPLACE.to_string(),
                root_path: resolve_path(&self.options.cwd, root_path),
                source: PluginSource::Inline,
            })
            .collect();
        candidates.extend(
            request
                .official_plugin_roots
                .iter()
                .flatten()
                .map(|root_path| official(resolve_path(&self.options.cwd, root_path))),
        );
        let cached = scan_official_cache(&request.storage_root, diagnostics, cancel)?;
        candidates.extend(cached.into_iter().map(official));
        for installed in list_installed_plugin_records(&request.storage_root)? {
            candidates.push(PluginCandidate {
                default_enabled: false,
                marketplace: installed.marketplace().to_string(),
                root_path: resolve_installed_plugin_root(&request.storage_root, &installed)?,
                source: PluginSource::Cache,
            });
        }
        Ok(candidates)
    }
}

/// A diagnostic about a loaded plugin.
fn diagnostic(
    loaded: &LoadedPlugin,
    code: PluginDiagnosticCode,
    message: String,
    path: &str,
    severity: PluginDiagnosticSeverity,
) -> PluginDiagnostic {
    PluginDiagnostic {
        code,
        message,
        path: Some(path.to_string()),
        plugin_id: Some(loaded.id.clone()),
        severity,
    }
}

fn create_plugin_metadata(
    loaded: &LoadedPlugin,
    component: &PluginComponents,
    data_path: String,
    enabled: bool,
    declared_mcp_server_names: Vec<String>,
    configured_options: &PluginOptionValues,
    ui_surfaces: Vec<PluginUiSurfaceDefinition>,
) -> PluginMetadata {
    // Author and homepage of the manifest stand in where the store listing has none.
    let author = loaded.manifest.author.as_ref();
    let author = author.and_then(normalize_author_value).unwrap_or_default();
    let filled = |text: &String| !text.is_empty();
    PluginMetadata {
        author: author.name.filter(filled),
        author_url: author.url.filter(filled),
        command_root_count: component.command_roots.len() as i64,
        // Read from the plugin's directory whether it is enabled or not, with names and
        // descriptions. The diagnostics of this second reading are dropped, as in the original.
        components: enumerate_plugin_components(
            &loaded.root_path,
            Some(&loaded.manifest),
            Some(loaded),
            &mut Vec::new(),
        ),
        configured_options: Some(configured_options.clone()),
        data_path,
        declared_mcp_server_names,
        description: loaded.manifest.description.clone(),
        enabled,
        homepage: loaded
            .manifest
            .homepage
            .clone()
            .filter(|homepage| !trim(homepage).is_empty()),
        id: loaded.id.clone(),
        manifest_path: loaded.manifest_path.clone(),
        marketplace: loaded.marketplace.clone(),
        mcp_server_names: component.mcp_servers.keys().cloned().collect(),
        name: loaded.manifest.name.clone(),
        hook_details: component.hook_details.clone(),
        root_path: loaded.root_path.clone(),
        skill_count: component.skill_count,
        skill_root_count: component.skill_roots.len() as i64,
        source: loaded.source,
        ui_surfaces: Some(ui_surfaces).filter(|surfaces| !surfaces.is_empty()),
        user_config: loaded.manifest.user_config.clone(),
        version: loaded.manifest.version.clone(),
    }
}

/// An enabled plugin and what its components are resolved with.
struct EnabledPlugin<'a> {
    data_path: &'a str,
    definitions: &'a Map<String, Value>,
    env: &'a PluginEnv,
    loaded: &'a LoadedPlugin,
    options: &'a PluginOptionValues,
    priority: i64,
    working_directory: &'a str,
}

fn resolve_enabled_components(
    input: EnabledPlugin<'_>,
    inspection: PluginHookInspection,
    diagnostics: &mut Vec<PluginDiagnostic>,
) -> Result<PluginComponents, PluginError> {
    make_directories(input.data_path)?;
    let skill_roots = resolve_skill_roots(input.loaded, input.priority, diagnostics);
    let command_roots = resolve_command_roots(&input, diagnostics)?;
    let mcp_servers = resolve_plugin_mcp_servers(
        &ResolvePluginMcpServersInput {
            data_path: input.data_path,
            definitions: Some(input.definitions),
            env: input.env,
            loaded: input.loaded,
            options: input.options,
            working_directory: input.working_directory,
        },
        diagnostics,
    );
    Ok(PluginComponents {
        command_roots,
        hooks: inspection.events,
        hook_details: inspection.details,
        mcp_servers,
        // One root can hold many skills.
        skill_count: count_skill_files(&skill_roots),
        skill_roots,
    })
}

fn warn_unsupported_components(loaded: &LoadedPlugin, diagnostics: &mut Vec<PluginDiagnostic>) {
    let manifest = &loaded.manifest;
    for (key, value) in [
        ("channels", &manifest.channels),
        ("lspServers", &manifest.lsp_servers),
        ("outputStyles", &manifest.output_styles),
        ("settings", &manifest.settings),
    ] {
        if value.is_some() {
            diagnostics.push(diagnostic(
                loaded,
                PluginDiagnosticCode::PluginUnsupportedComponent,
                format!("Plugin component is diagnostic-only in this ZCode runtime: {key}"),
                &loaded.manifest_path,
                PluginDiagnosticSeverity::Warning,
            ));
        }
    }
}

fn resolve_skill_roots(
    loaded: &LoadedPlugin,
    priority: i64,
    diagnostics: &mut Vec<PluginDiagnostic>,
) -> Vec<SkillRoot> {
    warn_empty_declared_skill_roots(loaded, diagnostics);
    let declared = loaded.manifest.skills.as_ref();
    resolve_component_roots("skills", declared, loaded, diagnostics)
        .into_iter()
        .map(|path| SkillRoot {
            namespace: None,
            path,
            scope: match loaded.source {
                PluginSource::Official => SkillScope::System,
                _ => SkillScope::User,
            },
            source: SkillSource::Plugin,
            priority,
            plugin_id: Some(loaded.id.clone()),
        })
        .collect()
}

/// Says so when a path the manifest names under `skills` gives no skill: a wrong path would fail
/// in silence. The default directory `skills` may be empty. "Does not exist" needs a clear answer
/// of the system; a directory that cannot be read is left to the skill adapter, which reports it.
fn warn_empty_declared_skill_roots(loaded: &LoadedPlugin, diagnostics: &mut Vec<PluginDiagnostic>) {
    let mut seen = HashSet::new();
    for raw_path in parse_path_list(loaded.manifest.skills.as_ref()) {
        let Some(resolved) = resolve_inside(&loaded.root_path, &raw_path) else {
            continue;
        };
        if !seen.insert(resolved.clone()) {
            continue;
        }
        let problem = if is_missing_path(&resolved) {
            "does not exist"
        } else {
            match scan_skill_files(&resolved, false) {
                Some(files) if files.is_empty() => "does not contain any skills",
                _ => continue,
            }
        };
        diagnostics.push(diagnostic(
            loaded,
            PluginDiagnosticCode::PluginSkillRootEmpty,
            format!("Plugin skills path {problem}: {raw_path}"),
            &resolved,
            PluginDiagnosticSeverity::Warning,
        ));
    }
}

/// The skill files below `root`; `None` when it cannot be read.
fn scan_skill_files(root: &str, follow_symbolic_links: bool) -> Option<Vec<String>> {
    let options = ScanSkillFilesOptions {
        follow_symbolic_links,
    };
    scan_skill_files_under_root_sync(root, options).ok()
}

fn resolve_command_roots(
    input: &EnabledPlugin<'_>,
    diagnostics: &mut Vec<PluginDiagnostic>,
) -> Result<Vec<CustomCommandRoot>, PluginError> {
    let loaded = input.loaded;
    let root = |path: String, priority: i64| CustomCommandRoot {
        namespace: None,
        path,
        plugin: Some(create_hook_plugin_context(loaded, input.data_path, None)),
        scope: match loaded.source {
            PluginSource::Official => CustomCommandScope::System,
            _ => CustomCommandScope::User,
        },
        source: CustomCommandSource::Plugin,
        priority,
    };
    let declared = loaded.manifest.commands.as_ref();
    let mut roots: Vec<CustomCommandRoot> =
        resolve_component_roots("commands", declared, loaded, diagnostics)
            .into_iter()
            .map(|path| root(path, input.priority + 1))
            .collect();
    if let Some(path) = materialize_command_metadata_root(loaded, input.data_path, diagnostics)? {
        roots.push(root(path, input.priority + 2));
    }
    Ok(roots)
}

/// What the hook declarations of one plugin give.
#[derive(Default)]
struct PluginHookInspection {
    details: Vec<PluginHookDetail>,
    events: HookEventMatchers,
}

fn inspect_plugin_hooks(
    loaded: &LoadedPlugin,
    data_path: &str,
    diagnostics: &mut Vec<PluginDiagnostic>,
) -> PluginHookInspection {
    let mut inspection = PluginHookInspection::default();
    for source in list_plugin_hook_sources(loaded, diagnostics) {
        parse_plugin_hook_events(loaded, data_path, &source, &mut inspection, diagnostics);
    }
    inspection
}

/// Adds the hooks of one declaration to `inspection`.
fn parse_plugin_hook_events(
    loaded: &LoadedPlugin,
    data_path: &str,
    source: &PluginHookSource,
    inspection: &mut PluginHookInspection,
    diagnostics: &mut Vec<PluginDiagnostic>,
) {
    let mut report = |code, message, severity| {
        diagnostics.push(diagnostic(
            loaded,
            code,
            message,
            &source.source_path,
            severity,
        ));
    };
    let invalid = PluginDiagnosticCode::PluginHookInvalid;
    let hooks_root = match source.wrapper {
        true => source.raw_hooks.get("hooks"),
        false => Some(&source.raw_hooks),
    };
    let Some(Value::Object(hooks_root)) = hooks_root else {
        let message = match source.wrapper {
            true => "Plugin hooks file must contain a hooks object",
            false => "Plugin manifest hooks entry must be an object, a path, or an array",
        };
        report(
            invalid,
            message.to_string(),
            PluginDiagnosticSeverity::Error,
        );
        return;
    };

    let plugin = create_hook_plugin_context(loaded, data_path, Some(&source.source_path));
    let schema = hook_matcher_config_schema();
    for (event_name, matcher_configs) in js_entries(hooks_root) {
        let Some(event) = hook_event_name(event_name) else {
            report(
                PluginDiagnosticCode::PluginHookUnsupportedEvent,
                format!("Plugin hook event is not supported by this ZCode runtime: {event_name}"),
                PluginDiagnosticSeverity::Warning,
            );
            continue;
        };
        let Value::Array(matcher_configs) = matcher_configs else {
            report(
                invalid,
                format!("Plugin hook event must be an array: {event_name}"),
                PluginDiagnosticSeverity::Error,
            );
            continue;
        };
        for matcher_config in matcher_configs {
            let parsed = parse_hook_matcher(&schema, matcher_config);
            let mut matcher = match parsed {
                Ok(matcher) => matcher,
                Err(problems) => {
                    report(
                        invalid,
                        format!("Invalid plugin hook matcher for {event_name}: {problems}"),
                        PluginDiagnosticSeverity::Error,
                    );
                    continue;
                }
            };
            for hook in &mut matcher.hooks {
                inspection.details.push(to_plugin_hook_detail(
                    event,
                    hook,
                    matcher.matcher.as_deref(),
                    &source.source_path,
                ));
                attach_plugin_to_hook(hook, &plugin);
            }
            let slot = inspection.events.slot_mut(event);
            slot.get_or_insert_default().push(matcher);
        }
    }
}

/// The matcher, or its problems as `<path>: <message>` joined by `; `.
fn parse_hook_matcher(
    schema: &zc_schema::Schema,
    value: &Value,
) -> Result<HookMatcherConfig, String> {
    let parsed = zc_schema::zod3::parse(schema, value).map_err(|error| {
        let issues = error.issues.iter().map(|issue| {
            let path: Vec<String> = issue.path.iter().map(ToString::to_string).collect();
            format!("{}: {}", path.join("."), issue.message)
        });
        issues.collect::<Vec<_>>().join("; ")
    })?;
    serde_json::from_value(parsed).map_err(|error| format!(": {error}"))
}

fn to_plugin_hook_detail(
    event: HookEventName,
    hook: &HookConfig,
    matcher: Option<&str>,
    source_path: &str,
) -> PluginHookDetail {
    let detail = PluginHookDetail {
        args: None,
        async_: None,
        command: String::new(),
        event,
        matcher: matcher.map(str::to_string),
        runnable: PLUGIN_HOOKS_RUNNABLE,
        shell: None,
        source_path: source_path.to_string(),
        status_message: None,
        timeout: None,
        timeout_ms: None,
        type_: PluginHookDetailType::Command,
    };
    match hook {
        HookConfig::Process(hook) => PluginHookDetail {
            args: hook.args.clone(),
            command: hook.command.clone(),
            status_message: hook.status_message.clone(),
            timeout_ms: hook.timeout_ms,
            type_: PluginHookDetailType::Process,
            ..detail
        },
        HookConfig::Command(hook) => PluginHookDetail {
            async_: hook.async_,
            command: hook.command.clone(),
            shell: hook.shell.clone(),
            status_message: hook.status_message.clone(),
            timeout: hook.timeout,
            timeout_ms: hook.timeout_ms,
            ..detail
        },
    }
}

fn create_hook_plugin_context(
    loaded: &LoadedPlugin,
    data_path: &str,
    source_path: Option<&str>,
) -> HookPluginContext {
    HookPluginContext {
        data_path: data_path.to_string(),
        id: loaded.id.clone(),
        name: loaded.manifest.name.clone(),
        root_path: loaded.root_path.clone(),
        source_path: source_path
            .filter(|path| !path.is_empty())
            .map(str::to_string),
    }
}

fn attach_plugin_to_hook(hook: &mut HookConfig, plugin: &HookPluginContext) {
    let slot = match hook {
        HookConfig::Command(hook) => &mut hook.plugin,
        HookConfig::Process(hook) => &mut hook.plugin,
    };
    *slot = Some(plugin.clone());
}

fn merge_hook_events(target: &mut HookEventMatchers, mut source: HookEventMatchers) {
    for event in [
        HookEventName::SessionStart,
        HookEventName::UserPromptSubmit,
        HookEventName::PreToolUse,
        HookEventName::PermissionRequest,
        HookEventName::PostToolUse,
        HookEventName::PostToolUseFailure,
        HookEventName::Stop,
    ] {
        if let Some(matchers) = source.slot_mut(event).take()
            && !matchers.is_empty()
        {
            target
                .slot_mut(event)
                .get_or_insert_default()
                .extend(matchers);
        }
    }
}

/// The number of skill files below the roots. A declared root and the default one can hold the
/// same file: it counts once. A root that cannot be read counts 0. Links are not followed: these
/// are directories of plugins.
fn count_skill_files(skill_roots: &[SkillRoot]) -> i64 {
    let files: HashSet<String> = skill_roots
        .iter()
        .filter_map(|root| scan_skill_files(&root.path, root.source != SkillSource::Plugin))
        .flatten()
        .collect();
    files.len() as i64
}

/// The directories of a component: the default one when it exists, then the declared ones.
fn resolve_component_roots(
    key: &str,
    declared: Option<&Value>,
    loaded: &LoadedPlugin,
    diagnostics: &mut Vec<PluginDiagnostic>,
) -> Vec<String> {
    let mut paths = parse_path_list(declared);
    if directory_exists(&join(&loaded.root_path, key)) {
        paths.insert(0, key.to_string());
    }
    let mut roots: Vec<String> = Vec::new();
    for raw_path in paths {
        match resolve_inside(&loaded.root_path, &raw_path) {
            None => diagnostics.push(diagnostic(
                loaded,
                PluginDiagnosticCode::PluginComponentPathInvalid,
                format!("Plugin {key} path escapes plugin root: {raw_path}"),
                &loaded.manifest_path,
                PluginDiagnosticSeverity::Error,
            )),
            Some(path) if roots.contains(&path) => {}
            Some(path) => roots.push(path),
        }
    }
    roots
}

/// Writes the commands of an object `commands` as Markdown files below the plugin's data
/// directory, where the command loader finds them; the directory when a file was written. No
/// command is run here.
fn materialize_command_metadata_root(
    loaded: &LoadedPlugin,
    data_path: &str,
    diagnostics: &mut Vec<PluginDiagnostic>,
) -> Result<Option<String>, PluginError> {
    let Some(Value::Object(spec)) = &loaded.manifest.commands else {
        return Ok(None);
    };
    let generated_root = join(data_path, "generated-commands");
    make_directories(&generated_root)?;
    let mut wrote_command = false;
    for (raw_name, raw_metadata) in js_entries(spec) {
        let mut refuse = |code, message: String, path: &str| {
            let severity = PluginDiagnosticSeverity::Error;
            diagnostics.push(diagnostic(loaded, code, message, path, severity));
        };
        let manifest_invalid = PluginDiagnosticCode::PluginManifestInvalid;
        let path_invalid = PluginDiagnosticCode::PluginComponentPathInvalid;
        let manifest_path = &loaded.manifest_path;
        let Value::Object(metadata) = raw_metadata else {
            let message = format!("Plugin command metadata must be an object: {raw_name}");
            refuse(manifest_invalid, message, manifest_path);
            continue;
        };
        let Some(name) = normalize_generated_command_name(raw_name) else {
            let message = format!("Invalid plugin command name: {raw_name}");
            refuse(manifest_invalid, message, manifest_path);
            continue;
        };
        let text = |key: &str| {
            let text = metadata.get(key).and_then(Value::as_str);
            text.filter(|text| !text.is_empty())
        };
        let markdown = match (text("source"), text("content")) {
            (None, Some(content)) => content.to_string(),
            (Some(source), None) => {
                let relative = source.strip_prefix("./").unwrap_or(source);
                let Some(source_path) = resolve_inside(&loaded.root_path, relative) else {
                    let message = format!("Plugin command source escapes plugin root: {source}");
                    refuse(path_invalid, message, manifest_path);
                    continue;
                };
                if !file_exists(&source_path) {
                    let message = format!("Plugin command source file not found: {source}");
                    refuse(path_invalid, message, &source_path);
                    continue;
                }
                read_text(&source_path)?
            }
            _ => {
                let message = format!(
                    "Plugin command '{raw_name}' must provide exactly one of source or content"
                );
                refuse(manifest_invalid, message, manifest_path);
                continue;
            }
        };
        write_text(
            &join(&generated_root, &format!("{name}.md")),
            &apply_command_metadata_frontmatter(markdown, metadata),
        )?;
        wrote_command = true;
    }
    Ok(wrote_command.then_some(generated_root))
}

/// `writeFileSync(path, text)`.
fn write_text(path: &str, text: &str) -> Result<(), PluginError> {
    std::fs::write(path, text).map_err(|error| {
        let mut failed = PluginError::system(&error, "open", path);
        // Opening a directory for writing fails at once, with its path.
        if failed.code() == Some("EISDIR") {
            failed.message = format!("EISDIR: illegal operation on a directory, open '{path}'");
        }
        failed
    })
}

/// The name in lower case without leading slashes, when it matches
/// `^[a-z0-9][a-z0-9_:-]{0,63}$`.
fn normalize_generated_command_name(name: &str) -> Option<String> {
    let normalized = trim(name).trim_start_matches('/').to_lowercase();
    is_name(&normalized, 64, b"_:-").then_some(normalized)
}

/// `^[a-z0-9][a-z0-9<others>]{0,<longest - 1>}$`.
fn is_name(text: &str, longest: usize, others: &[u8]) -> bool {
    let plain = |byte: &u8| byte.is_ascii_lowercase() || byte.is_ascii_digit();
    text.len() <= longest
        && text.as_bytes().first().is_some_and(plain)
        && text
            .bytes()
            .all(|byte| plain(&byte) || others.contains(&byte))
}

/// The Markdown with a head made from the command's metadata; its own head is replaced. Without
/// metadata the text stays as it is.
fn apply_command_metadata_frontmatter(markdown: String, metadata: &Map<String, Value>) -> String {
    let filled = |value: &Value| {
        let text = value.as_str().map(trim).filter(|text| !text.is_empty());
        text.map(str::to_string)
    };
    let mut head = Vec::new();
    for (key, name) in [
        ("description", "description"),
        ("argumentHint", "argument-hint"),
        ("model", "model"),
    ] {
        if let Some(text) = metadata.get(key).and_then(filled) {
            head.push(format!("{name}: {text}"));
        }
    }
    if let Some(Value::Array(tools)) = metadata.get("allowedTools") {
        let tools: Vec<String> = tools.iter().filter_map(filled).collect();
        if !tools.is_empty() {
            head.push(format!("allowed-tools: {}", tools.join(", ")));
        }
    }
    if head.is_empty() {
        return markdown;
    }
    let body = strip_markdown_frontmatter(markdown);
    let body = body.trim_start_matches(is_js_whitespace);
    format!("---\n{}\n---\n\n{body}", head.join("\n"))
}

fn strip_markdown_frontmatter(markdown: String) -> String {
    let normalized = markdown.strip_prefix('\u{feff}').unwrap_or(&markdown);
    if !normalized.starts_with("---") {
        return markdown;
    }
    let lines = lines_of(normalized);
    if trim(lines[0]) != "---" {
        return markdown;
    }
    match lines.iter().skip(1).position(|line| trim(line) == "---") {
        Some(end) => lines[end + 2..].join("\n"),
        None => markdown,
    }
}

/// The directories of the official plugins in the cache. The part of the marketplace that came
/// with the program names the current directory of each: when it is there, only those count. An
/// upgrade leaves older versions in the cache, and the highest version is not always the current
/// one (a plugin can be rolled back).
fn scan_official_cache(
    storage_root: &str,
    diagnostics: &mut Vec<PluginDiagnostic>,
    cancel: &CancelToken,
) -> Result<Vec<String>, PluginError> {
    if let Some(bundled_roots) = load_bundled_official_plugin_roots_sync(storage_root) {
        if !bundled_roots.is_empty() {
            throw_if_aborted(cancel)?;
        }
        return Ok(bundled_roots);
    }
    let cache_root = join(
        storage_root,
        &format!("cache/{ZCODE_OFFICIAL_PLUGIN_MARKETPLACE}"),
    );
    match scan_plugin_versions(&cache_root, cancel) {
        Ok(roots) => Ok(roots),
        Err(error) => {
            // A cancellation inside the scan is a diagnostic too; the caller's own check follows.
            if !is_not_found_error(&error) {
                diagnostics.push(PluginDiagnostic {
                    code: PluginDiagnosticCode::PluginRootNotFound,
                    message: error.message,
                    path: Some(cache_root),
                    plugin_id: None,
                    severity: PluginDiagnosticSeverity::Warning,
                });
            }
            Ok(Vec::new())
        }
    }
}

/// `<cache>/<plugin>/<version>`; links are not followed.
fn scan_plugin_versions(
    cache_root: &str,
    cancel: &CancelToken,
) -> Result<Vec<String>, PluginError> {
    let mut roots = Vec::new();
    for (plugin, kind) in read_directory(cache_root)? {
        throw_if_aborted(cancel)?;
        if !kind.is_dir() {
            continue;
        }
        let plugin_dir = join(cache_root, &plugin);
        for (version, kind) in read_directory(&plugin_dir)? {
            if kind.is_dir() {
                roots.push(join(&plugin_dir, &version));
            }
        }
    }
    Ok(roots)
}

fn load_plugin(
    candidate: &PluginCandidate,
    diagnostics: &mut Vec<PluginDiagnostic>,
) -> Option<LoadedPlugin> {
    let root_path = &candidate.root_path;
    let mut report = |code, message, path: &str, severity| {
        diagnostics.push(PluginDiagnostic {
            code,
            message,
            path: Some(path.to_string()),
            plugin_id: None,
            severity,
        });
    };
    if !directory_exists(root_path) {
        report(
            PluginDiagnosticCode::PluginRootNotFound,
            format!("Plugin root does not exist: {root_path}"),
            root_path,
            PluginDiagnosticSeverity::Warning,
        );
        return None;
    }
    let mut places = MANIFEST_PATHS.iter().map(|path| join(root_path, path));
    let Some(manifest_path) = places.find(|path| file_exists(path)) else {
        report(
            PluginDiagnosticCode::PluginManifestNotFound,
            format!("Plugin manifest not found: {root_path}"),
            root_path,
            PluginDiagnosticSeverity::Error,
        );
        return None;
    };
    match read_manifest(&manifest_path) {
        Ok(manifest) => Some(LoadedPlugin {
            id: format!("{}@{}", manifest.name, candidate.marketplace),
            manifest,
            manifest_path,
            marketplace: candidate.marketplace.clone(),
            root_path: root_path.clone(),
            source: candidate.source,
        }),
        Err(message) => {
            report(
                PluginDiagnosticCode::PluginManifestInvalid,
                message,
                &manifest_path,
                PluginDiagnosticSeverity::Error,
            );
            None
        }
    }
}

/// The manifest with a valid name and a version, or the message of what is wrong.
fn read_manifest(path: &str) -> Result<PluginManifest, String> {
    let text = read_text(path).map_err(|error| error.message)?;
    let Value::Object(record) = js_json_parse(&text)? else {
        return Err("Manifest must be a JSON object".to_string());
    };
    let name = record.get("name").and_then(Value::as_str).map_or("", trim);
    if !is_name(name, 128, b"._-") {
        return Err(format!("Invalid plugin name: {name}"));
    }
    let version = record.get("version").and_then(Value::as_str);
    let version = version.unwrap_or(DEFAULT_VERSION).to_string();
    Ok(plugin_manifest_from_record(
        &record,
        name.to_string(),
        Some(version),
    ))
}

fn resolve_enabled(config: &PluginConfig, id: &str, default_enabled: bool) -> bool {
    config
        .enabled_plugins
        .get(id)
        .copied()
        .unwrap_or(default_enabled)
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use serde_json::json;

    use super::*;
    use crate::plugins::helpers::probe::{SourcesCase, build_tree, scratch, with_nodes_texts};

    fn written(root: &Path) -> Value {
        match (root.is_dir(), root.exists()) {
            (true, _) => SourcesCase::dump_directory(root),
            (false, true) => json!("a file"),
            (false, false) => json!({}),
        }
    }

    fn part<T: serde::de::DeserializeOwned>(value: &Value) -> T {
        serde_json::from_value(value.clone()).expect("a recorded member")
    }

    fn request_of(value: &Value) -> PluginDiscoverRequest {
        PluginDiscoverRequest {
            config: part(&value["config"]),
            env: value.get("env").map(part),
            official_plugins_enabled_by_default: value
                .get("officialPluginsEnabledByDefault")
                .map(part),
            official_plugin_roots: value.get("officialPluginRoots").map(part),
            storage_root: part(&value["storageRoot"]),
            trace: None,
            working_directory: part(&value["workingDirectory"]),
        }
    }

    fn outcome_json(outcome: PluginLoadOutcome) -> Value {
        assert!(outcome.plugin_listings_by_id.is_none());
        json!({
            "commandRoots": outcome.command_roots,
            "diagnostics": outcome.diagnostics,
            "hooks": outcome.hooks,
            "mcpServers": outcome.mcp_servers,
            "plugins": outcome.plugins,
            "skillRoots": outcome.skill_roots,
        })
    }

    /// plugin_loader_probe.out: every row with its tree on disk, SCRATCH replaced by its place.
    #[test]
    fn plugins_are_found_and_loaded_as_the_original_does() {
        let scratch = scratch("loader");
        let record = include_str!("../../../../lanes/t23/plugin_loader_probe.out");
        let record = with_nodes_texts("lanes/t23/plugin_loader_probe.out", record);
        let mut differing = Vec::new();
        let mut count = 0;
        for line in record.lines() {
            let name: Value = serde_json::from_str(line).expect("a JSON row");
            let name = name["case"].as_str().expect("a name").to_string();
            let root = scratch.join(&name);
            let place = root.display().to_string();
            let row: Value =
                serde_json::from_str(&line.replace("SCRATCH", &place)).expect("a JSON row");
            build_tree(&root, &row);
            let request = request_of(&row["request"]);
            let adapter = create_node_plugin_adapter(NodePluginAdapterOptions {
                cwd: place,
                storage_root: row["optionStorageRoot"]
                    .as_str()
                    .expect("a path")
                    .to_string(),
            });
            let cancel = CancelToken::new();
            if row["aborted"] == json!(true) {
                cancel.cancel(CancelReason::User);
            }
            let result = adapter.discover_plugins_sync(&request, &cancel);
            let mut check = |what: &str, actual: Value, expected: &Value| {
                if actual != *expected {
                    differing.push(format!("{name} {what}\n  {actual}\n  {expected}"));
                }
            };
            match result {
                Ok(outcome) => check("result", outcome_json(outcome), &row["result"]),
                Err(error) => check("error", json!(error.message), &row["error"]),
            }
            check(
                "written",
                written(&root.join("store/data")),
                &row["written"],
            );
            if let Some(expected) = row.get("writtenOther") {
                check("other", written(&root.join("other/data")), expected);
            }
            count += 1;
        }
        assert!(differing.is_empty(), "{}", differing.join("\n"));
        assert_eq!(count, 65);
    }

    /// The port maps a cancellation to its own error and every other one to a failure.
    #[test]
    fn the_port_tells_a_cancellation_from_a_failure() {
        let root = scratch("loader-port");
        let place = |name: &str| root.join(name).display().to_string();
        build_tree(
            &root,
            &json!({
                "files": { "p/.zcode-plugin/plugin.json": "{\"name\":\"demo\"}", "store/data": "" },
                "dirs": [],
                "links": {},
            }),
        );
        let request = request_of(&json!({
            "config": {
                "dirs": ["p"], "enabled": true, "enabledPlugins": {},
                "extraKnownMarketplaces": {}, "options": {}, "suppressedBuiltins": [],
            },
            "storageRoot": place("store"),
            "workingDirectory": place("work"),
        }));
        let adapter = create_node_plugin_adapter(NodePluginAdapterOptions {
            cwd: root.display().to_string(),
            storage_root: place("store"),
        });
        let cancel = CancelToken::new();
        let discover = || {
            adapter
                .discover_plugins(&request, &PluginOperationOptions::default(), &cancel)
                .err()
        };
        // The data directory cannot be made below a file.
        let path = place("store/data/demo@inline");
        assert_eq!(
            discover(),
            Some(PortError::failed(format!(
                "ENOTDIR: not a directory, mkdir '{path}'"
            )))
        );
        cancel.cancel(CancelReason::Timeout);
        assert_eq!(
            discover(),
            Some(PortError::Cancelled(CancelReason::Timeout))
        );
    }
}
