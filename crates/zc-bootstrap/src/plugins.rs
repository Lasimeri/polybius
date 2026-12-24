//! Port of `apps/zcode-cli/packages/bootstrap/src/plugins.ts` (1487 lines): what the commands and
//! the protocol do with plugins.
//!
//! DIFFERENCES OF FORM
//! - What the original takes from its process is [`ZCodePluginsHost`].
//! - The operations wait for their end; `abortSignal` is a [`CancelToken`]. Filling in the cached
//!   icons, which the original starts and leaves alone, runs on a thread of its own.
//! - Windows is outside of the port for now: only [`is_workspace_plugin_config_path`], which is
//!   asked with a platform, knows its paths.
//! - The project's directory is this program's (`zc_shared::project_names`).
//! - The `scope` of an installation is no parameter: the original takes it from old callers and
//!   never reads it. `removeCache` (default true) is `keep_cache`, its opposite.
//! - A stored refresh failure with a code nobody knows is shown as `plugin_marketplace_invalid`.
//!
//! READ, NOT PROBED: [`enrich_cached_claude_marketplace_icons_for_overview`] (the operation behind
//! it is probed in the adapter).

use std::collections::{HashMap, HashSet};
use std::sync::Arc;
use std::thread::JoinHandle;

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};
use zc_adapters::config::config_factory::{ConfigFactoryOptions, ConfigResult, create_config};
use zc_adapters::config::file_config_adapter::{
    ConfigFileError, add_suppressed_builtin_in_file_config,
    enable_plugins_by_default_in_file_config, remove_plugin_enabled_from_file_config,
    remove_plugin_from_file_config, remove_suppressed_builtin_in_file_config, resolve_path,
    update_plugin_enabled_in_file_config, update_plugin_options_in_file_config,
};
use zc_adapters::plugins::helpers::remove_path;
use zc_adapters::plugins::index::discover_node_plugins_sync;
use zc_adapters::plugins::marketplace::{
    AddMarketplaceInput, DescribeMarketplacePluginResult, InstallMarketplacePluginInput,
    InstallScope, InstalledPluginRecord, KnownMarketplaceRecord, MarketplaceHost,
    MarketplaceInstallResult, MarketplaceSource, PluginMarketplaceEntry,
    UninstallMarketplacePluginOptions, ValidateMarketplaceSourceInput, WithWriteLock,
    add_marketplace, describe_marketplace_plugin, enrich_cached_claude_marketplace_icons,
    ensure_default_plugin_marketplaces, ensure_marketplace_manifest_available, get_plugin_data_dir,
    install_marketplace_plugin, list_installed_plugin_records, load_known_marketplaces_sync,
    load_marketplace_manifest_sync, parse_entry_store_listing, parse_marketplace_source_input,
    read_plugin_source_identity_pin, remove_marketplace, uninstall_marketplace_plugin,
    update_marketplace, validate_local_plugin_path, validate_marketplace_plugin,
    validate_marketplace_source,
};
use zc_adapters::plugins::source_errors::{PluginError, get_plugin_source_diagnostic_code};
use zc_adapters::plugins::version_compare::{
    ComparePluginUpdateInput, PluginUpdateStatus, compare_plugin_update,
};
use zc_adapters::skills::roots::{dirname, home_dir, join, resolve_path as resolve_from};
use zc_contracts::interfaces::shared::JsRecord;
use zc_contracts::logging::logger::Logger;
use zc_contracts::plugins::index::{
    PluginComponentKind, PluginDiagnostic, PluginDiagnosticCode, PluginDiagnosticSeverity,
    PluginDiscoverRequest, PluginHookDetail, PluginLoadOutcome, PluginMetadata, PluginSource,
    PluginStoreListing, ZCODE_OFFICIAL_PLUGIN_MARKETPLACE, is_official_marketplace_id,
};
use zc_json::date::to_iso;
use zc_json::number::is_js_whitespace;
use zc_rt::CancelToken;
use zc_shared::mcp::ZCODE_CUA_OFFICIAL_PLUGIN_ID;
use zc_shared::project_names::{PROJECT_DIR_CONFIG_FILE, PROJECT_DIR_NAME};
use zc_shared::runtime_env::{EnvRecord, is_zcode_cua_internal_feature_enabled};

use crate::app::bundled_plugins::{
    BundledPluginsHost, OfficialPluginRootsInput, resolve_official_plugin_roots,
};
use crate::app::official_plugin_cache_fs::OfficialPluginError;
use crate::app::official_plugin_definitions::{
    OFFICIAL_NODE_REPL_HOST_PLUGIN_NAME, OfficialPluginDefinition,
    default_enabled_official_plugin_ids, official_plugin_definitions,
};
use crate::app::paths::{get_cli_storage_root, get_plugin_storage_root};
use crate::lib_::plugin_storage_lock::with_plugin_storage_lock;

/// What the operations take from the process they run in.
#[derive(Clone)]
pub struct ZCodePluginsHost {
    /// The environment, the working directory, the HTTP client and the clock.
    pub marketplaces: MarketplaceHost,
    /// The plugins the program brings along.
    pub bundled: BundledPluginsHost,
    /// The home directory `~` stands for.
    pub home: String,
}

impl ZCodePluginsHost {
    /// This process.
    pub fn of_process() -> ZCodePluginsHost {
        ZCodePluginsHost {
            marketplaces: MarketplaceHost::of_process(),
            bundled: BundledPluginsHost::of_process(),
            home: home_dir(),
        }
    }
}

/// Which configuration and which storage an operation works on; every member has a default.
#[derive(Clone, Default)]
pub struct ResolveZCodePluginsOptions {
    /// A configuration that is loaded already.
    pub config_result: Option<Arc<ConfigResult>>,
    /// The environment (default: the process's).
    pub env: Option<EnvRecord>,
    /// Gets the warnings about bundled plugins that could not be brought up to date.
    pub logger: Option<Arc<dyn Logger>>,
    /// Further directories of official plugins.
    pub official_plugin_roots: Vec<String>,
    /// The plugin storage (default: below the configured storage).
    pub plugin_storage_root: Option<String>,
    /// An explicit project configuration file.
    pub project_config_path: Option<String>,
    /// Leaves the user's configuration out.
    pub skip_user_config: bool,
    /// The user's configuration file.
    pub user_config_path: Option<String>,
    /// The workspace (default: the working directory).
    pub working_directory: Option<String>,
}

/// Whose configuration file a setting is written to.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum PluginSettingScope {
    /// The user's.
    #[default]
    User,
    /// The workspace's.
    Workspace,
}

/// What switching a plugin on or off did.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SetZCodePluginEnabledResult {
    pub enabled: bool,
    /// The file that was written.
    pub path: String,
    pub plugin: PluginMetadata,
}

/// Why the last refresh of a marketplace failed.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ZCodeMarketplaceRefreshFailure {
    pub code: Value,
    pub failed_at: Value,
    pub message: Value,
}

/// A marketplace as it is listed.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ZCodeMarketplaceSummaryData {
    pub id: String,
    pub name: String,
    pub source: MarketplaceSource,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub last_updated: Option<String>,
    pub plugin_count: Value,
    pub is_official: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub refresh_failure: Option<ZCodeMarketplaceRefreshFailure>,
    /// The names of the plugins the store features.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub featured: Option<Vec<String>>,
}

/// A plugin of a marketplace's directory.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ZCodeAvailablePluginData {
    pub id: String,
    pub name: String,
    pub marketplace: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub version: Option<String>,
    pub installed: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub component_types: Option<Vec<String>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub hook_details: Option<Vec<PluginHookDetail>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub listing: Option<PluginStoreListing>,
}

/// An installed plugin.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ZCodeInstalledPluginData {
    pub id: String,
    pub name: String,
    pub marketplace: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub version: Option<String>,
    pub enabled: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub scope: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub install_path: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub installed_at: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub component_types: Option<Vec<String>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub hook_details: Option<Vec<PluginHookDetail>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub update_status: Option<PluginUpdateStatus>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub latest_version: Option<String>,
    /// From the marketplace's directory; none when the marketplace was removed.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub listing: Option<PluginStoreListing>,
}

/// Everything the plugin page shows.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ZCodePluginsOverviewData {
    pub marketplaces: Vec<ZCodeMarketplaceSummaryData>,
    pub available_plugins: Vec<ZCodeAvailablePluginData>,
    pub installed_plugins: Vec<ZCodeInstalledPluginData>,
    /// The bundled plugins the user removed.
    pub restorable_builtins: Vec<ZCodeAvailablePluginData>,
    pub diagnostics: Vec<PluginDiagnostic>,
}

/// What refreshing marketplaces did.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ZCodeMarketplaceUpdateData {
    pub diagnostics: Vec<PluginDiagnostic>,
    pub marketplaces: Vec<ZCodeMarketplaceSummaryData>,
}

/// A marketplace to add.
#[derive(Clone, Copy, Default)]
pub struct AddZCodeMarketplaceInput<'a> {
    /// Only says what would be added.
    pub dry_run: bool,
    /// As the user wrote it.
    pub source: &'a str,
    /// The directories to check out, for git and GitHub.
    pub sparse_paths: &'a [String],
}

/// A plugin to install.
#[derive(Clone, Copy, Default)]
pub struct InstallZCodeMarketplacePluginInput<'a> {
    /// Only says what would stop it.
    pub dry_run: bool,
    pub marketplace: &'a str,
    pub plugin_name: &'a str,
}

/// A plugin to uninstall: its id, or its name and its marketplace.
#[derive(Clone, Copy, Default)]
pub struct UninstallZCodeMarketplacePluginInput<'a> {
    pub plugin_id: Option<&'a str>,
    pub plugin_name: Option<&'a str>,
    pub marketplace: Option<&'a str>,
    /// Leaves its files where they are (`removeCache: false`).
    pub keep_cache: bool,
    /// Leaves its data directory (`plugins uninstall --keep-data`).
    pub keep_data: bool,
}

/// What an installation did.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ZCodePluginInstallData {
    /// The ids of the plugin and of what it needs, the needed ones first.
    pub dependency_closure: Vec<String>,
    pub installed_plugins: Vec<ZCodeInstalledPluginData>,
    pub diagnostics: Vec<PluginDiagnostic>,
}

impl ZCodePluginInstallData {
    fn nothing(diagnostics: Vec<PluginDiagnostic>) -> ZCodePluginInstallData {
        ZCodePluginInstallData {
            dependency_closure: Vec::new(),
            installed_plugins: Vec::new(),
            diagnostics,
        }
    }
}

/// What an update did.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ZCodePluginUpdateData {
    #[serde(flatten)]
    pub install: ZCodePluginInstallData,
    pub previous_version: String,
}

/// Options of a plugin to write.
#[derive(Clone, Copy)]
pub struct ConfigureZCodePluginInput<'a> {
    /// The options to remove.
    pub clear_option_keys: &'a [String],
    /// Only looks for the plugin.
    pub dry_run: bool,
    /// The options to set; what is no text, number or boolean is left out.
    pub options: &'a Map<String, Value>,
    /// A full id, or a name only one plugin has.
    pub plugin_id: &'a str,
    pub scope: PluginSettingScope,
}

/// What was reset.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ResetZCodePluginConfigResult {
    /// The file of the scope.
    pub path: String,
    pub plugin_id: String,
}

/// What to check: a source, or else a plugin of a marketplace.
#[derive(Clone, Copy, Default)]
pub struct ValidateZCodePluginInput<'a> {
    pub marketplace: Option<&'a str>,
    pub plugin_name: Option<&'a str>,
    /// A marketplace as the user wrote it.
    pub source: Option<&'a str>,
}

struct PluginContext {
    config_result: Arc<ConfigResult>,
    plugin_storage_root: String,
    working_directory: String,
}

fn bundled_error(error: OfficialPluginError) -> PluginError {
    PluginError::new(error.message)
}

fn config_error(error: ConfigFileError) -> PluginError {
    PluginError::new(error.message)
}

fn js_trim(text: &str) -> &str {
    text.trim_matches(is_js_whitespace)
}

fn non_empty(text: Option<&str>) -> Option<String> {
    text.filter(|text| !text.is_empty()).map(str::to_string)
}

/// The number of plugins a user can see. The host the browser and the computer plugin share is in
/// the official directory and is no plugin of the store. Only that name counts: a plugin of
/// another marketplace may well come without a store entry.
fn count_visible_marketplace_plugins(
    marketplace_id: &str,
    plugins: &[PluginMarketplaceEntry],
) -> usize {
    let hidden = |entry: &&PluginMarketplaceEntry| {
        marketplace_id == ZCODE_OFFICIAL_PLUGIN_MARKETPLACE
            && entry.name == OFFICIAL_NODE_REPL_HOST_PLUGIN_NAME
    };
    plugins.iter().filter(|entry| !hidden(entry)).count()
}

/// Finds and loads the plugins.
pub fn resolve_zcode_plugins(
    options: &ResolveZCodePluginsOptions,
    host: &ZCodePluginsHost,
) -> Result<PluginLoadOutcome, PluginError> {
    load_plugins(&resolve_plugin_context(options, host), options, host)
}

fn load_plugins(
    context: &PluginContext,
    options: &ResolveZCodePluginsOptions,
    host: &ZCodePluginsHost,
) -> Result<PluginLoadOutcome, PluginError> {
    let input = OfficialPluginRootsInput {
        extra_roots: &options.official_plugin_roots,
        logger: options.logger.as_deref(),
        storage_root: &context.plugin_storage_root,
    };
    let roots = resolve_official_plugin_roots(&input, &host.bundled).map_err(bundled_error)?;
    let env = env_of(options, host).iter();
    let env = env.map(|(name, value)| (name.clone(), Some(value.clone())));
    let request = PluginDiscoverRequest {
        config: context.config_result.config.plugins.clone(),
        env: Some(env.collect()),
        official_plugins_enabled_by_default: Some(
            default_enabled_official_plugin_ids().into_iter().collect(),
        ),
        official_plugin_roots: Some(roots),
        storage_root: context.plugin_storage_root.clone(),
        trace: None,
        working_directory: context.working_directory.clone(),
    };
    discover_node_plugins_sync(&request, &host.marketplaces.cwd, &CancelToken::new())
}

fn env_of<'a>(
    options: &'a ResolveZCodePluginsOptions,
    host: &'a ZCodePluginsHost,
) -> &'a EnvRecord {
    options.env.as_ref().unwrap_or(&host.marketplaces.env)
}

/// The newest version and commit a directory names for a plugin.
#[derive(Default)]
struct LatestPin {
    version: Option<String>,
    sha: Option<String>,
}

/// The marketplaces, their plugins, the installed ones and the ones that can be brought back.
pub fn get_zcode_plugins_overview(
    options: &ResolveZCodePluginsOptions,
    host: &ZCodePluginsHost,
) -> Result<ZCodePluginsOverviewData, PluginError> {
    let context = resolve_plugin_context(options, host);
    let storage_root = context.plugin_storage_root.as_str();
    let plugins_config = &context.config_result.config.plugins;
    ensure_default_plugin_marketplaces(storage_root, &host.marketplaces)?;
    let outcome = load_plugins(&context, options, host)?;
    let known = load_known_marketplaces_sync(storage_root)?;
    let declared = resolve_declared_marketplace_sources(&context.config_result);
    let installed = list_installed_plugin_records(storage_root)?;
    let installed_ids: HashSet<&str> = installed.iter().map(InstalledPluginRecord::id).collect();

    let mut marketplaces = Vec::new();
    let mut available_plugins = Vec::new();
    let mut latest_pins: HashMap<String, LatestPin> = HashMap::new();
    let mut listings: HashMap<String, PluginStoreListing> = HashMap::new();
    for (record, use_cached_manifest) in resolve_effective_marketplace_records(&declared, &known) {
        // A stored directory belongs to one source: under the same id with another source it
        // would show the plugins of something else.
        let manifest = if use_cached_manifest {
            load_marketplace_manifest_sync(storage_root, record.id())?
        } else {
            None
        };
        let count = manifest
            .as_ref()
            .map(|manifest| count_visible_marketplace_plugins(record.id(), &manifest.plugins));
        let (entries, featured) = manifest
            .map(|manifest| (manifest.plugins, manifest.featured))
            .unwrap_or_default();
        marketplaces.push(to_marketplace_summary_data(&record, featured, count));
        for entry in entries {
            let data = to_available_plugin_data(&entry, record.id(), &installed_ids);
            let pin = LatestPin {
                version: non_empty(entry.version.as_deref()),
                sha: read_plugin_source_identity_pin(entry.source.as_ref()),
            };
            latest_pins.insert(data.id.clone(), pin);
            if let Some(listing) = entry.listing {
                listings.insert(data.id.clone(), listing);
            }
            available_plugins.push(data);
        }
    }

    let suppressed = |id: &str| plugins_config.suppressed_builtins.iter().any(|it| it == id);
    let cua_enabled = is_zcode_cua_internal_feature_enabled(env_of(options, host));
    let restorable_builtins = official_plugin_definitions()
        .iter()
        .filter(|definition| suppressed(&definition.id()))
        .filter(|definition| definition.id() != ZCODE_CUA_OFFICIAL_PLUGIN_ID || cua_enabled)
        .map(to_restorable_plugin_data)
        .collect();

    let installed_plugins = installed.iter().map(|record| {
        let enabled = plugins_config.enabled_plugins.get(record.id()).copied();
        let mut loaded = outcome.plugins.iter().rev();
        let loaded = loaded.find(|plugin| plugin.id == record.id());
        let mut data = to_installed_plugin_data(record, enabled.unwrap_or(false), loaded);
        let no_pin = LatestPin::default();
        let pin = latest_pins.get(record.id()).unwrap_or(&no_pin);
        data.update_status = Some(compare_plugin_update(&ComparePluginUpdateInput {
            installed_version: data.version.as_deref(),
            installed_sha: read_plugin_source_identity_pin(record.0.get("source")).as_deref(),
            latest_version: pin.version.as_deref(),
            latest_sha: pin.sha.as_deref(),
        }));
        // Without a version the short commit says that there is something else.
        let short_sha = || pin.sha.as_ref().map(|sha| sha.chars().take(7).collect());
        data.latest_version = pin.version.clone().or_else(short_sha);
        data.listing = listings.get(record.id()).cloned();
        data
    });
    let installed_plugins = installed_plugins.collect();

    let mut diagnostics = outcome.diagnostics;
    diagnostics.extend(marketplace_declaration_diagnostics(&declared, &known));
    diagnostics.extend(known.iter().filter_map(refresh_failure_diagnostic));
    Ok(ZCodePluginsOverviewData {
        marketplaces,
        available_plugins,
        installed_plugins,
        restorable_builtins,
        diagnostics,
    })
}

/// Fills in the icons of the cached Claude marketplace. Nothing waits for it and no error of it is
/// shown: the icons are an extra. Only the writing takes the lock of the storage.
pub fn enrich_cached_claude_marketplace_icons_for_overview(
    options: &ResolveZCodePluginsOptions,
    host: &ZCodePluginsHost,
) -> JoinHandle<()> {
    let storage_root = resolve_plugin_context(options, host).plugin_storage_root;
    let host = host.marketplaces.clone();
    std::thread::spawn(move || {
        let _ = enrich_cached_claude_marketplace_icons(
            &storage_root,
            &host,
            Some(&|write| with_plugin_storage_lock(&storage_root, write)),
        );
    })
}

/// The plugins with the names the store shows for them.
pub fn list_zcode_plugins(
    options: &ResolveZCodePluginsOptions,
    host: &ZCodePluginsHost,
) -> Result<PluginLoadOutcome, PluginError> {
    let context = resolve_plugin_context(options, host);
    let mut outcome = load_plugins(&context, options, host)?;
    outcome.plugin_listings_by_id = Some(load_plugin_listings_by_id(&context.plugin_storage_root)?);
    Ok(outcome)
}

/// The store entries by full id: those of the bundled plugins, then those of the stored
/// directories.
fn load_plugin_listings_by_id(
    storage_root: &str,
) -> Result<JsRecord<PluginStoreListing>, PluginError> {
    let mut listings = JsRecord::new();
    for definition in official_plugin_definitions() {
        if let Some(listing) = definition_listing(definition) {
            listings.insert(definition.id(), listing);
        }
    }
    for marketplace in load_known_marketplaces_sync(storage_root)? {
        let manifest = load_marketplace_manifest_sync(storage_root, marketplace.id())?;
        for entry in manifest
            .map(|manifest| manifest.plugins)
            .unwrap_or_default()
        {
            if let Some(listing) = entry.listing {
                listings.insert(format!("{}@{}", entry.name, marketplace.id()), listing);
            }
        }
    }
    Ok(listings)
}

fn definition_listing(definition: &OfficialPluginDefinition) -> Option<PluginStoreListing> {
    let mut entry = Map::new();
    entry.insert("name".to_string(), json!(definition.name));
    entry.extend(definition.listing.clone()?);
    parse_entry_store_listing(&entry)
}

/// Switches a plugin on or off in the file of the scope.
pub fn set_zcode_plugin_enabled(
    plugin: &str,
    enabled: bool,
    scope: PluginSettingScope,
    options: &ResolveZCodePluginsOptions,
    host: &ZCodePluginsHost,
) -> Result<SetZCodePluginEnabledResult, PluginError> {
    let context = resolve_plugin_context(options, host);
    let outcome = load_plugins(&context, options, host)?;
    let mut plugin = resolve_plugin_selector(plugin, &outcome.plugins)?.clone();
    let path = resolve_plugin_config_path(options, scope, &context, &host.marketplaces.cwd);
    let patch = update_plugin_enabled_in_file_config(&path, &plugin.id, enabled, &host.home)
        .map_err(config_error)?;
    plugin.enabled = patch.enabled;
    Ok(SetZCodePluginEnabledResult {
        enabled: patch.enabled,
        path: patch.path,
        plugin,
    })
}

/// Adds a marketplace and stores its directory.
pub fn add_zcode_plugin_marketplace(
    input: &AddZCodeMarketplaceInput<'_>,
    options: &ResolveZCodePluginsOptions,
    host: &ZCodePluginsHost,
    cancel: &CancelToken,
) -> Result<ZCodeMarketplaceSummaryData, PluginError> {
    let context = resolve_plugin_context(options, host);
    let source = parse_marketplace_source_input(input.source, &host.marketplaces)?;
    let source = apply_sparse_paths(source, input.sparse_paths)?;
    if input.dry_run {
        return Ok(ZCodeMarketplaceSummaryData {
            id: "dry-run".to_string(),
            name: "dry-run".to_string(),
            source,
            description: None,
            last_updated: None,
            plugin_count: json!(0),
            is_official: false,
            refresh_failure: None,
            featured: None,
        });
    }
    let input = AddMarketplaceInput {
        expected_id: None,
        source: &source,
        storage_root: &context.plugin_storage_root,
        trusted_id: None,
    };
    let record = add_marketplace(&input, &host.marketplaces, cancel)?;
    Ok(to_marketplace_summary_data(&record, None, None))
}

/// Forgets a marketplace.
pub fn remove_zcode_plugin_marketplace(
    marketplace: &str,
    options: &ResolveZCodePluginsOptions,
    host: &ZCodePluginsHost,
) -> Result<(), PluginError> {
    let context = resolve_plugin_context(options, host);
    remove_marketplace(marketplace, &context.plugin_storage_root)
}

/// Refreshes one marketplace, which may be one the configuration declares, or all known ones.
pub fn update_zcode_plugin_marketplace(
    marketplace: Option<&str>,
    options: &ResolveZCodePluginsOptions,
    host: &ZCodePluginsHost,
    cancel: &CancelToken,
) -> Result<ZCodeMarketplaceUpdateData, PluginError> {
    let context = resolve_plugin_context(options, host);
    let storage_root = context.plugin_storage_root.as_str();
    let marketplace = marketplace.filter(|marketplace| !marketplace.is_empty());
    ensure_default_plugin_marketplaces(storage_root, &host.marketplaces)?;
    let declared = resolve_declared_marketplace_sources(&context.config_result);
    let known = load_known_marketplaces_sync(storage_root)?;
    let declared_source = |id: &str| declared.iter().find(|(declared, _)| declared == id);
    let known_record = |id: &str| known.iter().rev().find(|record| record.id() == id);
    let known_ids: Vec<&str> = known.iter().map(KnownMarketplaceRecord::id).collect();
    if let Some(id) = marketplace
        && known_record(id).is_none()
        && declared_source(id).is_none()
    {
        return Err(PluginError::new(format!("Marketplace not found: {id}")));
    }

    let mut updated = Vec::new();
    let mut diagnostics = Vec::new();
    for id in resolve_marketplace_refresh_target_ids(&known_ids, marketplace) {
        match (declared_source(&id), known_record(&id)) {
            (Some((_, source)), Some(record))
                if marketplace.is_some() && record.source() != *source =>
            {
                diagnostics.push(marketplace_source_repoint_diagnostic(&id));
            }
            (Some((_, source)), None) => {
                let input = AddMarketplaceInput {
                    expected_id: Some(&id),
                    source,
                    storage_root,
                    trusted_id: None,
                };
                match add_marketplace(&input, &host.marketplaces, cancel) {
                    Ok(record) => updated.push(record),
                    Err(error) => diagnostics.push(marketplace_refresh_diagnostic(&error, &id)),
                }
            }
            _ => updated.extend(update_marketplace(
                Some(&id),
                storage_root,
                &host.marketplaces,
                cancel,
            )?),
        }
    }

    let records = load_known_marketplaces_sync(storage_root)?;
    let selected = records
        .iter()
        .filter(|record| marketplace.is_none_or(|marketplace| record.id() == marketplace));
    diagnostics.extend(selected.filter_map(refresh_failure_diagnostic));
    let summary = |record| to_marketplace_summary_data(record, None, None);
    Ok(ZCodeMarketplaceUpdateData {
        diagnostics,
        marketplaces: updated.iter().map(summary).collect(),
    })
}

/// Installs a plugin of a marketplace with everything it needs and switches it on, in the user's
/// file and only where the user has not chosen. What the installation runs into is a diagnostic;
/// an error is a storage or a configuration file that cannot be read or written.
///
/// A bundled plugin the user removed is restored instead: the entry of its marketplace only points
/// to the cache, and a record of an installation would make the program take it for the user's.
/// The storage lock is the caller's, here and there: it cannot be taken twice.
pub fn install_zcode_marketplace_plugin(
    input: &InstallZCodeMarketplacePluginInput<'_>,
    options: &ResolveZCodePluginsOptions,
    host: &ZCodePluginsHost,
    cancel: &CancelToken,
) -> Result<ZCodePluginInstallData, PluginError> {
    let context = resolve_plugin_context(options, host);
    let storage_root = context.plugin_storage_root.as_str();
    ensure_default_plugin_marketplaces(storage_root, &host.marketplaces)?;
    if input.dry_run {
        let diagnostics = check_installation(input, &context, host, cancel)?;
        return Ok(ZCodePluginInstallData::nothing(diagnostics));
    }

    let plugins = &context.config_result.config.plugins;
    let plugin_id = format!("{}@{}", input.plugin_name, input.marketplace);
    let manifest = load_marketplace_manifest_sync(storage_root, input.marketplace)?;
    let mut entries = manifest.iter().flat_map(|manifest| &manifest.plugins);
    let entry = entries.find(|entry| entry.name == input.plugin_name);
    let source = entry.and_then(|entry| entry.source.as_ref()?.as_str());
    if input.marketplace == ZCODE_OFFICIAL_PLUGIN_MARKETPLACE
        && plugins.suppressed_builtins.contains(&plugin_id)
        && matches!(source, Some("filesystem" | "sea"))
    {
        return install_suppressed_builtin(&plugin_id, &context, options, host);
    }

    let installed = match install_from_marketplace(input, &plugin_id, &context, host, cancel) {
        Ok(installed) => installed,
        Err(diagnostic) => return Ok(ZCodePluginInstallData::nothing(vec![diagnostic])),
    };
    let user_path = context.config_result.sources.user.path.as_str();
    if input.marketplace == ZCODE_OFFICIAL_PLUGIN_MARKETPLACE {
        // The ids are those of the bundled plugins: an old suppression would hide this one.
        for record in &installed.installed {
            remove_suppressed_builtin_in_file_config(user_path, record.id(), &host.home)
                .map_err(config_error)?;
        }
    }
    let ids: Vec<String> = installed.installed.iter().map(|r| r.id().into()).collect();
    let newly_enabled = enable_plugins_by_default_in_file_config(user_path, &ids, &host.home)
        .map_err(config_error)?
        .enabled_ids;
    let is_enabled = |id: &str| {
        newly_enabled.iter().any(|enabled| enabled == id)
            || plugins.enabled_plugins.get(id).copied().unwrap_or(false)
    };
    let records = installed.installed.iter();
    Ok(ZCodePluginInstallData {
        installed_plugins: records
            .map(|record| to_installed_plugin_data(record, is_enabled(record.id()), None))
            .collect(),
        dependency_closure: installed.closure,
        diagnostics: Vec::new(),
    })
}

/// What would stop an installation. A declared marketplace that is not stored yet is read from
/// its source.
fn check_installation(
    input: &InstallZCodeMarketplacePluginInput<'_>,
    context: &PluginContext,
    host: &ZCodePluginsHost,
    cancel: &CancelToken,
) -> Result<Vec<PluginDiagnostic>, PluginError> {
    let storage_root = context.plugin_storage_root.as_str();
    let diagnostics = match find_declared_marketplace(input.marketplace, context)? {
        DeclaredMarketplace::Repointed(diagnostic) => return Ok(vec![diagnostic]),
        DeclaredMarketplace::NotStored(source) => {
            let input = ValidateMarketplaceSourceInput {
                expected_id: Some(input.marketplace),
                plugin_name: Some(input.plugin_name),
                source: &source,
                storage_root,
            };
            validate_marketplace_source(&input, &host.marketplaces, cancel)
        }
        DeclaredMarketplace::Settled => validate_marketplace_plugin(
            input.marketplace,
            input.plugin_name,
            storage_root,
            &host.marketplaces,
        )?,
    };
    Ok(to_plugin_diagnostics(diagnostics))
}

fn install_suppressed_builtin(
    plugin_id: &str,
    context: &PluginContext,
    options: &ResolveZCodePluginsOptions,
    host: &ZCodePluginsHost,
) -> Result<ZCodePluginInstallData, PluginError> {
    restore_builtin_plugin_core(plugin_id, context, options, host)?;
    let options = without_config(options);
    let outcome = resolve_zcode_plugins(&options, host)?;
    let restored = outcome.plugins.iter().find(|plugin| plugin.id == plugin_id);
    let Some(restored) = restored else {
        return Ok(ZCodePluginInstallData::nothing(vec![diagnostic(
            PluginDiagnosticCode::PluginNotFound,
            format!("Bundled plugin could not be restored: {plugin_id}"),
            plugin_id,
        )]));
    };
    let record = builtin_plugin_record(restored, host);
    Ok(ZCodePluginInstallData {
        dependency_closure: vec![plugin_id.to_string()],
        installed_plugins: vec![to_installed_plugin_data(
            &record,
            restored.enabled,
            Some(restored),
        )],
        diagnostics: Vec::new(),
    })
}

/// Stores the marketplace when it is only declared, then installs. The scope is always the
/// user's: a record of an installation does not say which workspace it would belong to.
fn install_from_marketplace(
    input: &InstallZCodeMarketplacePluginInput<'_>,
    plugin_id: &str,
    context: &PluginContext,
    host: &ZCodePluginsHost,
    cancel: &CancelToken,
) -> Result<MarketplaceInstallResult, PluginDiagnostic> {
    let failed = |error: PluginError| marketplace_install_diagnostic(&error, plugin_id);
    let storage_root = context.plugin_storage_root.as_str();
    match find_declared_marketplace(input.marketplace, context).map_err(failed)? {
        DeclaredMarketplace::Repointed(diagnostic) => {
            return Err(PluginDiagnostic {
                plugin_id: Some(plugin_id.to_string()),
                ..diagnostic
            });
        }
        DeclaredMarketplace::NotStored(source) => {
            let input = AddMarketplaceInput {
                expected_id: Some(input.marketplace),
                source: &source,
                storage_root,
                trusted_id: None,
            };
            add_marketplace(&input, &host.marketplaces, cancel).map_err(failed)?;
        }
        DeclaredMarketplace::Settled => {}
    }
    let input = InstallMarketplacePluginInput {
        marketplace: input.marketplace,
        name: input.plugin_name,
        storage_root,
        scope: InstallScope::User,
        allow_cross_marketplaces: None,
    };
    install_marketplace_plugin(&input, &host.marketplaces, cancel).map_err(failed)
}

/// Uninstalls a plugin: an installed one with its record, cache, data and settings; a bundled one
/// by suppressing it, so that its cache is there for the details and for restoring it. `None` when
/// there is no such plugin.
///
/// The record of an installation is looked at first: a plugin of the official marketplace has an
/// id among the bundled ones, and only its record says that it was installed.
pub fn uninstall_zcode_marketplace_plugin(
    input: &UninstallZCodeMarketplacePluginInput<'_>,
    options: &ResolveZCodePluginsOptions,
    host: &ZCodePluginsHost,
) -> Result<Option<ZCodeInstalledPluginData>, PluginError> {
    let context = resolve_plugin_context(options, host);
    let storage_root = context.plugin_storage_root.as_str();
    let user_path = context.config_result.sources.user.path.as_str();
    with_plugin_storage_lock(storage_root, || {
        let plugin_id = resolve_plugin_id_for_mutation(input)?;
        let records = list_installed_plugin_records(storage_root)?;
        if records.iter().any(|record| record.id() == plugin_id) {
            let removal = UninstallMarketplacePluginOptions {
                remove_cache: !input.keep_cache,
                keep_data: input.keep_data,
            };
            let removed = uninstall_marketplace_plugin(&plugin_id, storage_root, removal)?;
            let Some(removed) = removed else {
                return Ok(None);
            };
            remove_plugin_from_file_config(user_path, removed.id(), &host.home)
                .map_err(config_error)?;
            remove_suppressed_builtin_in_file_config(user_path, removed.id(), &host.home)
                .map_err(config_error)?;
            return Ok(Some(to_installed_plugin_data(&removed, false, None)));
        }

        let outcome = load_plugins(&context, options, host)?;
        let mut plugins = outcome.plugins.iter();
        let builtin = plugins
            .find(|plugin| plugin.id == plugin_id && plugin.source == PluginSource::Official);
        let Some(builtin) = builtin else {
            return Ok(None);
        };
        // The suppression first: it alone decides, whatever fails after it.
        add_suppressed_builtin_in_file_config(user_path, &plugin_id, &host.home)
            .map_err(config_error)?;
        remove_plugin_from_file_config(user_path, &plugin_id, &host.home).map_err(config_error)?;
        if !input.keep_data {
            remove_path(&get_plugin_data_dir(storage_root, &plugin_id))?;
        }
        let record = builtin_plugin_record(builtin, host);
        Ok(Some(to_installed_plugin_data(&record, false, None)))
    })
}

/// Refreshes the marketplace of an installed plugin and installs the plugin again. Whether it is
/// on stays as the user chose.
pub fn update_zcode_marketplace_plugin(
    plugin_id: &str,
    options: &ResolveZCodePluginsOptions,
    host: &ZCodePluginsHost,
    cancel: &CancelToken,
) -> Result<ZCodePluginUpdateData, PluginError> {
    let context = resolve_plugin_context(options, host);
    let records = list_installed_plugin_records(&context.plugin_storage_root)?;
    let record = records.iter().find(|record| record.id() == plugin_id);
    let record =
        record.ok_or_else(|| PluginError::new(format!("Plugin not installed: {plugin_id}")))?;
    let previous_version = record.version().to_string();
    let marketplace = record.marketplace();
    let refreshed = update_zcode_plugin_marketplace(Some(marketplace), options, host, cancel)?;
    let mut errors = refreshed.diagnostics;
    errors.retain(|diagnostic| diagnostic.severity == PluginDiagnosticSeverity::Error);
    if !errors.is_empty() {
        return Ok(ZCodePluginUpdateData {
            install: ZCodePluginInstallData::nothing(errors),
            previous_version,
        });
    }
    let input = InstallZCodeMarketplacePluginInput {
        dry_run: false,
        marketplace,
        plugin_name: record.name(),
    };
    Ok(ZCodePluginUpdateData {
        install: install_zcode_marketplace_plugin(&input, options, host, cancel)?,
        previous_version,
    })
}

/// Checks the directory of a plugin or of a marketplace without changing anything.
pub fn validate_zcode_plugin_path(
    path: &str,
    options: &ResolveZCodePluginsOptions,
    host: &ZCodePluginsHost,
    cancel: &CancelToken,
) -> Vec<PluginDiagnostic> {
    let storage_root = resolve_plugin_context(options, host).plugin_storage_root;
    let diagnostics = validate_local_plugin_path(path, &storage_root, &host.marketplaces, cancel);
    to_plugin_diagnostics(diagnostics)
}

fn apply_sparse_paths(
    mut source: MarketplaceSource,
    sparse_paths: &[String],
) -> Result<MarketplaceSource, PluginError> {
    let paths = sparse_paths.iter().map(|path| js_trim(path));
    let paths: Vec<&str> = paths.filter(|path| !path.is_empty()).collect();
    if paths.is_empty() {
        return Ok(source);
    }
    if !matches!(source_kind(&source), "git" | "github") {
        return Err(PluginError::new(
            "--sparse only applies to git or GitHub marketplace sources",
        ));
    }
    source.insert("sparsePaths".to_string(), json!(paths));
    Ok(source)
}

/// Restores a bundled plugin the user removed. The storage lock is the caller's.
fn restore_builtin_plugin_core(
    plugin_id: &str,
    context: &PluginContext,
    options: &ResolveZCodePluginsOptions,
    host: &ZCodePluginsHost,
) -> Result<(), PluginError> {
    let env = env_of(options, host);
    if plugin_id == ZCODE_CUA_OFFICIAL_PLUGIN_ID && !is_zcode_cua_internal_feature_enabled(env) {
        // Before anything is written: the overview hides the plugin, a protocol call may name it.
        return Err(PluginError::new(
            "computer-use built-in plugin requires ZCODE_CUA_PRODUCT_HELPER to be enabled",
        ));
    }
    let user_path = context.config_result.sources.user.path.as_str();
    remove_suppressed_builtin_in_file_config(user_path, plugin_id, &host.home)
        .map_err(config_error)?;
    // The configuration as it is on disk now. The plugin is brought into the cache at once.
    let fresh = resolve_plugin_context(&without_config(options), host);
    let input = OfficialPluginRootsInput {
        extra_roots: &[],
        logger: None,
        storage_root: &fresh.plugin_storage_root,
    };
    resolve_official_plugin_roots(&input, &host.bundled).map_err(bundled_error)?;
    Ok(())
}

/// Restores a bundled plugin the user removed, under the storage lock.
pub fn restore_builtin_plugin(
    plugin_id: &str,
    options: &ResolveZCodePluginsOptions,
    host: &ZCodePluginsHost,
) -> Result<(), PluginError> {
    let storage_root = resolve_plugin_context(options, host).plugin_storage_root;
    with_plugin_storage_lock(&storage_root, || {
        let context = resolve_plugin_context(options, host);
        restore_builtin_plugin_core(plugin_id, &context, options, host)
    })
}

/// Writes the options of a plugin into the file of the scope.
pub fn configure_zcode_plugin(
    input: &ConfigureZCodePluginInput<'_>,
    options: &ResolveZCodePluginsOptions,
    host: &ZCodePluginsHost,
) -> Result<(), PluginError> {
    let mut plugin_options = input.options.clone();
    plugin_options.retain(|_, value| value.is_string() || value.is_number() || value.is_boolean());
    let clear_option_keys = normalize_plugin_option_keys(input.clear_option_keys);
    let context = resolve_plugin_context(options, host);
    let outcome = load_plugins(&context, options, host)?;
    let plugin = resolve_plugin_selector(input.plugin_id, &outcome.plugins)?;
    if input.dry_run {
        return Ok(());
    }
    let cwd = &host.marketplaces.cwd;
    update_plugin_options_in_file_config(
        &resolve_plugin_config_path(options, input.scope, &context, cwd),
        &plugin.id,
        &plugin_options,
        &clear_option_keys,
        &host.home,
    )
    .map_err(config_error)?;
    Ok(())
}

/// Removes what the file of the scope says about a plugin; from the workspace's only whether it is
/// on, because the options are a setting of their own.
pub fn reset_zcode_plugin_config(
    plugin_id: &str,
    scope: PluginSettingScope,
    options: &ResolveZCodePluginsOptions,
    host: &ZCodePluginsHost,
) -> Result<ResetZCodePluginConfigResult, PluginError> {
    let context = resolve_plugin_context(options, host);
    let path = resolve_plugin_config_path(options, scope, &context, &host.marketplaces.cwd);
    if scope == PluginSettingScope::Workspace {
        remove_plugin_enabled_from_file_config(&path, plugin_id, &host.home)
            .map_err(config_error)?;
    } else {
        remove_plugin_from_file_config(&path, plugin_id, &host.home).map_err(config_error)?;
    }
    Ok(ResetZCodePluginConfigResult {
        path,
        plugin_id: plugin_id.to_string(),
    })
}

/// Checks a marketplace by its source, or a plugin of a marketplace.
pub fn validate_zcode_plugin(
    input: &ValidateZCodePluginInput<'_>,
    options: &ResolveZCodePluginsOptions,
    host: &ZCodePluginsHost,
) -> Result<Vec<PluginDiagnostic>, PluginError> {
    let storage_root = resolve_plugin_context(options, host).plugin_storage_root;
    let marketplaces = &host.marketplaces;
    let cancel = CancelToken::new();
    ensure_default_plugin_marketplaces(&storage_root, marketplaces)?;
    let given = |text: Option<&'_ str>| non_empty(text);
    let invalid = |error: PluginError, plugin_id: &str| {
        let code = PluginDiagnosticCode::PluginMarketplaceInvalid;
        Ok(vec![diagnostic(code, error.message, plugin_id)])
    };
    if let Some(source) = given(input.source) {
        let source = match parse_marketplace_source_input(&source, marketplaces) {
            Ok(source) => source,
            Err(error) => return invalid(error, ""),
        };
        let input = ValidateMarketplaceSourceInput {
            expected_id: None,
            plugin_name: None,
            source: &source,
            storage_root: &storage_root,
        };
        let diagnostics = validate_marketplace_source(&input, marketplaces, &cancel);
        return Ok(to_plugin_diagnostics(diagnostics));
    }
    let (Some(marketplace), Some(name)) = (given(input.marketplace), given(input.plugin_name))
    else {
        return Ok(Vec::new());
    };
    let available =
        ensure_marketplace_manifest_available(&marketplace, &storage_root, marketplaces, &cancel);
    if let Err(error) = available {
        return invalid(error, &format!("{name}@{marketplace}"));
    }
    let diagnostics =
        validate_marketplace_plugin(&marketplace, &name, &storage_root, marketplaces)?;
    Ok(to_plugin_diagnostics(diagnostics))
}

/// The components of a plugin of a marketplace. `with_write_lock` is taken when the directory of
/// the marketplace has to be stored first.
pub fn describe_zcode_plugin(
    marketplace: &str,
    plugin_name: &str,
    with_write_lock: Option<WithWriteLock<'_>>,
    options: &ResolveZCodePluginsOptions,
    host: &ZCodePluginsHost,
) -> Result<DescribeMarketplacePluginResult, PluginError> {
    let storage_root = resolve_plugin_context(options, host).plugin_storage_root;
    describe_marketplace_plugin(
        marketplace,
        plugin_name,
        &storage_root,
        &host.marketplaces,
        with_write_lock,
    )
}

fn without_config(options: &ResolveZCodePluginsOptions) -> ResolveZCodePluginsOptions {
    ResolveZCodePluginsOptions {
        config_result: None,
        ..options.clone()
    }
}

fn source_kind(source: &MarketplaceSource) -> &str {
    let kind = source.get("source").and_then(Value::as_str);
    kind.unwrap_or_default()
}

fn resolve_plugin_context(
    options: &ResolveZCodePluginsOptions,
    host: &ZCodePluginsHost,
) -> PluginContext {
    let cwd = host.marketplaces.cwd.as_str();
    let working_directory = resolve_from(
        cwd,
        options.working_directory.as_deref().unwrap_or_default(),
    );
    let config_result = options.config_result.clone().unwrap_or_else(|| {
        let env = env_of(options, host).iter();
        Arc::new(create_config(&ConfigFactoryOptions {
            user_config_path: options.user_config_path.clone(),
            project_config_path: options.project_config_path.clone(),
            working_directory: Some(working_directory.clone()),
            env: env
                .map(|(name, value)| (name.clone(), value.clone()))
                .collect(),
            skip_user_config: options.skip_user_config,
            home: host.home.clone(),
            ..ConfigFactoryOptions::default()
        }))
    });
    let plugin_storage_root = options.plugin_storage_root.clone().unwrap_or_else(|| {
        let storage_root = resolve_path(&config_result.config.storage.dir, &host.home);
        get_plugin_storage_root(&get_cli_storage_root(&storage_root))
    });
    PluginContext {
        config_result,
        plugin_storage_root,
        working_directory,
    }
}

/// The marketplaces the configuration declares, by id. A relative path starts at the directory of
/// the user's file.
fn resolve_declared_marketplace_sources(
    config_result: &ConfigResult,
) -> Vec<(String, MarketplaceSource)> {
    let base_directory = dirname(&config_result.sources.plugins.paths.user);
    let declarations = config_result.config.plugins.extra_known_marketplaces.iter();
    declarations
        .map(|(id, declaration)| {
            let source = json!(declaration.source);
            let mut source = source.as_object().cloned().unwrap_or_default();
            if matches!(source_kind(&source), "file" | "directory") {
                let path = source.get("path").and_then(Value::as_str);
                let path = resolve_from(&base_directory, path.unwrap_or_default());
                source.insert("path".to_string(), json!(path));
            }
            (id.clone(), source)
        })
        .collect()
}

/// The known marketplaces and the declared ones, each with whether its stored directory counts.
fn resolve_effective_marketplace_records(
    declared: &[(String, MarketplaceSource)],
    known: &[KnownMarketplaceRecord],
) -> Vec<(KnownMarketplaceRecord, bool)> {
    let mut records: Vec<(KnownMarketplaceRecord, bool)> = known
        .iter()
        .map(|record| {
            let declaration = declared.iter().find(|(id, _)| id == record.id());
            match declaration {
                // An official id is reserved: a declaration with another source is reported and
                // changes nothing.
                Some((id, source))
                    if record.source() != *source && !is_official_marketplace_id(id) =>
                {
                    (declared_marketplace_record(id, source), false)
                }
                _ => (record.clone(), true),
            }
        })
        .collect();
    for (id, source) in declared {
        if !known.iter().any(|record| record.id() == id) && !is_official_marketplace_id(id) {
            records.push((declared_marketplace_record(id, source), false));
        }
    }
    records
}

fn marketplace_declaration_diagnostics(
    declared: &[(String, MarketplaceSource)],
    known: &[KnownMarketplaceRecord],
) -> Vec<PluginDiagnostic> {
    let same = |id: &str, source: &MarketplaceSource| {
        let mut known = known.iter().rev();
        let record = known.find(|record| record.id() == id);
        record.is_some_and(|record| record.source() == *source)
    };
    let conflicts = declared
        .iter()
        .filter(|(id, source)| is_official_marketplace_id(id) && !same(id, source));
    conflicts
        .map(|(id, _)| PluginDiagnostic {
            severity: PluginDiagnosticSeverity::Warning,
            ..diagnostic(
                PluginDiagnosticCode::PluginMarketplaceDeclarationReserved,
                format!(
                    "Workspace marketplace declaration \"{id}\" uses a reserved official id and was ignored. Use a different marketplace id for project declarations."
                ),
                id,
            )
        })
        .collect()
}

fn declared_marketplace_record(id: &str, source: &MarketplaceSource) -> KnownMarketplaceRecord {
    let mut record = Map::new();
    record.insert("id".to_string(), json!(id));
    record.insert("source".to_string(), Value::Object(source.clone()));
    record.insert("name".to_string(), json!(id));
    record.insert("addedAt".to_string(), json!(""));
    record.insert("pluginCount".to_string(), json!(0));
    KnownMarketplaceRecord(record)
}

/// What the configuration says about a marketplace, beside what the storage holds of it.
enum DeclaredMarketplace {
    /// It is not declared, or stored from the declared source.
    Settled,
    /// It is declared and not stored; its source.
    NotStored(MarketplaceSource),
    /// It is stored from another source than the declared one.
    Repointed(PluginDiagnostic),
}

fn find_declared_marketplace(
    marketplace: &str,
    context: &PluginContext,
) -> Result<DeclaredMarketplace, PluginError> {
    let storage_root = context.plugin_storage_root.as_str();
    let mut declared = resolve_declared_marketplace_sources(&context.config_result).into_iter();
    let Some((_, source)) = declared.find(|(id, _)| id == marketplace) else {
        return Ok(DeclaredMarketplace::Settled);
    };
    let known = load_known_marketplaces_sync(storage_root)?;
    let known = known.iter().find(|record| record.id() == marketplace);
    if known.is_some_and(|record| record.source() != source) {
        let diagnostic = marketplace_source_repoint_diagnostic(marketplace);
        return Ok(DeclaredMarketplace::Repointed(diagnostic));
    }
    let is_stored =
        known.is_some() && load_marketplace_manifest_sync(storage_root, marketplace)?.is_some();
    Ok(if is_stored {
        DeclaredMarketplace::Settled
    } else {
        DeclaredMarketplace::NotStored(source)
    })
}

/// A bundled plugin in the form of an installed one.
fn builtin_plugin_record(
    plugin: &PluginMetadata,
    host: &ZCodePluginsHost,
) -> InstalledPluginRecord {
    let now = to_iso(host.marketplaces.clock.wall_ms());
    let members = [
        ("id", plugin.id.as_str()),
        ("name", plugin.name.as_str()),
        ("marketplace", plugin.marketplace.as_str()),
        ("version", plugin.version.as_deref().unwrap_or_default()),
        ("installPath", plugin.root_path.as_str()),
        ("installedAt", now.as_str()),
        ("updatedAt", now.as_str()),
        ("scope", "user"),
    ];
    let members = members.map(|(key, value)| (key.to_string(), json!(value)));
    InstalledPluginRecord(members.into_iter().collect())
}

fn resolve_plugin_id_for_mutation(
    input: &UninstallZCodeMarketplacePluginInput<'_>,
) -> Result<String, PluginError> {
    if let Some(plugin_id) = non_empty(input.plugin_id) {
        return Ok(plugin_id);
    }
    match (non_empty(input.plugin_name), non_empty(input.marketplace)) {
        (Some(name), Some(marketplace)) => Ok(format!("{name}@{marketplace}")),
        _ => Err(PluginError::new(
            "pluginId or pluginName + marketplace is required",
        )),
    }
}

/// The keys without white space around them, without empty ones, each once.
fn normalize_plugin_option_keys(keys: &[String]) -> Vec<String> {
    let mut seen = HashSet::new();
    let keys = keys.iter().map(|key| js_trim(key));
    keys.filter(|key| !key.is_empty() && seen.insert(*key))
        .map(str::to_string)
        .collect()
}

/// The plugin a user means: a full id, or a name only one plugin has.
fn resolve_plugin_selector<'a>(
    selector: &str,
    plugins: &'a [PluginMetadata],
) -> Result<&'a PluginMetadata, PluginError> {
    let selector = js_trim(selector);
    if let Some(plugin) = plugins.iter().find(|plugin| plugin.id == selector) {
        return Ok(plugin);
    }
    let mut named = plugins.iter().filter(|plugin| plugin.name == selector);
    match (named.next(), named.next()) {
        (Some(plugin), None) => Ok(plugin),
        (Some(_), Some(_)) => Err(PluginError::new(format!(
            "Plugin name is ambiguous, use full plugin id: {selector}"
        ))),
        _ => Err(PluginError::new(format!("Plugin not found: {selector}"))),
    }
}

fn to_marketplace_summary_data(
    record: &KnownMarketplaceRecord,
    featured: Option<Vec<String>>,
    plugin_count: Option<usize>,
) -> ZCodeMarketplaceSummaryData {
    let member = |key: &str| record.0.get(key).cloned().unwrap_or_default();
    let failure = record
        .0
        .get("lastRefreshFailure")
        .and_then(Value::as_object);
    let failure_member = |failure: &Map<String, Value>, key: &str| {
        let value = failure.get(key);
        value.cloned().unwrap_or_default()
    };
    ZCodeMarketplaceSummaryData {
        id: record.id().to_string(),
        name: record.text("name").unwrap_or_default().to_string(),
        source: record.source(),
        description: non_empty(record.text("description")),
        last_updated: non_empty(record.text("lastUpdated")),
        plugin_count: plugin_count.map_or_else(|| member("pluginCount"), |count| json!(count)),
        is_official: is_official_marketplace_id(record.id()),
        refresh_failure: failure.map(|failure| ZCodeMarketplaceRefreshFailure {
            code: failure_member(failure, "code"),
            failed_at: failure_member(failure, "failedAt"),
            message: failure_member(failure, "message"),
        }),
        featured: featured.filter(|featured| !featured.is_empty()),
    }
}

fn to_available_plugin_data(
    entry: &PluginMarketplaceEntry,
    marketplace: &str,
    installed_ids: &HashSet<&str>,
) -> ZCodeAvailablePluginData {
    let id = format!("{}@{marketplace}", entry.name);
    ZCodeAvailablePluginData {
        installed: installed_ids.contains(id.as_str()),
        id,
        name: entry.name.clone(),
        marketplace: marketplace.to_string(),
        description: non_empty(entry.description.as_deref()),
        version: non_empty(entry.version.as_deref()),
        component_types: Some(infer_component_types(&entry.raw)),
        hook_details: None,
        listing: entry.listing.clone(),
    }
}

fn to_restorable_plugin_data(definition: &OfficialPluginDefinition) -> ZCodeAvailablePluginData {
    let types = definition.component_types.iter();
    let types: Vec<String> = types.map(|name| name.to_string()).collect();
    ZCodeAvailablePluginData {
        id: definition.id(),
        name: definition.name.to_string(),
        marketplace: ZCODE_OFFICIAL_PLUGIN_MARKETPLACE.to_string(),
        description: None,
        version: Some(definition.version.to_string()),
        installed: false,
        component_types: (!types.is_empty()).then_some(types),
        hook_details: None,
        listing: definition_listing(definition),
    }
}

fn to_installed_plugin_data(
    record: &InstalledPluginRecord,
    enabled: bool,
    loaded: Option<&PluginMetadata>,
) -> ZCodeInstalledPluginData {
    let text = |key: &str| record.text(key).map(str::to_string);
    ZCodeInstalledPluginData {
        id: record.id().to_string(),
        name: record.name().to_string(),
        marketplace: record.marketplace().to_string(),
        description: non_empty(loaded.and_then(|loaded| loaded.description.as_deref())),
        version: loaded
            .and_then(|loaded| loaded.version.clone())
            .or_else(|| text("version")),
        enabled,
        scope: text("scope"),
        install_path: text("installPath"),
        installed_at: text("installedAt"),
        component_types: loaded.map(infer_component_types_from_metadata),
        hook_details: loaded.map(|loaded| loaded.hook_details.clone()),
        update_status: None,
        latest_version: None,
        listing: None,
    }
}

/// What a plugin has, by the members of its directory entry.
fn infer_component_types(raw: &Map<String, Value>) -> Vec<String> {
    let members = [
        ("agents", "agent"),
        ("commands", "command"),
        ("skills", "skill"),
        ("hooks", "hook"),
        ("mcpServers", "mcp"),
        ("lspServers", "lsp"),
    ];
    let present = members.iter().filter(|(key, _)| raw.contains_key(*key));
    let mut types: Vec<String> = present.map(|(_, name)| name.to_string()).collect();
    let declared = raw.get("componentTypes").and_then(Value::as_array);
    if declared.is_some_and(|declared| declared.contains(&json!("ui"))) {
        types.push("ui".to_string());
    }
    types
}

/// What a loaded plugin has. Agents come from their directory; the manifest need not name them.
fn infer_component_types_from_metadata(plugin: &PluginMetadata) -> Vec<String> {
    let mut groups = plugin.components.iter();
    let has_agents =
        groups.any(|group| group.kind == PluginComponentKind::Agent && !group.items.is_empty());
    let has_servers =
        !plugin.declared_mcp_server_names.is_empty() || !plugin.mcp_server_names.is_empty();
    let surfaces = plugin.ui_surfaces.as_ref();
    let types = [
        (has_agents, "agent"),
        (plugin.command_root_count > 0, "command"),
        (
            plugin.skill_root_count > 0 || plugin.skill_count > 0,
            "skill",
        ),
        (has_servers, "mcp"),
        (!plugin.hook_details.is_empty(), "hook"),
        (surfaces.is_some_and(|surfaces| !surfaces.is_empty()), "ui"),
    ];
    let present = types.iter().filter(|(present, _)| *present);
    present.map(|(_, name)| name.to_string()).collect()
}

/// The file a setting of the scope is written to. The workspace's is always the one of the
/// workspace itself: a file of a directory above it may be loaded too and is not meant.
fn resolve_plugin_config_path(
    options: &ResolveZCodePluginsOptions,
    scope: PluginSettingScope,
    context: &PluginContext,
    cwd: &str,
) -> String {
    let sources = &context.config_result.sources;
    if scope == PluginSettingScope::User {
        return sources.user.path.clone();
    }
    let project_directory = join(&context.working_directory, PROJECT_DIR_NAME);
    let workspace_path = join(&project_directory, PROJECT_DIR_CONFIG_FILE);
    let explicit = options.project_config_path.iter();
    let mut paths = explicit
        .filter(|path| !path.is_empty())
        .chain(&sources.project.paths);
    let existing = paths.find(|path| resolve_from(cwd, path) == workspace_path);
    existing.cloned().unwrap_or(workspace_path)
}

/// Whether a path is the configuration file of a project's directory.
pub fn is_workspace_plugin_config_path(path: &str, windows: bool) -> bool {
    let separators: &[char] = if windows { &['/', '\\'] } else { &['/'] };
    let mut names = path
        .trim_end_matches(separators)
        .rsplit(separators)
        .filter(|name| !name.is_empty());
    let mut is_next = |expected: &str| {
        names.next().is_some_and(|name| {
            name == expected || (windows && name.to_lowercase() == expected.to_lowercase())
        })
    };
    is_next(PROJECT_DIR_CONFIG_FILE) && is_next(PROJECT_DIR_NAME)
}

/// The marketplaces to refresh: the named one, else the known ones. A declared one is fetched only
/// when it is named, or a refresh would store what any workspace declares.
pub fn resolve_marketplace_refresh_target_ids(
    known_ids: &[&str],
    marketplace: Option<&str>,
) -> Vec<String> {
    if let Some(marketplace) = marketplace.filter(|marketplace| !marketplace.is_empty()) {
        return vec![marketplace.to_string()];
    }
    let mut seen = HashSet::new();
    let ids = known_ids.iter().filter(|id| seen.insert(**id));
    ids.map(|id| id.to_string()).collect()
}

fn diagnostic(code: PluginDiagnosticCode, message: String, plugin_id: &str) -> PluginDiagnostic {
    PluginDiagnostic {
        code,
        message,
        path: None,
        plugin_id: non_empty(Some(plugin_id)),
        severity: PluginDiagnosticSeverity::Error,
    }
}

/// The diagnostics of the adapter without their paths.
fn to_plugin_diagnostics(diagnostics: Vec<PluginDiagnostic>) -> Vec<PluginDiagnostic> {
    let diagnostics = diagnostics.into_iter();
    diagnostics
        .map(|diagnostic| PluginDiagnostic {
            path: None,
            plugin_id: non_empty(diagnostic.plugin_id.as_deref()),
            ..diagnostic
        })
        .collect()
}

fn marketplace_install_diagnostic(error: &PluginError, plugin_id: &str) -> PluginDiagnostic {
    let message = error.message.as_str();
    let has = |part: &str| message.contains(part);
    let code = if let Some(code) = get_plugin_source_diagnostic_code(error) {
        code
    } else if message.starts_with("Plugin not found:") {
        PluginDiagnosticCode::PluginNotFound
    } else if has("Cross-marketplace dependency") {
        PluginDiagnosticCode::PluginDependencyCrossMarketplace
    } else if has("dependency cycle") {
        PluginDiagnosticCode::PluginDependencyCycle
    } else if has("Dependency not found") || has("Marketplace not found for dependency") {
        PluginDiagnosticCode::PluginDependencyMissing
    } else if has("source is recognized but not supported") {
        PluginDiagnosticCode::PluginMarketplaceSourceUnsupported
    } else {
        PluginDiagnosticCode::PluginMarketplaceInvalid
    };
    diagnostic(code, message.to_string(), plugin_id)
}

fn refresh_failure_diagnostic(record: &KnownMarketplaceRecord) -> Option<PluginDiagnostic> {
    let failure = record.0.get("lastRefreshFailure")?.as_object()?;
    let code = failure.get("code").cloned().unwrap_or_default();
    let code = serde_json::from_value(code);
    let message = failure.get("message").and_then(Value::as_str);
    Some(diagnostic(
        code.unwrap_or(PluginDiagnosticCode::PluginMarketplaceInvalid),
        message.unwrap_or_default().to_string(),
        record.id(),
    ))
}

fn marketplace_source_repoint_diagnostic(marketplace_id: &str) -> PluginDiagnostic {
    diagnostic(
        PluginDiagnosticCode::PluginMarketplaceInvalid,
        format!(
            "Workspace marketplace declaration \"{marketplace_id}\" conflicts with an existing Host source. Remove the existing marketplace or use a different marketplace id before materializing it."
        ),
        marketplace_id,
    )
}

fn marketplace_refresh_diagnostic(error: &PluginError, marketplace_id: &str) -> PluginDiagnostic {
    let code = get_plugin_source_diagnostic_code(error);
    diagnostic(
        code.unwrap_or(PluginDiagnosticCode::PluginMarketplaceInvalid),
        error.message.clone(),
        marketplace_id,
    )
}

#[cfg(test)]
pub(crate) mod tests {
    use std::cell::Cell;
    use std::collections::BTreeMap;
    use std::path::Path;

    use zc_rt::CancelReason;
    use zc_shared::data_root::ZCODE_DATA_ROOT_DIR_NAME;

    use super::*;
    use crate::app::bundled_plugins::candidate_base_dirs;
    use crate::app::official_plugin_cache_fs::probe::{scratch, with_nodes_texts};
    use crate::app::official_plugin_runtime::PluginHostProcess;

    const VIEWS: &str = include_str!("../../../lanes/t23/plugins_views_probe.out");
    const CHANGES: &str = include_str!("../../../lanes/t23/plugins_changes_probe.out");

    fn rows(record: &str, kind: &str, count: usize) -> Vec<Value> {
        let start = format!("{{\"kind\":\"{kind}\"");
        let rows = record.lines().filter(|line| line.starts_with(&start));
        let rows: Vec<Value> = rows
            .map(|line| line.replace("PROJECTDIR", PROJECT_DIR_NAME))
            .map(|line| line.replace("DATAROOT", ZCODE_DATA_ROOT_DIR_NAME))
            .map(|line| serde_json::from_str(&line).expect("a JSON row"))
            .collect();
        assert_eq!(rows.len(), count, "{kind}");
        rows
    }

    /// The files and directories below `root`.
    fn dump(root: &Path, prefix: &str, tree: &mut BTreeMap<String, Value>) {
        for entry in std::fs::read_dir(root).expect("a directory") {
            let path = entry.expect("an entry").path();
            let name = path.file_name().expect("a name").to_string_lossy();
            let name = format!("{prefix}{name}");
            if path.is_dir() {
                dump(&path, &format!("{name}/"), tree);
                tree.insert(name, Value::Null);
            } else {
                let text = std::fs::read_to_string(&path).expect("a text");
                tree.insert(name, json!(text));
            }
        }
    }

    /// `text` with the masks of the probe: SCRATCH and NOW (every time of this century that is not
    /// one of the fixtures').
    pub(crate) fn mask(text: &str, place: &str) -> String {
        let text = text.replace(place, "SCRATCH");
        let mut masked = String::new();
        let mut rest = text.as_str();
        while let Some(at) = rest.find("20") {
            masked.push_str(&rest[..at]);
            rest = &rest[at..];
            let bytes = rest.as_bytes();
            let shape = b"dddd-dd-ddTdd:dd:dd.dddZ";
            let is_time = bytes.len() >= shape.len()
                && shape.iter().zip(bytes).all(|(shape, byte)| match shape {
                    b'd' => byte.is_ascii_digit(),
                    other => other == byte,
                });
            let (part, length) = if is_time && &rest[..4] >= "2026" {
                ("NOW", shape.len())
            } else {
                ("20", 2)
            };
            masked.push_str(part);
            rest = &rest[length..];
        }
        masked.push_str(rest);
        // The id of a transaction, in a file whose text is a JSON string here.
        let key = r#"cacheTransactionId\": \""#;
        let mut parts = masked.split(key);
        let first = parts.next().unwrap_or_default().to_string();
        parts.fold(first, |text, part| {
            format!(
                "{text}{key}UUID{}",
                &part["01234567-0123-0123-0123-0123456789ab".len()..]
            )
        })
    }

    pub(crate) fn outcome_json(outcome: PluginLoadOutcome) -> Value {
        let mut value = json!({
            "commandRoots": outcome.command_roots,
            "diagnostics": outcome.diagnostics,
            "hooks": outcome.hooks,
            "mcpServers": outcome.mcp_servers,
            "plugins": outcome.plugins,
            "skillRoots": outcome.skill_roots,
        });
        if let Some(listings) = outcome.plugin_listings_by_id {
            value["pluginListingsById"] = json!(listings);
        }
        value
    }

    /// The process of a probe's case: the script `entry/main.js`, the working directory `root`.
    pub(crate) fn plugins_host(root: &str) -> ZCodePluginsHost {
        let process = PluginHostProcess {
            exec_path: "EXEC".to_string(),
            exec_argv: Vec::new(),
            entrypoint: Some(format!("{root}/entry/main.js")),
            cwd: root.to_string(),
            is_sea: false,
        };
        let temporary = ("TMPDIR".to_string(), format!("{root}/temporary"));
        ZCodePluginsHost {
            marketplaces: MarketplaceHost {
                env: EnvRecord::from_iter([temporary]),
                cwd: root.to_string(),
                ..MarketplaceHost::of_process()
            },
            bundled: BundledPluginsHost {
                base_dirs: candidate_base_dirs(&process, None),
                process,
                ..BundledPluginsHost::of_process()
            },
            home: format!("{root}/home"),
        }
    }

    /// Writes the files of a case below `root`: path -> text.
    pub(crate) fn write_files(root: &Path, files: &Value) {
        let place = root.display().to_string();
        let files = files.as_object().expect("files").iter();
        let files = files.map(|(path, text)| (path.as_str(), text.as_str().expect("a text")));
        let own = ["entry/main.js", "work/readme", "temporary/readme"].map(|path| (path, ""));
        for (path, text) in own.into_iter().chain(files) {
            let path = root.join(path);
            std::fs::create_dir_all(path.parent().expect("a parent")).expect("a directory");
            std::fs::write(path, text.replace("SCRATCH", &place)).expect("a file");
        }
    }

    /// Runs one recorded operation.
    fn operate(step: &Value, root: &str) -> Result<Value, PluginError> {
        let given = step["options"].to_string().replace("SCRATCH", root);
        let given: Value = serde_json::from_str(&given).expect("options");
        // A member that is null in the record is left out; one that is missing has the default.
        let text = |key: &str, default: Option<&str>| match given.get(key) {
            Some(value) => value.as_str().map(str::to_string),
            None => default.map(|path| format!("{root}/{path}")),
        };
        let list = |key: &str| -> Vec<String> {
            let list = given.get(key).cloned().unwrap_or_else(|| json!([]));
            serde_json::from_value(list).expect("a list")
        };
        let flag = |key: &str| given.get(key).and_then(Value::as_bool).unwrap_or(false);
        let env = given.get("env").cloned().unwrap_or_else(|| json!({}));
        let options = ResolveZCodePluginsOptions {
            env: Some(serde_json::from_value(env).expect("an environment")),
            official_plugin_roots: list("officialPluginRoots"),
            plugin_storage_root: text("pluginStorageRoot", Some("store")),
            project_config_path: text("projectConfigPath", None),
            skip_user_config: flag("skipUserConfig"),
            user_config_path: text("userConfigPath", Some("user/config.json")),
            working_directory: text("workingDirectory", Some("work")),
            ..ResolveZCodePluginsOptions::default()
        };
        let host = plugins_host(root);
        let cancel = CancelToken::new();
        if flag("abort") {
            cancel.cancel(CancelReason::User);
        }
        let source = text("source", None).unwrap_or_default();
        let marketplace = text("marketplace", None);
        let plugin_name = text("pluginName", None);
        let plugin_id = text("pluginId", None);
        let id = plugin_id.clone().unwrap_or_default();
        let scope = match text("scope", None).as_deref() {
            Some("workspace") => PluginSettingScope::Workspace,
            _ => PluginSettingScope::User,
        };
        match step["op"].as_str().expect("an operation") {
            "resolve" => resolve_zcode_plugins(&options, &host).map(outcome_json),
            "list" => list_zcode_plugins(&options, &host).map(outcome_json),
            "overview" => get_zcode_plugins_overview(&options, &host).map(|value| json!(value)),
            "install" => {
                let input = InstallZCodeMarketplacePluginInput {
                    dry_run: flag("dryRun"),
                    marketplace: &marketplace.expect("a marketplace"),
                    plugin_name: &plugin_name.expect("a name"),
                };
                install_zcode_marketplace_plugin(&input, &options, &host, &cancel)
                    .map(|value| json!(value))
            }
            "uninstall" => {
                let input = UninstallZCodeMarketplacePluginInput {
                    plugin_id: plugin_id.as_deref(),
                    plugin_name: plugin_name.as_deref(),
                    marketplace: marketplace.as_deref(),
                    keep_cache: given.get("removeCache") == Some(&json!(false)),
                    keep_data: flag("keepData"),
                };
                uninstall_zcode_marketplace_plugin(&input, &options, &host)
                    .map(|value| json!(value))
            }
            "refresh" => update_zcode_marketplace_plugin(&id, &options, &host, &cancel)
                .map(|value| json!(value)),
            "check-path" => {
                let path = text("path", None).expect("a path");
                let diagnostics = validate_zcode_plugin_path(&path, &options, &host, &cancel);
                Ok(json!(diagnostics))
            }
            "restore" => restore_builtin_plugin(&id, &options, &host).map(|()| Value::Null),
            "configure" => {
                let input = ConfigureZCodePluginInput {
                    clear_option_keys: &list("clearOptionKeys"),
                    dry_run: flag("dryRun"),
                    options: given["options"].as_object().expect("options"),
                    plugin_id: &id,
                    scope,
                };
                configure_zcode_plugin(&input, &options, &host).map(|()| Value::Null)
            }
            "reset" => {
                reset_zcode_plugin_config(&id, scope, &options, &host).map(|value| json!(value))
            }
            "check" => {
                let input = ValidateZCodePluginInput {
                    marketplace: marketplace.as_deref(),
                    plugin_name: plugin_name.as_deref(),
                    source: Some(&source),
                };
                validate_zcode_plugin(&input, &options, &host).map(|value| json!(value))
            }
            "describe" => {
                let marketplace = marketplace.expect("a marketplace");
                let name = plugin_name.expect("a name");
                let locks = Cell::new(0);
                let lock = |write: &mut dyn FnMut() -> Result<(), PluginError>| {
                    locks.set(locks.get() + 1);
                    write()
                };
                let given_lock: Option<WithWriteLock<'_>> =
                    if flag("lock") { Some(&lock) } else { None };
                let described =
                    describe_zcode_plugin(&marketplace, &name, given_lock, &options, &host)?;
                Ok(if flag("lock") {
                    json!({ "locks": locks.get(), "described": described })
                } else {
                    json!(described)
                })
            }
            "enable" => {
                let plugin = text("plugin", None).expect("a plugin");
                set_zcode_plugin_enabled(&plugin, flag("enabled"), scope, &options, &host)
                    .map(|value| json!(value))
            }
            "add" => {
                let input = AddZCodeMarketplaceInput {
                    dry_run: flag("dryRun"),
                    source: &source,
                    sparse_paths: &list("sparsePaths"),
                };
                add_zcode_plugin_marketplace(&input, &options, &host, &cancel)
                    .map(|value| json!(value))
            }
            "remove" => {
                let marketplace = marketplace.expect("a marketplace");
                remove_zcode_plugin_marketplace(&marketplace, &options, &host).map(|()| Value::Null)
            }
            "update" => {
                let marketplace = marketplace.as_deref();
                update_zcode_plugin_marketplace(marketplace, &options, &host, &cancel)
                    .map(|value| json!(value))
            }
            other => panic!("no operation {other}"),
        }
    }

    /// The rows `steps` of plugins_views_probe.out: every value, every error, every changed file.
    #[test]
    fn plugins_and_marketplaces_are_shown_and_changed_as_in_the_original() {
        replay("plugins-views", rows(VIEWS, "steps", 27), 67);
    }

    /// The rows of plugins_changes_probe.out, in the same way.
    #[test]
    fn plugins_are_installed_removed_and_set_up_as_in_the_original() {
        let changes = with_nodes_texts("lanes/t23/plugins_changes_probe.out", CHANGES);
        replay("plugins-changes", rows(&changes, "steps", 33), 147);
    }

    fn replay(name: &str, rows: Vec<Value>, operations: usize) {
        let scratch = scratch(name);
        let mut differing = Vec::new();
        let mut count = 0;
        for row in rows {
            let name = row["case"].as_str().expect("a name");
            let root = scratch.join(name);
            let place = root.display().to_string();
            write_files(&root, &row["files"]);
            for (index, step) in row["steps"].as_array().expect("steps").iter().enumerate() {
                count += 1;
                let (mut before, mut after) = (BTreeMap::new(), BTreeMap::new());
                dump(&root, "", &mut before);
                let result = operate(step, &place);
                dump(&root, "", &mut after);
                let gone = before.keys().filter(|path| !after.contains_key(*path));
                let gone = gone.map(|path| (path.clone(), json!(false)));
                let new = after
                    .iter()
                    .filter(|(path, text)| before.get(*path) != Some(text))
                    .map(|(path, text)| (path.clone(), text.clone()));
                let changes: Map<String, Value> = gone.chain(new).collect();
                let (value, error) = match result {
                    Ok(value) => (value, Value::Null),
                    Err(error) => (Value::Null, json!(error.message)),
                };
                for (part, own) in [
                    ("value", value),
                    ("error", error),
                    ("changes", Value::Object(changes)),
                ] {
                    let own: Value =
                        serde_json::from_str(&mask(&own.to_string(), &place)).expect("a value");
                    if own != step[part] {
                        let recorded = &step[part];
                        differing.push(format!(
                            "{name}#{index} {part}:\n  own      {own:.900}\n  original {recorded:.900}"
                        ));
                    }
                }
            }
        }
        assert_eq!(count, operations);
        let total = differing.len();
        differing.truncate(5);
        assert!(total == 0, "{total} differ:\n{}", differing.join("\n"));
    }

    /// The rows `workspace` and `targets`.
    #[test]
    fn workspace_paths_and_refresh_targets_are_the_recorded_ones() {
        for row in rows(VIEWS, "workspace", 20) {
            let path = row["path"].as_str().expect("a path");
            let own = is_workspace_plugin_config_path(path, row["platform"] == "win32");
            assert_eq!(json!(own), row["value"], "{row}");
        }
        for row in rows(VIEWS, "targets", 5) {
            let known: Vec<String> =
                serde_json::from_value(row["knownIds"].clone()).expect("a list");
            let known: Vec<&str> = known.iter().map(String::as_str).collect();
            let own = resolve_marketplace_refresh_target_ids(&known, row["marketplace"].as_str());
            assert_eq!(json!(own), row["value"], "{row}");
        }
    }
}
