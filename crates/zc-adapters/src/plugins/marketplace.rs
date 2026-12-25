//! Port of `apps/zcode-cli/packages/adapters/src/plugins/marketplace.ts` (2946 lines): the known
//! marketplaces and their stored catalogs, the installed plugins, every source a catalog or a
//! plugin can come from, and the checks of both.
//!
//! RECORDED DEVIATIONS
//! - The base address of the plugin icons is built into the original (line 53, a host of its
//!   vendor). Here it is [`MarketplaceHost::icon_base`], a parameter without a default: without it
//!   nothing is fetched and an icon without a local file resolves to nothing.
//! - The temporary directories of a clone start with `polybius-plugin-src-` and
//!   `polybius-marketplace-src-` (original: `zcode-...`, lines 1627 and 1856).
//! - The default marketplaces do not hold the vendor's own (`zc_shared::plugin_marketplaces`).
//! - A clone whose operation is cancelled before its subdirectory is looked up is removed here;
//!   the original leaves it behind (read, not probed).
//! - An error names the address of a catalog or a repository through `address_for_message`, without
//!   user name, password and the content of its query. Two texts name what was written as it is:
//!   `Unsupported marketplace source` answers the user's own input to him, and `Unsupported or
//!   missing plugin source` names a relative path, which the cut would eat at an `@`.
//!
//! DIFFERENCES OF FORM
//! - What the original reads from its process (environment, working directory, temporary
//!   directory, clock, HTTP client) comes in through [`MarketplaceHost`].
//! - A source, a known marketplace and an installed plugin are JSON objects behind accessors: the
//!   original stores every member it finds, also those it does not know.
//! - `PluginValidationDiagnostic` has the members of `PluginDiagnostic` and is the same type.
//! - The two dependency walks of the original differ only in where the root catalog comes from:
//!   one function here. A chain of more than 1,000 plugins is an error (JavaScript's own limit is
//!   its stack).
//! - A stored catalog with an object `raw` is taken unchecked, as in the original. An entry of its
//!   list that is no object counts, but has no name.
//! - READ, NOT PROBED: the error of a git command that is cancelled, runs into its 90 s or prints
//!   more than 10 MiB; `userConfig` options whose default is `null` count as having none.

use std::collections::HashSet;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::Duration;

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};
use zc_contracts::interfaces::http_client_port::{
    HttpClientErrorCode, HttpClientMethod, HttpClientPort, HttpClientRedirectPolicy,
    HttpClientRequest, HttpClientRunOptions,
};
use zc_contracts::plugins::index::{
    PluginComponentGroup, PluginDiagnostic, PluginDiagnosticCode, PluginDiagnosticSeverity,
    PluginManifest, PluginOptionValues, PluginPublisherType, PluginSource, PluginStoreListing,
    ZCODE_OFFICIAL_PLUGIN_MARKETPLACE, is_official_marketplace_id,
};
use zc_json::stringify::{js_entries, js_ordered, to_string_pretty};
use zc_net::url::{Url, address_for_message};
use zc_regex::JsRegex;
use zc_rt::child::{ChildSpec, run_child};
use zc_rt::{CancelReason, CancelToken, Clock, RtError, Scheduled, SystemClock, registry};
use zc_shared::plugin_marketplaces::resolve_default_plugin_marketplaces;
use zc_shared::runtime_env::{EnvRecord, sanitize_zcode_runtime_env};

use super::atomic_directory::{
    ActivateDirectoryAtomicallyInput, AtomicDirectoryActivation, activate_directory_atomically,
    recover_atomic_target_sync, write_file_atomically,
};
use super::github_archive_source::{
    ResolveGitHubArchiveSourceInput, resolve_github_archive_source,
    should_fallback_github_archive_to_git,
};
use super::helpers::{
    append_plugin_source_cleanup_error, cleanup_plugin_source_best_effort, directory_exists,
    file_exists, js_string, js_string_of, make_directories, make_temporary_directory, path_exists,
    read_text, remove_path, resolve_from_cwd, resolve_inside, sanitize_plugin_id, throw_if_aborted,
};
use super::mcp::{
    PluginEnv, ResolvePluginMcpServersInput, load_plugin_mcp_server_definitions,
    resolve_plugin_mcp_servers,
};
use super::official_marketplace::write_cdn_official_marketplace_partition_sync;
use super::plugin_components::enumerate_plugin_components;
use super::source_errors::{
    PluginError, PluginErrorKind, create_archive_fetch_error, create_git_unavailable_error,
    get_plugin_source_diagnostic_code, is_command_unavailable_error,
};
use super::types::{LoadedPlugin, plugin_manifest_from_record};
use super::zip_source::{
    ResolveHttpZipSourceInput, ResolvedZipPluginSourceRoot, is_zip_plugin_url_source,
    read_zip_plugin_source_sha256, resolve_zip_plugin_source,
};
use crate::config::file_config_adapter::js_json_parse;
use crate::exec::execution_utils::node_tmpdir;
use crate::http::index::{NodeHttpClientAdapterOptions, create_node_web_fetch_http_client_adapter};
use crate::network::subprocess_env::{NetworkEgressEnvOptions, apply_network_egress_env};
use crate::skills::roots::{basename, dirname, join, resolve_path};

const KNOWN_MARKETPLACES_FILE: &str = "known_marketplaces.json";
const INSTALLED_PLUGINS_FILE: &str = "installed_plugins.json";
const MARKETPLACE_FILE: &str = "marketplace.json";
const CLAUDE_OFFICIAL_MARKETPLACE: &str = "claude-plugins-official";
const PLUGIN_ICON_SOURCES_FILE: &str = "icon-sources.json";
const PLUGIN_ICON_TIMEOUT_MS: i64 = 10_000;
const MARKETPLACE_JSON_MAX_BYTES: i64 = 10 * 1024 * 1024;
const MARKETPLACE_JSON_MAX_REDIRECTS: usize = 5;
const MARKETPLACE_JSON_TIMEOUT_MS: i64 = 180_000;
const CLAUDE_MARKETPLACE_FILE: &str = ".claude-plugin/marketplace.json";
/// The places of a plugin's manifest, in the order they are tried.
const PLUGIN_MANIFEST_PATHS: [&str; 3] = [
    ".zcode-plugin/plugin.json",
    ".claude-plugin/plugin.json",
    ".codex-plugin/plugin.json",
];
const DEFAULT_VERSION: &str = "0.0.0";
const GIT_CLONE_MAX_ATTEMPTS: u64 = 3;
const GIT_COMMAND_TIMEOUT: Duration = Duration::from_secs(90);
const GIT_COMMAND_MAX_OUTPUT_BYTES: usize = 10 * 1024 * 1024;
const GIT_CLONE_RETRY_DELAY_MS: u64 = 1_000;
const CLAUDE_MARKETPLACE_REFRESH_TIMEOUT: Duration = Duration::from_secs(30);
const PLUGIN_SOURCE_TEMP_PREFIX: &str = "polybius-plugin-src-";
const MARKETPLACE_SOURCE_TEMP_PREFIX: &str = "polybius-marketplace-src-";
const MAX_DEPENDENCY_DEPTH: usize = 1_000;
/// What git prints when the network failed, in lower case.
const RETRYABLE_GIT_OUTPUT: [&str; 11] = [
    "rpc failed",
    "operation timed out",
    "recv failure",
    "expected flush",
    "early eof",
    "remote end hung up",
    "http/2 stream",
    "connection reset",
    "etimedout",
    "econnreset",
    "network timeout",
];
/// The members of a catalog entry that a manifest made from it does not have. The members of the
/// store listing describe the entry in the catalog; `author` and `homepage` are members of a
/// manifest and stay.
const ENTRY_ONLY_KEYS: [&str; 14] = [
    "source",
    "category",
    "tags",
    "strict",
    "displayName",
    "displayName_i18n",
    "description_i18n",
    "icon",
    "privacyPolicy",
    "termsOfService",
    "heroImage",
    "examplePrompts",
    "examplePrompts_i18n",
    "requiresPaidPlan",
];

type JsonRecord = Map<String, Value>;

/// What the operations take from the process they run in.
#[derive(Clone)]
pub struct MarketplaceHost {
    /// The environment by the original's names (`HOME`, `TMPDIR`, `ZCODE_GIT_BINARY`, proxies).
    pub env: EnvRecord,
    /// The working directory.
    pub cwd: String,
    /// The HTTP client; the web fetch client over `env` without one.
    pub client: Option<Arc<dyn HttpClientPort>>,
    /// The clock of the timestamps, deadlines and retries.
    pub clock: Arc<dyn Clock>,
    /// The base address of the plugin icons (see the file header). It ends with a slash.
    pub icon_base: Option<String>,
}

impl MarketplaceHost {
    /// The process itself, without an icon address.
    pub fn of_process() -> MarketplaceHost {
        MarketplaceHost {
            env: zc_shared::port_env::process_env(),
            cwd: resolve_from_cwd(""),
            client: None,
            clock: Arc::new(SystemClock::new()),
            icon_base: None,
        }
    }

    fn now(&self) -> String {
        zc_json::date::to_iso(self.clock.wall_ms())
    }

    fn temp_dir(&self) -> String {
        node_tmpdir(&self.env)
    }
}

/// `MarketplaceSource`: `{ source: "url" | "github" | "git" | "npm" | "file" | "directory" |
/// "hostPattern" | "pathPattern" | "settings", ... }`, stored as it was declared.
pub type MarketplaceSource = JsonRecord;

/// A problem a check found.
pub type PluginValidationDiagnostic = PluginDiagnostic;

/// Runs a write under the caller's lock.
pub type WithWriteLock<'a> =
    &'a dyn Fn(&mut dyn FnMut() -> Result<(), PluginError>) -> Result<(), PluginError>;

/// A plugin in a marketplace's catalog.
#[derive(Debug, Clone, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PluginMarketplaceEntry {
    pub name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub category: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub version: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub source: Option<Value>,
    /// The absolute cache directory of a bundled plugin, written when it is seeded (its `source`
    /// is `filesystem` or `sea`): the plugin's root is there, the source is no path.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cache_path: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub dependencies: Option<Vec<String>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub strict: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tags: Option<Vec<String>>,
    /// How the store shows the plugin.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub listing: Option<PluginStoreListing>,
    /// The entry as it was written.
    pub raw: JsonRecord,
}

/// A marketplace's catalog.
#[derive(Debug, Clone, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PluginMarketplaceManifest {
    pub name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    pub plugins: Vec<PluginMarketplaceEntry>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub allow_cross_marketplace_dependencies_on: Option<Vec<String>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub plugin_root: Option<String>,
    /// The names of the plugins the store features, in their order.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub featured: Option<Vec<String>>,
    /// The catalog as it was written.
    pub raw: JsonRecord,
}

/// A marketplace of `known_marketplaces.json`: `id`, `source`, `name`, `description?`, `addedAt`,
/// `lastUpdated?`, `lastRefreshFailure?` (`code`, `failedAt`, `message`), `pluginCount` and
/// `cacheTransactionId?` (the generation for the recovery after a crash, not for a user
/// interface), with every other member the file holds.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct KnownMarketplaceRecord(pub JsonRecord);

impl KnownMarketplaceRecord {
    /// A member that is a text.
    pub fn text(&self, key: &str) -> Option<&str> {
        text_of(&self.0, key)
    }

    /// `id`.
    pub fn id(&self) -> &str {
        self.text("id").unwrap_or_default()
    }

    /// `source`.
    pub fn source(&self) -> MarketplaceSource {
        record_of(self.0.get("source")).cloned().unwrap_or_default()
    }

    fn read(value: &Value) -> Option<KnownMarketplaceRecord> {
        let record = value.as_object()?;
        let known = ["id", "name"].iter().all(|key| record_text(record, key))
            && record.get("pluginCount").is_some_and(Value::is_number)
            && record.get("source").is_some_and(Value::is_object);
        known.then(|| KnownMarketplaceRecord(record.clone()))
    }
}

/// A plugin of `installed_plugins.json`: `id`, `name`, `marketplace`, `version`, `installPath`,
/// `installedAt`, `updatedAt?`, `scope` (`user` or `workspace`), `dependencies?`, `source?` and
/// `cacheTransactionId?`, with every other member the file holds.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct InstalledPluginRecord(pub JsonRecord);

impl InstalledPluginRecord {
    /// A member that is a text.
    pub fn text(&self, key: &str) -> Option<&str> {
        text_of(&self.0, key)
    }

    /// `id`.
    pub fn id(&self) -> &str {
        self.text("id").unwrap_or_default()
    }

    /// `name`.
    pub fn name(&self) -> &str {
        self.text("name").unwrap_or_default()
    }

    /// `marketplace`.
    pub fn marketplace(&self) -> &str {
        self.text("marketplace").unwrap_or_default()
    }

    /// `version`.
    pub fn version(&self) -> &str {
        self.text("version").unwrap_or_default()
    }

    /// `installPath`.
    pub fn install_path(&self) -> &str {
        self.text("installPath").unwrap_or_default()
    }

    fn read(value: &Value) -> Option<InstalledPluginRecord> {
        let record = value.as_object()?;
        let installed = [
            "id",
            "name",
            "marketplace",
            "version",
            "installPath",
            "installedAt",
        ]
        .iter()
        .all(|key| record_text(record, key))
            && matches!(text_of(record, "scope"), Some("user" | "workspace"));
        installed.then(|| InstalledPluginRecord(record.clone()))
    }
}

/// The content of `installed_plugins.json`.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct InstalledPluginsState {
    /// Always 1.
    pub version: u8,
    pub plugins: Vec<InstalledPluginRecord>,
}

/// Where an installed plugin counts.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum InstallScope {
    /// `user`.
    #[default]
    User,
    /// `workspace`.
    Workspace,
}

impl InstallScope {
    fn as_str(self) -> &'static str {
        match self {
            InstallScope::User => "user",
            InstallScope::Workspace => "workspace",
        }
    }
}

/// What an installation did.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct MarketplaceInstallResult {
    /// The ids of the plugin and what it needs, the needed ones first.
    pub closure: Vec<String>,
    pub installed: Vec<InstalledPluginRecord>,
}

/// The members of a `plugin.json` the details page shows when the catalog has none.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PluginManifestDisplayMetadata {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub author: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub author_url: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub homepage: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub version: Option<String>,
}

/// A plugin's components with what went wrong while they were read.
#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct DescribeMarketplacePluginResult {
    pub components: Vec<PluginComponentGroup>,
    pub diagnostics: Vec<PluginValidationDiagnostic>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub metadata: Option<PluginManifestDisplayMetadata>,
}

/// An author: a text or `{ name, url }`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct PluginAuthor {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub url: Option<String>,
}

fn js_trim(text: &str) -> &str {
    text.trim_matches(zc_json::number::is_js_whitespace)
}

/// A text of `record`, `None` for a member that is missing or no text.
fn text_of<'a>(record: &'a JsonRecord, key: &str) -> Option<&'a str> {
    record.get(key).and_then(Value::as_str)
}

fn record_text(record: &JsonRecord, key: &str) -> bool {
    text_of(record, key).is_some()
}

/// The texts of a list, the other elements left out; `None` for no list.
fn texts_of(value: Option<&Value>) -> Option<Vec<String>> {
    let items = value?.as_array()?;
    Some(
        items
            .iter()
            .filter_map(Value::as_str)
            .map(str::to_string)
            .collect(),
    )
}

/// `isRecord`: an object that is no list.
fn record_of(value: Option<&Value>) -> Option<&JsonRecord> {
    value.and_then(Value::as_object)
}

/// `/^[a-z0-9][a-z0-9._-]{0,127}$/`, the names of marketplaces and plugins.
fn is_valid_name(name: &str) -> bool {
    let first = |byte: u8| byte.is_ascii_lowercase() || byte.is_ascii_digit();
    name.len() <= 128
        && name.bytes().next().is_some_and(first)
        && name
            .bytes()
            .all(|byte| first(byte) || matches!(byte, b'.' | b'_' | b'-'))
}

/// `/^[a-f0-9]{64}$/u`.
fn is_sha256(text: &str) -> bool {
    text.len() == 64
        && text
            .bytes()
            .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
}

fn js_test(pattern: &str, text: &str) -> bool {
    JsRegex::new(pattern, "u")
        .expect("the original's pattern is valid")
        .is_match(text)
}

/// The environment of a git command: a child process does not inherit the proxy the user's shell
/// has, so the proxies, their exceptions and the CA file come from the program's own network
/// settings; an installation would wait for the protocol's timeout without them.
pub fn build_marketplace_git_env(source_env: &EnvRecord) -> EnvRecord {
    let mut env = sanitize_zcode_runtime_env(source_env);
    apply_network_egress_env(
        &mut env,
        &NetworkEgressEnvOptions {
            source_env: Some(source_env.clone()),
            ..NetworkEgressEnvOptions::default()
        },
    );
    env
}

/// The cancellation of one operation. The Claude marketplace is an optional catalog on another
/// network: after 30 s its requests are stopped, so that it holds up no other marketplace.
struct MarketplaceOperationScope {
    token: CancelToken,
    timer: Option<Scheduled>,
    timed_out: Arc<AtomicBool>,
}

impl MarketplaceOperationScope {
    fn new(
        trusted_id: Option<&str>,
        host: &MarketplaceHost,
        cancel: &CancelToken,
    ) -> MarketplaceOperationScope {
        let timed_out = Arc::new(AtomicBool::new(false));
        if trusted_id != Some(CLAUDE_OFFICIAL_MARKETPLACE) {
            return MarketplaceOperationScope {
                token: cancel.clone(),
                timer: None,
                timed_out,
            };
        }
        let token = cancel.child();
        let (target, flag) = (token.clone(), Arc::clone(&timed_out));
        let timer = host.clock.schedule(
            CLAUDE_MARKETPLACE_REFRESH_TIMEOUT,
            Box::new(move || {
                flag.store(true, Ordering::SeqCst);
                target.cancel(CancelReason::Timeout);
            }),
        );
        MarketplaceOperationScope {
            token,
            timer: Some(timer),
            timed_out,
        }
    }

    /// Stops the timer.
    fn cleanup(&mut self) {
        self.timer = None;
    }

    /// The error the caller sees: the timeout in the place of what it caused.
    fn operation_error(&self, error: PluginError) -> PluginError {
        if !self.timed_out.load(Ordering::SeqCst) {
            return error;
        }
        let message = format!(
            "Claude marketplace refresh timed out after {} seconds",
            CLAUDE_MARKETPLACE_REFRESH_TIMEOUT.as_secs()
        );
        match get_plugin_source_diagnostic_code(&error) {
            Some(diagnostic_code) => PluginError::of_kind(
                PluginErrorKind::SourceMaterialization { diagnostic_code },
                message,
            ),
            None => PluginError::new(message),
        }
    }
}

/// Reads what a user typed as the address of a marketplace.
pub fn parse_marketplace_source_input(
    input: &str,
    host: &MarketplaceHost,
) -> Result<MarketplaceSource, PluginError> {
    let trimmed = js_trim(input);
    if trimmed.is_empty() {
        return Err(PluginError::new("Marketplace source is empty"));
    }

    if trimmed.starts_with("http://") || trimmed.starts_with("https://") {
        let (url, reference) = split_ref(trimmed);
        if url.ends_with(".git") || url.contains("/_git/") {
            return Ok(source_with_ref("git", "url", url, reference));
        }
        if let Ok(parsed) = Url::parse(url)
            && matches!(parsed.hostname(), "github.com" | "www.github.com")
        {
            let mut segments = parsed.pathname().split('/').skip(1);
            let named = |segment: Option<&str>| segment.is_some_and(|text| !text.is_empty());
            if named(segments.next()) && named(segments.next()) {
                let git_url = format!("{url}.git");
                return Ok(source_with_ref("git", "url", &git_url, reference));
            }
        }
        return Ok(source_with_ref("url", "url", url, None));
    }

    if js_test("^[a-zA-Z0-9._-]+@[^:]+:.+", trimmed) {
        let (url, reference) = split_ref(trimmed);
        return Ok(source_with_ref("git", "url", url, reference));
    }

    if let Some(resolved) = resolve_path_input(trimmed, host) {
        if !path_exists(&resolved) {
            return Err(PluginError::new(format!(
                "Marketplace source path does not exist: {resolved}"
            )));
        }
        if file_exists(&resolved) {
            if !resolved.ends_with(".json") {
                return Err(PluginError::new(format!(
                    "Marketplace file must be a .json file: {resolved}"
                )));
            }
            return Ok(source_with_ref("file", "path", &resolved, None));
        }
        if directory_exists(&resolved) {
            return Ok(source_with_ref("directory", "path", &resolved, None));
        }
        return Err(PluginError::new(format!(
            "Marketplace source path is not a file or directory: {resolved}"
        )));
    }

    if trimmed.contains('/') && !trimmed.contains(':') {
        let (repo, reference) = split_github_shorthand(trimmed);
        return Ok(source_with_ref("github", "repo", repo, reference));
    }

    Err(PluginError::new(format!(
        "Unsupported marketplace source: {input}"
    )))
}

/// `{ source, [key]: value, ref? }`; an empty ref is none.
fn source_with_ref(
    kind: &str,
    key: &str,
    value: &str,
    reference: Option<&str>,
) -> MarketplaceSource {
    let mut source = JsonRecord::new();
    source.insert("source".into(), json!(kind));
    source.insert(key.into(), json!(value));
    if let Some(reference) = reference.filter(|reference| !reference.is_empty()) {
        source.insert("ref".into(), json!(reference));
    }
    source
}

/// The marketplaces of the storage directory.
pub fn load_known_marketplaces_sync(
    storage_root: &str,
) -> Result<Vec<KnownMarketplaceRecord>, PluginError> {
    let parsed = read_json_file_sync(&join(storage_root, KNOWN_MARKETPLACES_FILE))?;
    Ok(
        match record_of(parsed.as_ref()).and_then(|file| file.get("marketplaces")) {
            Some(Value::Array(items)) => items
                .iter()
                .filter_map(KnownMarketplaceRecord::read)
                .collect(),
            Some(Value::Object(items)) => js_entries(items)
                .into_iter()
                .filter_map(|(_, value)| KnownMarketplaceRecord::read(value))
                .collect(),
            _ => Vec::new(),
        },
    )
}

/// The known marketplaces with the default ones, which are stored when they are missing. The
/// marketplace switch of the process decides about the default list; bundled plugins and the
/// user's own marketplaces do not pass that filter.
pub fn ensure_default_plugin_marketplaces(
    storage_root: &str,
    host: &MarketplaceHost,
) -> Result<Vec<KnownMarketplaceRecord>, PluginError> {
    let mut known = load_known_marketplaces_sync(storage_root)?;
    let now = host.now();
    let missing: Vec<KnownMarketplaceRecord> = resolve_default_plugin_marketplaces()
        .into_iter()
        .filter(|marketplace| !known.iter().any(|record| record.id() == marketplace.id))
        .map(|marketplace| {
            let mut record = JsonRecord::new();
            record.insert("id".into(), json!(marketplace.id));
            let source = default_marketplace_source_from_string(&marketplace.source);
            record.insert("source".into(), Value::Object(source));
            record.insert("name".into(), json!(marketplace.name));
            record.insert("description".into(), json!(marketplace.description));
            record.insert("addedAt".into(), json!(now));
            if let Some(last_updated) = marketplace.last_updated.filter(|at| !at.is_empty()) {
                record.insert("lastUpdated".into(), json!(last_updated));
            }
            record.insert("pluginCount".into(), json!(marketplace.plugin_count));
            KnownMarketplaceRecord(record)
        })
        .collect();
    if missing.is_empty() {
        return Ok(known);
    }
    known.extend(missing);
    write_known_marketplaces_sync(storage_root, &known)?;
    Ok(known)
}

/// The record of a marketplace whose catalog is stored, fetching the catalog when it is not;
/// `None` for a marketplace nobody knows.
pub fn ensure_marketplace_manifest_available(
    marketplace: &str,
    storage_root: &str,
    host: &MarketplaceHost,
    cancel: &CancelToken,
) -> Result<Option<KnownMarketplaceRecord>, PluginError> {
    throw_if_aborted(cancel)?;
    ensure_default_plugin_marketplaces(storage_root, host)?;
    let stored = load_marketplace_manifest_sync(storage_root, marketplace)?.is_some();
    let record = load_known_marketplaces_sync(storage_root)?
        .into_iter()
        .find(|record| record.id() == marketplace);
    let Some(record) = record.filter(|_| !stored) else {
        return Ok(load_known_marketplaces_sync(storage_root)?
            .into_iter()
            .find(|record| stored && record.id() == marketplace));
    };
    // A trusted fetch: the record's own source with the record's id as the trusted one, so an
    // official id only ever comes from the record that has it already.
    refresh_marketplace(&record, storage_root, host, cancel).map(Some)
}

fn refresh_marketplace(
    record: &KnownMarketplaceRecord,
    storage_root: &str,
    host: &MarketplaceHost,
    cancel: &CancelToken,
) -> Result<KnownMarketplaceRecord, PluginError> {
    add_marketplace(
        &AddMarketplaceInput {
            expected_id: None,
            source: &record.source(),
            storage_root,
            trusted_id: Some(record.id()),
        },
        host,
        cancel,
    )
}

/// What [`add_marketplace`] adds.
#[derive(Clone, Copy)]
pub struct AddMarketplaceInput<'a> {
    /// The id the catalog must have.
    pub expected_id: Option<&'a str>,
    /// Where the catalog comes from.
    pub source: &'a MarketplaceSource,
    /// The storage directory.
    pub storage_root: &'a str,
    /// The id of the known record a trusted refresh is for. A catalog that names an official id
    /// is refused unless it is this one: neither a marketplace the user adds nor one that is
    /// renamed later can take an official id. Other names are free.
    pub trusted_id: Option<&'a str>,
}

/// What an addition has done so far, for the way back.
#[derive(Default)]
struct AdditionProgress {
    loaded: Option<LoadMarketplaceResult>,
    known: Option<KnownMarketplaceActivation>,
    marketplace: Option<AtomicDirectoryActivation>,
}

/// Fetches a catalog, checks it and stores it with its record. After an error the storage is as
/// it was.
pub fn add_marketplace(
    input: &AddMarketplaceInput<'_>,
    host: &MarketplaceHost,
    cancel: &CancelToken,
) -> Result<KnownMarketplaceRecord, PluginError> {
    throw_if_aborted(cancel)?;
    let mut scope = MarketplaceOperationScope::new(input.trusted_id, host, cancel);
    let mut progress = AdditionProgress::default();
    let result = add_loaded_marketplace(input, host, &mut scope, &mut progress).map_err(|error| {
        let rollback_error = take_back(&mut progress);
        append_plugin_source_cleanup_error(scope.operation_error(error), rollback_error.as_ref())
    });
    if let Some(loaded) = &progress.loaded {
        clean_source(loaded.cleanup.as_ref());
    }
    result
}

fn take_back(progress: &mut AdditionProgress) -> Option<PluginError> {
    let known_error = progress
        .known
        .as_mut()
        .and_then(|activation| activation.rollback().err());
    let marketplace = progress.marketplace.as_mut();
    if known_error.is_some() {
        // The state file still names the new catalog: keep it, or the two would be of different
        // generations.
        if let Some(activation) = marketplace {
            activation.finalize();
        }
        return known_error;
    }
    marketplace.and_then(|activation| activation.rollback().err())
}

fn add_loaded_marketplace(
    input: &AddMarketplaceInput<'_>,
    host: &MarketplaceHost,
    scope: &mut MarketplaceOperationScope,
    progress: &mut AdditionProgress,
) -> Result<KnownMarketplaceRecord, PluginError> {
    let token = scope.token.clone();
    // The catalog and the icon list are fetched at the same time. The icons are an addition: a
    // failure gives those of the last time or none.
    let icon_sources = (input.trusted_id == Some(CLAUDE_OFFICIAL_MARKETPLACE)).then(|| {
        let (host, storage_root) = (host.clone(), input.storage_root.to_string());
        let token = token.clone();
        registry::spawn("zc-plugin-icons", move || {
            load_claude_plugin_icon_sources(&storage_root, &host, &token)
        })
    });
    // Nothing is stored yet: a directory exchange before the checks would have the name of an
    // untrusted catalog as its target and could damage the official one.
    let loaded = progress.loaded.insert(load_marketplace_from_source(
        input.source,
        input.storage_root,
        false,
        host,
        &token,
    )?);
    throw_if_aborted(&token)?;
    let name = loaded.manifest.name.clone();
    if is_official_marketplace_id(&name) && Some(name.as_str()) != input.trusted_id {
        return Err(PluginError::new(format!(
            "Cannot add a marketplace named \"{name}\": that id is reserved for the official \
             marketplace."
        )));
    }
    if let Some(expected) = input.expected_id.filter(|id| !id.is_empty() && *id != name) {
        return Err(PluginError::new(format!(
            "Marketplace declaration id mismatch: expected {expected}, received {name}"
        )));
    }
    let official = name == ZCODE_OFFICIAL_PLUGIN_MARKETPLACE;
    if input.trusted_id == Some(ZCODE_OFFICIAL_PLUGIN_MARKETPLACE) && !official {
        return Err(PluginError::new(format!(
            "Official marketplace source must provide {ZCODE_OFFICIAL_PLUGIN_MARKETPLACE}, \
             received {name}"
        )));
    }
    let icon_sources = icon_sources
        .and_then(|handle| handle.join().ok())
        .unwrap_or_default();
    let raw = &loaded.manifest.raw;
    let enriched_raw = (name == CLAUDE_OFFICIAL_MARKETPLACE)
        .then(|| apply_claude_plugin_icons(raw, &icon_sources))
        .flatten()
        .unwrap_or_else(|| raw.clone());
    let enriched_manifest = parse_required_marketplace_manifest(&Value::Object(enriched_raw))?;
    let persisted_manifest = if official {
        let merged = write_cdn_official_marketplace_partition_sync(raw, input.storage_root)?;
        parse_required_marketplace_manifest(&Value::Object(merged))?
    } else {
        enriched_manifest
    };
    // The source tree and the catalog are prepared in one staging directory and take the place of
    // the old one in one rename, so a failed refresh keeps the last good state.
    if let Some(source_root) = &loaded.source_root {
        progress.marketplace = Some(stage_marketplace_directory(
            Some(source_root),
            input.storage_root,
            &name,
            &persisted_manifest.raw,
            &token,
        )?);
    } else if !official {
        progress.marketplace = Some(stage_marketplace_directory(
            None,
            input.storage_root,
            &name,
            &persisted_manifest.raw,
            &token,
        )?);
    }
    throw_if_aborted(&token)?;
    let now = host.now();
    let mut record = JsonRecord::new();
    record.insert("id".into(), json!(name));
    record.insert("source".into(), Value::Object(input.source.clone()));
    record.insert("name".into(), json!(name));
    if let Some(text) = loaded
        .manifest
        .description
        .as_ref()
        .filter(|t| !t.is_empty())
    {
        record.insert("description".into(), json!(text));
    }
    record.insert("addedAt".into(), json!(now));
    record.insert("lastUpdated".into(), json!(now));
    record.insert(
        "pluginCount".into(),
        json!(persisted_manifest.plugins.len()),
    );
    if let Some(activation) = &progress.marketplace {
        record.insert(
            "cacheTransactionId".into(),
            json!(activation.transaction_id),
        );
    }
    let record = KnownMarketplaceRecord(record);
    progress.known = Some(upsert_known_marketplace(input.storage_root, &record)?);
    if progress.marketplace.is_some() {
        throw_if_aborted(&token)?;
    }
    // The state is stored and the deadline has not passed: from here on nothing is taken back.
    // The timer stops first, so that a slow removal of the backup is no timeout.
    scope.cleanup();
    if let Some(activation) = &mut progress.marketplace {
        activation.finalize();
    }
    if let Some(activation) = &mut progress.known {
        activation.finalize();
    }
    Ok(record)
}

/// The icon addresses of a list `{ name, icon, mimeType?, sha256? }[]` by plugin name, in the
/// order of the list; empty without a base address.
pub fn parse_plugin_icon_sources(value: &Value, icon_base: Option<&str>) -> Vec<(String, String)> {
    let mut result: Vec<(String, String)> = Vec::new();
    let base = icon_base.and_then(|base| Url::parse(base).ok());
    let (Some(base), Some(items)) = (base, value.as_array()) else {
        return result;
    };
    for item in items.iter().filter_map(Value::as_object) {
        let name = js_trim(text_of(item, "name").unwrap_or_default());
        let icon = js_trim(text_of(item, "icon").unwrap_or_default());
        if !is_valid_name(name) || !is_safe_plugin_icon_path(icon) {
            continue;
        }
        if text_of(item, "mimeType").is_some_and(|mime_type| mime_type != "image/png")
            || text_of(item, "sha256").is_some_and(|sha256| !is_sha256(sha256))
        {
            continue;
        }
        let Ok(url) = base.join(icon) else { continue };
        match result.iter_mut().find(|(known, _)| known == name) {
            Some(entry) => entry.1 = url.href(),
            None => result.push((name.to_string(), url.href())),
        }
    }
    result
}

/// The catalog with the icons of the plugins that have none; `None` when nothing changes.
pub fn apply_claude_plugin_icons(
    manifest: &JsonRecord,
    icon_by_plugin_name: &[(String, String)],
) -> Option<JsonRecord> {
    let mut plugins = manifest.get("plugins")?.as_array()?.clone();
    let mut changed = false;
    for plugin in plugins.iter_mut().filter_map(Value::as_object_mut) {
        let own = text_of(plugin, "icon").is_some_and(|icon| !js_trim(icon).is_empty());
        let icon = text_of(plugin, "name").and_then(|name| {
            icon_by_plugin_name
                .iter()
                .find(|(known, icon)| known == name && !icon.is_empty())
        });
        if let (false, Some((_, icon))) = (own, icon) {
            plugin.insert("icon".into(), json!(icon));
            changed = true;
        }
    }
    changed.then(|| {
        let mut manifest = manifest.clone();
        manifest.insert("plugins".into(), Value::Array(plugins));
        manifest
    })
}

/// Adds the icons to a Claude catalog that was stored before icons existed, once per storage
/// directory and process. It fetches no catalog and changes no time of an update. An error is
/// left out: the next start tries again, and the plugin overview works without icons.
pub fn enrich_cached_claude_marketplace_icons(
    storage_root: &str,
    host: &MarketplaceHost,
    with_write_lock: Option<WithWriteLock<'_>>,
) -> Result<(), PluginError> {
    static ATTEMPTS: OnceLock<Mutex<HashSet<String>>> = OnceLock::new();
    let first = ATTEMPTS
        .get_or_init(Mutex::default)
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
        .insert(resolve_path(&host.cwd, storage_root));
    if !first
        || load_marketplace_manifest_sync(storage_root, CLAUDE_OFFICIAL_MARKETPLACE)?.is_none()
    {
        return Ok(());
    }
    let icon_sources = load_claude_plugin_icon_sources(storage_root, host, &CancelToken::new());
    // The lock is not held during the request, so the catalog is read again under it: another
    // process may have refreshed the marketplace.
    let mut write = || -> Result<(), PluginError> {
        let latest = load_marketplace_manifest_sync(storage_root, CLAUDE_OFFICIAL_MARKETPLACE)?;
        let enriched =
            latest.and_then(|latest| apply_claude_plugin_icons(&latest.raw, &icon_sources));
        match enriched {
            Some(raw) => write_json_file(
                &get_marketplace_manifest_path(storage_root, CLAUDE_OFFICIAL_MARKETPLACE),
                &raw,
            ),
            None => Ok(()),
        }
    };
    let written = match with_write_lock {
        Some(with_write_lock) => with_write_lock(&mut write),
        None => write(),
    };
    // Best effort, see above.
    drop(written);
    Ok(())
}

fn is_safe_plugin_icon_path(icon: &str) -> bool {
    icon.ends_with(".png")
        && !icon.starts_with('/')
        && !icon.contains('\\')
        && icon.contains('/')
        && icon.split('/').all(is_valid_name)
}

/// The icon list of the network, or the stored one when that fails, is empty or takes 10 s.
fn load_claude_plugin_icon_sources(
    storage_root: &str,
    host: &MarketplaceHost,
    cancel: &CancelToken,
) -> Vec<(String, String)> {
    let Some(base) = host.icon_base.as_deref() else {
        return Vec::new();
    };
    let cache_path = join(storage_root, PLUGIN_ICON_SOURCES_FILE);
    let cached = || {
        let stored = read_json_file_sync(&cache_path).ok().flatten();
        parse_plugin_icon_sources(&stored.unwrap_or_default(), Some(base))
    };
    let limit = Duration::from_millis(PLUGIN_ICON_TIMEOUT_MS.unsigned_abs());
    let (token, _timer) = cancel.with_deadline(host.clock.as_ref(), limit);
    let url = format!("{base}{PLUGIN_ICON_SOURCES_FILE}");
    let Ok(value) = request_marketplace_json(host, &url, None, &token, PLUGIN_ICON_TIMEOUT_MS)
    else {
        return cached();
    };
    let parsed = parse_plugin_icon_sources(&value, Some(base));
    if parsed.is_empty() {
        return cached();
    }
    // Only the members the product needs are stored, not where the images were made.
    let sanitized: Vec<Value> = parsed
        .iter()
        .map(|(name, url)| {
            let icon = url.strip_prefix(base).unwrap_or(url);
            json!({ "name": name, "icon": icon, "mimeType": "image/png" })
        })
        .collect();
    // A cache that cannot be written does not disturb the refresh.
    drop(write_json_file(&cache_path, &sanitized));
    parsed
}

/// Fetches a JSON document, following at most five redirects. Every client follows the same way
/// here, and the headers a marketplace declares do not reach another origin.
fn request_marketplace_json(
    host: &MarketplaceHost,
    url: &str,
    headers: Option<Vec<(String, String)>>,
    cancel: &CancelToken,
    timeout_ms: i64,
) -> Result<Value, PluginError> {
    let client = host.client.clone().unwrap_or_else(|| {
        create_node_web_fetch_http_client_adapter(NodeHttpClientAdapterOptions {
            env: Some(host.env.clone()),
            ..NodeHttpClientAdapterOptions::default()
        })
    });
    let mut current_headers = headers;
    let mut current_url = url.to_string();
    for _ in 0..=MARKETPLACE_JSON_MAX_REDIRECTS {
        let request = HttpClientRequest {
            url: current_url.clone(),
            method: Some(HttpClientMethod::Get),
            headers: current_headers.clone(),
            timeout_ms: Some(timeout_ms),
            max_response_bytes: Some(MARKETPLACE_JSON_MAX_BYTES),
            redirect: Some(HttpClientRedirectPolicy::Manual),
            ..HttpClientRequest::default()
        };
        let response = client
            .request(&request, &HttpClientRunOptions::default(), cancel)
            .map_err(|error| match error.code {
                HttpClientErrorCode::Cancelled => {
                    PluginError::of_kind(PluginErrorKind::Cancelled, error.message)
                }
                _ => PluginError::new(error.message),
            })?;
        if [301, 302, 303, 307, 308].contains(&response.status) {
            let location = response
                .headers
                .iter()
                .find(|(name, _)| name.eq_ignore_ascii_case("location"))
                .map(|(_, value)| value.as_str())
                .filter(|location| !location.is_empty())
                .ok_or_else(|| {
                    PluginError::new(format!(
                        "Marketplace redirect is missing Location header: {}",
                        address_for_message(&current_url)
                    ))
                })?;
            let invalid = |_| PluginError::new("Invalid URL");
            let from = Url::parse(&current_url).map_err(invalid)?;
            let to = from.join(location).map_err(invalid)?;
            if to.origin() != from.origin() {
                current_headers = None;
            }
            current_url = to.href();
            continue;
        }
        if !(200..300).contains(&response.status) {
            return Err(PluginError::new(format!(
                "Failed to fetch marketplace: {} {}",
                response.status, response.status_text
            )));
        }
        // A text decoder drops the byte order mark.
        let text = String::from_utf8_lossy(&response.body);
        return parse_json(text.strip_prefix('\u{feff}').unwrap_or(&text));
    }
    Err(PluginError::new(format!(
        "Marketplace fetch exceeded redirect limit: {}",
        address_for_message(url)
    )))
}

/// Fetches the catalogs of all known marketplaces or of one again. A marketplace that fails keeps
/// its catalog and gets the failure in its record.
pub fn update_marketplace(
    marketplace: Option<&str>,
    storage_root: &str,
    host: &MarketplaceHost,
    cancel: &CancelToken,
) -> Result<Vec<KnownMarketplaceRecord>, PluginError> {
    ensure_default_plugin_marketplaces(storage_root, host)?;
    let marketplace = marketplace.filter(|id| !id.is_empty());
    let mut selected = load_known_marketplaces_sync(storage_root)?;
    if let Some(marketplace) = marketplace {
        selected.retain(|record| record.id() == marketplace);
        if selected.is_empty() {
            return Err(PluginError::new(format!(
                "Marketplace not found: {marketplace}"
            )));
        }
    }
    let mut updated = Vec::new();
    for record in &selected {
        throw_if_aborted(cancel)?;
        match refresh_marketplace(record, storage_root, host, cancel) {
            Ok(record) => updated.push(record),
            // A cancellation says nothing about the marketplace: it is no failure of a refresh.
            Err(error) if cancel.is_cancelled() => return Err(error),
            Err(error) => {
                let diagnostic = to_validation_diagnostic(&error, Some(record.id()));
                let failure = json!({
                    "code": diagnostic.code,
                    "failedAt": host.now(),
                    "message": diagnostic.message,
                });
                persist_marketplace_refresh_failure(storage_root, record.id(), failure)?;
            }
        }
    }
    Ok(updated)
}

/// Forgets a marketplace. Its catalog stays on the disk.
pub fn remove_marketplace(marketplace: &str, storage_root: &str) -> Result<(), PluginError> {
    let mut known = load_known_marketplaces_sync(storage_root)?;
    known.retain(|record| record.id() != marketplace);
    write_known_marketplaces(storage_root, &known)
}

/// The stored catalog of a marketplace; `None` without a valid one.
pub fn load_marketplace_manifest_sync(
    storage_root: &str,
    marketplace: &str,
) -> Result<Option<PluginMarketplaceManifest>, PluginError> {
    let manifest_path = get_marketplace_manifest_path(storage_root, marketplace);
    // What a crash left is repaired first. While a writer is at work, the old directory is read
    // until the state file names the new one, so a reader never sees two generations.
    let readable_directory = recover_atomic_target_sync(&dirname(&manifest_path))?;
    let parsed = read_json_file_sync(&join(&readable_directory, &basename(&manifest_path)))?;
    Ok(parsed.as_ref().and_then(parse_marketplace_manifest))
}

/// The installed plugins of the storage directory.
pub fn load_installed_plugins_sync(
    storage_root: &str,
) -> Result<InstalledPluginsState, PluginError> {
    let parsed = read_json_file_sync(&join(storage_root, INSTALLED_PLUGINS_FILE))?;
    Ok(normalize_installed_plugins_state(parsed.as_ref()))
}

/// Stores the installed plugins.
pub fn save_installed_plugins(
    storage_root: &str,
    state: &InstalledPluginsState,
) -> Result<(), PluginError> {
    write_json_file(&join(storage_root, INSTALLED_PLUGINS_FILE), state)
}

/// The records of the installed plugins.
pub fn list_installed_plugin_records(
    storage_root: &str,
) -> Result<Vec<InstalledPluginRecord>, PluginError> {
    Ok(load_installed_plugins_sync(storage_root)?.plugins)
}

/// The directory of an installed plugin.
pub fn resolve_installed_plugin_root(
    storage_root: &str,
    record: &InstalledPluginRecord,
) -> Result<String, PluginError> {
    let root = match record.install_path() {
        "" => get_plugin_cache_dir(
            storage_root,
            record.marketplace(),
            record.name(),
            record.version(),
        ),
        path => path.to_string(),
    };
    recover_atomic_target_sync(&root)
}

/// What [`install_marketplace_plugin`] installs.
#[derive(Clone, Copy)]
pub struct InstallMarketplacePluginInput<'a> {
    /// The marketplace.
    pub marketplace: &'a str,
    /// The plugin.
    pub name: &'a str,
    /// The storage directory.
    pub storage_root: &'a str,
    /// Where it counts.
    pub scope: InstallScope,
    /// The other marketplaces its dependencies may come from; those the catalog allows without.
    pub allow_cross_marketplaces: Option<&'a [String]>,
}

/// Installs a plugin and everything it needs, all of them or none.
pub fn install_marketplace_plugin(
    input: &InstallMarketplacePluginInput<'_>,
    host: &MarketplaceHost,
    cancel: &CancelToken,
) -> Result<MarketplaceInstallResult, PluginError> {
    let storage_root = input.storage_root;
    ensure_marketplace_manifest_available(input.marketplace, storage_root, host, cancel)?;
    throw_if_aborted(cancel)?;
    let root_manifest = load_marketplace_manifest_sync(storage_root, input.marketplace)?;
    let allowed = match input.allow_cross_marketplaces {
        Some(allowed) => allowed.to_vec(),
        None => allowed_marketplaces(root_manifest.as_ref()),
    };
    let closure = resolve_dependency_closure(input.name, input.marketplace, &allowed, &|id| {
        load_marketplace_manifest_sync(storage_root, id)
    })?;
    let mut state = load_installed_plugins_sync(storage_root)?;
    let mut activations = Vec::new();
    let installed = install_closure(&closure, input, host, cancel, &mut state, &mut activations);
    let installed = installed.map_err(|error| {
        let mut rollback_error = None;
        for activation in activations.iter_mut().rev() {
            if let Err(error) = activation.rollback() {
                rollback_error.get_or_insert(error);
            }
        }
        append_plugin_source_cleanup_error(error, rollback_error.as_ref())
    })?;
    for activation in &mut activations {
        activation.finalize();
    }
    Ok(MarketplaceInstallResult { closure, installed })
}

fn install_closure(
    closure: &[String],
    input: &InstallMarketplacePluginInput<'_>,
    host: &MarketplaceHost,
    cancel: &CancelToken,
    state: &mut InstalledPluginsState,
    activations: &mut Vec<AtomicDirectoryActivation>,
) -> Result<Vec<InstalledPluginRecord>, PluginError> {
    let mut installed = Vec::new();
    for plugin_id in closure {
        let (name, marketplace) = parse_plugin_id(plugin_id)?;
        let manifest = load_marketplace_manifest_sync(input.storage_root, marketplace)?
            .ok_or_else(|| PluginError::new(format!("Marketplace not found: {marketplace}")))?;
        let entry = manifest
            .plugins
            .iter()
            .find(|plugin| plugin.name == name)
            .ok_or_else(|| PluginError::new(format!("Plugin not found: {plugin_id}")))?;
        let (record, activation) = cache_marketplace_plugin(
            &PluginOfMarketplace {
                entry,
                marketplace,
                storage_root: input.storage_root,
                manifest: None,
                source_root: None,
            },
            input.scope,
            host,
            cancel,
            state,
        )?;
        installed.push(record);
        activations.extend(activation);
    }
    throw_if_aborted(cancel)?;
    save_installed_plugins(input.storage_root, state)?;
    Ok(installed)
}

/// What [`uninstall_marketplace_plugin`] removes besides the record.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct UninstallMarketplacePluginOptions {
    /// The plugin's cache directory, and its data directory with it.
    pub remove_cache: bool,
    /// Keep the data directory all the same (`plugins uninstall --keep-data`).
    pub keep_data: bool,
}

/// Uninstalls a plugin; the removed record, `None` when it is not installed.
pub fn uninstall_marketplace_plugin(
    plugin_id: &str,
    storage_root: &str,
    options: UninstallMarketplacePluginOptions,
) -> Result<Option<InstalledPluginRecord>, PluginError> {
    let mut state = load_installed_plugins_sync(storage_root)?;
    let index = state
        .plugins
        .iter()
        .position(|record| record.id() == plugin_id);
    let Some(index) = index else {
        return Ok(None);
    };
    let removed = state.plugins.remove(index);
    save_installed_plugins(storage_root, &state)?;
    if options.remove_cache {
        remove_path(removed.install_path())?;
        // The data directory holds the plugin's files and the commands generated from its
        // manifest: it goes with the last installation, so that a new one starts clean.
        if !options.keep_data {
            remove_path(&get_plugin_data_dir(storage_root, removed.id()))?;
        }
    }
    Ok(Some(removed))
}

fn error_diagnostic(
    code: PluginDiagnosticCode,
    message: String,
    path: Option<String>,
    plugin_id: Option<&str>,
) -> PluginValidationDiagnostic {
    PluginDiagnostic {
        code,
        message,
        path,
        plugin_id: plugin_id.map(str::to_string),
        severity: PluginDiagnosticSeverity::Error,
    }
}

fn warning_diagnostic(
    code: PluginDiagnosticCode,
    message: String,
    path: Option<&str>,
    plugin_id: &str,
) -> PluginValidationDiagnostic {
    PluginDiagnostic {
        severity: PluginDiagnosticSeverity::Warning,
        ..error_diagnostic(code, message, path.map(str::to_string), Some(plugin_id))
    }
}

/// The entry of a plugin in a stored catalog, or the diagnostic of what is missing.
fn find_marketplace_entry<'a>(
    manifest: Option<&'a PluginMarketplaceManifest>,
    marketplace: &str,
    name: &str,
    storage_root: &str,
) -> Result<&'a PluginMarketplaceEntry, PluginValidationDiagnostic> {
    let path = || Some(get_marketplace_manifest_path(storage_root, marketplace));
    let manifest = manifest.ok_or_else(|| {
        error_diagnostic(
            PluginDiagnosticCode::PluginMarketplaceInvalid,
            format!("Marketplace not found: {marketplace}"),
            path(),
            None,
        )
    })?;
    let entry = manifest.plugins.iter().find(|entry| entry.name == name);
    entry.ok_or_else(|| {
        error_diagnostic(
            PluginDiagnosticCode::PluginNotFound,
            format!("Plugin not found: {name}@{marketplace}"),
            path(),
            None,
        )
    })
}

/// Checks one plugin of a marketplace: its dependencies, its source and its manifest.
pub fn validate_marketplace_plugin(
    marketplace: &str,
    name: &str,
    storage_root: &str,
    host: &MarketplaceHost,
) -> Result<Vec<PluginValidationDiagnostic>, PluginError> {
    let cancel = CancelToken::new();
    let plugin_id = format!("{name}@{marketplace}");
    let available = ensure_marketplace_manifest_available(marketplace, storage_root, host, &cancel);
    if let Err(error) = available {
        return Ok(vec![to_validation_diagnostic(&error, Some(&plugin_id))]);
    }
    let manifest = load_marketplace_manifest_sync(storage_root, marketplace)?;
    let entry = match find_marketplace_entry(manifest.as_ref(), marketplace, name, storage_root) {
        Ok(entry) => entry,
        Err(diagnostic) => return Ok(vec![diagnostic]),
    };
    let mut diagnostics = Vec::new();
    push_dependency_diagnostics(
        &mut diagnostics,
        manifest.as_ref(),
        marketplace,
        name,
        &|id| load_marketplace_manifest_sync(storage_root, id),
    );
    let plugin = PluginOfMarketplace {
        entry,
        marketplace,
        storage_root,
        manifest: None,
        source_root: None,
    };
    match resolve_plugin_source_root(&plugin, host, &cancel) {
        Ok(resolved) => {
            diagnostics.extend(validate_plugin_root(
                entry,
                marketplace,
                &resolved.path,
                storage_root,
                host,
            ));
            clean_source(resolved.cleanup.as_ref());
        }
        Err(error) => diagnostics.push(to_validation_diagnostic(&error, Some(&plugin_id))),
    }
    Ok(diagnostics)
}

/// The components of one plugin with their descriptions, for the details of a marketplace. An
/// installed plugin is read from its directory, without a network; the source of another one is
/// fetched and removed again. Whatever cannot be read becomes a diagnostic beside the rest.
/// `with_write_lock` is taken only when a catalog has to be fetched and stored first.
pub fn describe_marketplace_plugin(
    marketplace: &str,
    name: &str,
    storage_root: &str,
    host: &MarketplaceHost,
    with_write_lock: Option<WithWriteLock<'_>>,
) -> Result<DescribeMarketplacePluginResult, PluginError> {
    let cancel = CancelToken::new();
    let plugin_id = format!("{name}@{marketplace}");
    let failed = |diagnostic| DescribeMarketplacePluginResult {
        diagnostics: vec![diagnostic],
        ..DescribeMarketplacePluginResult::default()
    };

    let installed = list_installed_plugin_records(storage_root)?
        .into_iter()
        .find(|record| record.marketplace() == marketplace && record.name() == name);
    if let Some(record) = installed {
        let root_path = resolve_installed_plugin_root(storage_root, &record)?;
        if directory_exists(&root_path) {
            return Ok(read_components_at_root(None, marketplace, &root_path));
        }
        // The record is there and its cache was removed: the source may still help.
    }

    let load = || -> Result<Option<PluginMarketplaceManifest>, PluginError> {
        if let Some(manifest) = load_marketplace_manifest_sync(storage_root, marketplace)? {
            return Ok(Some(manifest));
        }
        // Only here something is written, in line with installations and refreshes. The rest
        // takes no lock: a long download would hold up every details page.
        let mut fetch = || {
            ensure_marketplace_manifest_available(marketplace, storage_root, host, &cancel)
                .map(drop)
        };
        match with_write_lock {
            Some(with_write_lock) => with_write_lock(&mut fetch)?,
            None => fetch()?,
        }
        load_marketplace_manifest_sync(storage_root, marketplace)
    };
    let manifest = match load() {
        Ok(manifest) => manifest,
        Err(error) => return Ok(failed(to_validation_diagnostic(&error, Some(&plugin_id)))),
    };
    let entry = match find_marketplace_entry(manifest.as_ref(), marketplace, name, storage_root) {
        Ok(entry) => entry,
        Err(diagnostic) => return Ok(failed(diagnostic)),
    };
    let plugin = PluginOfMarketplace {
        entry,
        marketplace,
        storage_root,
        manifest: None,
        source_root: None,
    };
    Ok(match resolve_plugin_source_root(&plugin, host, &cancel) {
        Ok(resolved) => {
            let result = read_components_at_root(Some(entry), marketplace, &resolved.path);
            clean_source(resolved.cleanup.as_ref());
            result
        }
        Err(error) => failed(to_validation_diagnostic(&error, Some(&plugin_id))),
    })
}

/// Reads the manifest of a plugin's directory and lists its components. Without a readable
/// manifest the default directories still count.
fn read_components_at_root(
    entry: Option<&PluginMarketplaceEntry>,
    marketplace: &str,
    root_path: &str,
) -> DescribeMarketplacePluginResult {
    let no_entry = PluginMarketplaceEntry::default();
    let read = read_plugin_manifest_from_root(root_path, entry.unwrap_or(&no_entry))
        .ok()
        .flatten();
    let loaded = read.map(|read| LoadedPlugin {
        id: format!("{}@{marketplace}", read.manifest.name),
        manifest_path: read.manifest_path.unwrap_or_else(|| root_path.to_string()),
        manifest: read.manifest,
        marketplace: marketplace.to_string(),
        root_path: root_path.to_string(),
        source: PluginSource::Cache,
    });
    let manifest = loaded.as_ref().map(|loaded| &loaded.manifest);
    let mut diagnostics = Vec::new();
    let components =
        enumerate_plugin_components(root_path, manifest, loaded.as_ref(), &mut diagnostics);
    DescribeMarketplacePluginResult {
        components,
        diagnostics,
        metadata: manifest.and_then(to_manifest_display_metadata),
    }
}

/// The members of a `plugin.json` that can be shown; `None` without any.
fn to_manifest_display_metadata(
    manifest: &PluginManifest,
) -> Option<PluginManifestDisplayMetadata> {
    let author = manifest
        .author
        .as_ref()
        .and_then(normalize_author_value)
        .unwrap_or_default();
    let metadata = PluginManifestDisplayMetadata {
        author: author.name,
        author_url: author.url,
        homepage: manifest
            .homepage
            .clone()
            .filter(|homepage| !js_trim(homepage).is_empty()),
        version: manifest.version.clone().filter(|text| !text.is_empty()),
    };
    (metadata != PluginManifestDisplayMetadata::default()).then_some(metadata)
}

/// What [`validate_marketplace_source`] checks.
#[derive(Clone, Copy)]
pub struct ValidateMarketplaceSourceInput<'a> {
    /// The id the catalog must have.
    pub expected_id: Option<&'a str>,
    /// Only this plugin.
    pub plugin_name: Option<&'a str>,
    /// Where the catalog comes from.
    pub source: &'a MarketplaceSource,
    /// The storage directory.
    pub storage_root: &'a str,
}

/// Checks a marketplace without storing anything. The plugins with a source on the network are
/// not fetched.
pub fn validate_marketplace_source(
    input: &ValidateMarketplaceSourceInput<'_>,
    host: &MarketplaceHost,
    cancel: &CancelToken,
) -> Vec<PluginValidationDiagnostic> {
    let mut diagnostics = Vec::new();
    let loaded =
        load_marketplace_from_source(input.source, input.storage_root, false, host, cancel);
    match loaded {
        Ok(loaded) => {
            validate_loaded_marketplace(input, &loaded, host, cancel, &mut diagnostics);
            clean_source(loaded.cleanup.as_ref());
        }
        Err(error) => diagnostics.push(to_validation_diagnostic(&error, None)),
    }
    diagnostics
}

fn validate_loaded_marketplace(
    input: &ValidateMarketplaceSourceInput<'_>,
    loaded: &LoadMarketplaceResult,
    host: &MarketplaceHost,
    cancel: &CancelToken,
    diagnostics: &mut Vec<PluginValidationDiagnostic>,
) {
    let manifest = &loaded.manifest;
    let marketplace = manifest.name.as_str();
    if let Some(expected) = input
        .expected_id
        .filter(|id| !id.is_empty() && *id != marketplace)
    {
        diagnostics.push(error_diagnostic(
            PluginDiagnosticCode::PluginMarketplaceInvalid,
            format!(
                "Marketplace declaration id mismatch: expected {expected}, received {marketplace}"
            ),
            None,
            Some(expected),
        ));
        return;
    }
    if manifest.plugins.is_empty() {
        diagnostics.push(PluginDiagnostic {
            severity: PluginDiagnosticSeverity::Warning,
            ..error_diagnostic(
                PluginDiagnosticCode::PluginMarketplaceInvalid,
                format!("Marketplace has no plugins: {marketplace}"),
                None,
                None,
            )
        });
    }
    let plugin_name = input.plugin_name.filter(|name| !name.is_empty());
    let entries: Vec<&PluginMarketplaceEntry> = manifest
        .plugins
        .iter()
        .filter(|entry| plugin_name.is_none_or(|name| entry.name == name))
        .collect();
    if let (Some(name), true) = (plugin_name, entries.is_empty()) {
        let plugin_id = format!("{name}@{marketplace}");
        diagnostics.push(error_diagnostic(
            PluginDiagnosticCode::PluginNotFound,
            format!("Plugin not found: {plugin_id}"),
            None,
            Some(&plugin_id),
        ));
        return;
    }
    for entry in entries {
        diagnostics.extend(validate_marketplace_entry_shape(entry, marketplace));
        push_dependency_diagnostics(
            diagnostics,
            Some(manifest),
            marketplace,
            &entry.name,
            &|id| {
                if id == marketplace {
                    return Ok(Some(manifest.clone()));
                }
                load_marketplace_manifest_sync(input.storage_root, id)
            },
        );
        if let Some(deferred) = get_marketplace_source_validation_deferral(entry, marketplace) {
            diagnostics.push(deferred);
            push_entry_compatibility_diagnostics(diagnostics, entry, marketplace);
            continue;
        }
        let plugin = PluginOfMarketplace {
            entry,
            marketplace,
            storage_root: input.storage_root,
            manifest: Some(manifest),
            source_root: loaded.source_root.as_deref(),
        };
        match resolve_plugin_source_root(&plugin, host, cancel) {
            Ok(resolved) => {
                diagnostics.extend(validate_plugin_root(
                    entry,
                    marketplace,
                    &resolved.path,
                    input.storage_root,
                    host,
                ));
                clean_source(resolved.cleanup.as_ref());
            }
            Err(error) => {
                let plugin_id = format!("{}@{marketplace}", entry.name);
                diagnostics.push(to_validation_diagnostic(&error, Some(&plugin_id)));
                // Nothing is installed, and still the user sees what the entry declares: its
                // capabilities are read from the catalog when the source cannot be.
                push_entry_compatibility_diagnostics(diagnostics, entry, marketplace);
            }
        }
    }
}

/// Checks a plugin or a marketplace on the disk and writes nothing. The path is a directory or a
/// manifest in it; a directory is first taken for a marketplace, then for a plugin.
pub fn validate_local_plugin_path(
    path: &str,
    storage_root: &str,
    host: &MarketplaceHost,
    cancel: &CancelToken,
) -> Vec<PluginValidationDiagnostic> {
    let resolved = resolve_path(&host.cwd, path);
    let failed = |code, message: String, path: &str| {
        vec![error_diagnostic(
            code,
            message,
            Some(path.to_string()),
            None,
        )]
    };
    if !path_exists(&resolved) {
        return failed(
            PluginDiagnosticCode::PluginManifestNotFound,
            format!("Path does not exist: {resolved}"),
            &resolved,
        );
    }
    let root_path = if Path::new(&resolved).is_dir() {
        resolved
    } else {
        resolve_manifest_root_from_file(&resolved)
    };
    if find_marketplace_manifest_path(&root_path, None).is_some() {
        return validate_marketplace_source(
            &ValidateMarketplaceSourceInput {
                expected_id: None,
                plugin_name: None,
                source: &source_with_ref("directory", "path", &root_path, None),
                storage_root,
            },
            host,
            cancel,
        );
    }
    let Some(manifest_path) = find_plugin_manifest_path(&root_path) else {
        return failed(
            PluginDiagnosticCode::PluginManifestNotFound,
            format!("Plugin manifest not found: {root_path}"),
            &root_path,
        );
    };
    let parsed = match read_json(&manifest_path) {
        Ok(parsed) => parsed,
        Err(error) => {
            return failed(
                PluginDiagnosticCode::PluginManifestInvalid,
                error.message,
                &manifest_path,
            );
        }
    };
    let name = match js_trim(parsed["name"].as_str().unwrap_or_default()) {
        "" => basename(&root_path),
        name => name.to_string(),
    };
    // No catalog names this plugin: an entry with the manifest's own name takes it through the
    // same checks as an installed one.
    let entry = PluginMarketplaceEntry {
        name,
        ..PluginMarketplaceEntry::default()
    };
    validate_plugin_root(&entry, "inline", &root_path, storage_root, host)
}

/// The plugin's directory of a manifest file.
fn resolve_manifest_root_from_file(file_path: &str) -> String {
    let dir = dirname(file_path);
    let name = basename(&dir);
    if name.starts_with('.') && name.ends_with("-plugin") {
        return dirname(&dir);
    }
    dir
}

/// The file of a marketplace's stored catalog.
pub fn get_marketplace_manifest_path(storage_root: &str, marketplace: &str) -> String {
    [
        "marketplaces",
        &sanitize_plugin_id(marketplace),
        MARKETPLACE_FILE,
    ]
    .iter()
    .fold(storage_root.to_string(), |path, part| join(&path, part))
}

fn allowed_marketplaces(manifest: Option<&PluginMarketplaceManifest>) -> Vec<String> {
    manifest
        .and_then(|manifest| manifest.allow_cross_marketplace_dependencies_on.clone())
        .unwrap_or_default()
}

type LoadManifest<'a> = &'a dyn Fn(&str) -> Result<Option<PluginMarketplaceManifest>, PluginError>;

struct DependencyWalk<'a> {
    allowed: &'a [String],
    closure: Vec<String>,
    load: LoadManifest<'a>,
    marketplace: &'a str,
    visiting: Vec<String>,
}

/// The ids of a plugin and everything it needs, the needed ones first.
fn resolve_dependency_closure(
    name: &str,
    marketplace: &str,
    allowed: &[String],
    load: LoadManifest<'_>,
) -> Result<Vec<String>, PluginError> {
    let root_id = format!("{name}@{marketplace}");
    let mut walk = DependencyWalk {
        allowed,
        closure: Vec::new(),
        load,
        marketplace,
        visiting: Vec::new(),
    };
    walk.visit(&root_id, &root_id)?;
    Ok(walk.closure)
}

impl DependencyWalk<'_> {
    fn visit(&mut self, plugin_id: &str, required_by: &str) -> Result<(), PluginError> {
        let (name, marketplace) = parse_plugin_id(plugin_id)?;
        if marketplace != self.marketplace && !self.allowed.iter().any(|id| id == marketplace) {
            return Err(PluginError::new(format!(
                "Cross-marketplace dependency is blocked: {plugin_id} required by {required_by}"
            )));
        }
        if self.visiting.iter().any(|id| id == plugin_id) {
            return Err(PluginError::new(format!(
                "Plugin dependency cycle: {} -> {plugin_id}",
                self.visiting.join(" -> ")
            )));
        }
        if self.closure.iter().any(|id| id == plugin_id) {
            return Ok(());
        }
        if self.visiting.len() >= MAX_DEPENDENCY_DEPTH {
            return Err(PluginError::new("Maximum call stack size exceeded."));
        }
        let manifest = (self.load)(marketplace)?.ok_or_else(|| {
            PluginError::new(format!(
                "Marketplace not found for dependency: {marketplace}"
            ))
        })?;
        let entry = manifest
            .plugins
            .iter()
            .find(|plugin| plugin.name == name)
            .ok_or_else(|| {
                PluginError::new(format!(
                    "Dependency not found: {plugin_id} required by {required_by}"
                ))
            })?;
        self.visiting.push(plugin_id.to_string());
        for dependency in entry.dependencies.iter().flatten() {
            self.visit(&qualify_dependency(dependency, marketplace), plugin_id)?;
        }
        self.visiting.pop();
        self.closure.push(plugin_id.to_string());
        Ok(())
    }
}

/// A plugin as its marketplace lists it.
struct PluginOfMarketplace<'a> {
    entry: &'a PluginMarketplaceEntry,
    marketplace: &'a str,
    storage_root: &'a str,
    /// The catalog when it is not the stored one.
    manifest: Option<&'a PluginMarketplaceManifest>,
    /// The marketplace's directory when it is not the stored one.
    source_root: Option<&'a str>,
}

/// Copies a plugin into the cache and puts its record into `state`; the record of this
/// installation and the exchange of the cache directory, when there was one.
fn cache_marketplace_plugin(
    plugin: &PluginOfMarketplace<'_>,
    scope: InstallScope,
    host: &MarketplaceHost,
    cancel: &CancelToken,
    state: &mut InstalledPluginsState,
) -> Result<(InstalledPluginRecord, Option<AtomicDirectoryActivation>), PluginError> {
    throw_if_aborted(cancel)?;
    let source_root = resolve_plugin_source_root(plugin, host, cancel)?;
    let cached = activate_plugin_cache(plugin, &source_root.path, cancel);
    // The cache is there: a temporary directory that stays does not stop the installation.
    clean_source(source_root.cleanup.as_ref());
    let (version, target, activation) = cached?;

    let entry = plugin.entry;
    let now = host.now();
    let mut record = JsonRecord::new();
    let id = format!("{}@{}", entry.name, plugin.marketplace);
    record.insert("id".into(), json!(id));
    record.insert("name".into(), json!(entry.name));
    record.insert("marketplace".into(), json!(plugin.marketplace));
    record.insert("version".into(), json!(version));
    record.insert("installPath".into(), json!(target));
    record.insert("installedAt".into(), json!(now));
    record.insert("updatedAt".into(), json!(now));
    record.insert("scope".into(), json!(scope.as_str()));
    if let Some(dependencies) = &entry.dependencies {
        record.insert("dependencies".into(), json!(dependencies));
    }
    if let Some(source) = &entry.source {
        record.insert("source".into(), source.clone());
    }
    if let Some(activation) = &activation {
        record.insert(
            "cacheTransactionId".into(),
            json!(activation.transaction_id),
        );
    }
    let record = InstalledPluginRecord(record);
    match state.plugins.iter_mut().find(|known| known.id() == id) {
        Some(known) => {
            let installed_at = known.0.get("installedAt").cloned();
            known.0.shift_remove("cacheTransactionId");
            known.0.extend(record.0.clone());
            if let Some(installed_at) = installed_at {
                known.0.insert("installedAt".into(), installed_at);
            }
        }
        None => state.plugins.push(record.clone()),
    }
    Ok((record, activation))
}

/// The version, the cache directory and the exchange that filled it.
fn activate_plugin_cache(
    plugin: &PluginOfMarketplace<'_>,
    source_path: &str,
    cancel: &CancelToken,
) -> Result<(String, String, Option<AtomicDirectoryActivation>), PluginError> {
    let entry = plugin.entry;
    // An archive with several entries at its top and no declared path resolves to the directory
    // around them. It must be a plugin before it replaces a good cache; an entry that is not
    // strict makes its own manifest.
    if entry.source.as_ref().is_some_and(is_zip_plugin_url_source) {
        assert_zip_plugin_install_root(source_path, entry, plugin.marketplace)?;
    }
    // The version of the directory and of the record is the one in the plugin's own manifest,
    // which the loader and the user interface show: the catalog entry of a git plugin rarely has
    // one.
    let version = resolve_installed_plugin_version(source_path, entry);
    let target = get_plugin_cache_dir(
        plugin.storage_root,
        plugin.marketplace,
        &entry.name,
        &version,
    );
    // The source of a bundled plugin is its cache directory: a copy onto itself would delete it.
    if resolve_from_cwd(source_path) == resolve_from_cwd(&target) {
        ensure_marketplace_entry_manifest(entry, &target)?;
        return Ok((version, target, None));
    }
    let activation = activate_directory_atomically(&ActivateDirectoryAtomicallyInput {
        authority_path: Some(&join(plugin.storage_root, INSTALLED_PLUGINS_FILE)),
        prepare: Some(&|staged_path| ensure_marketplace_entry_manifest(entry, staged_path)),
        cancel,
        source_path: Some(source_path),
        target_path: &target,
    })?;
    Ok((version, target, Some(activation)))
}

/// What removes a fetched source.
enum SourceCleanup {
    /// The directory of a clone.
    Directory(String),
    /// An extracted archive.
    Archive(ResolvedZipPluginSourceRoot),
}

impl SourceCleanup {
    fn run(&self) -> Option<PluginError> {
        cleanup_plugin_source_best_effort(|| match self {
            SourceCleanup::Directory(path) => remove_path(path),
            SourceCleanup::Archive(archive) => archive.cleanup(),
        })
    }
}

/// Removes a fetched source as well as it can be done.
fn clean_source(cleanup: Option<&SourceCleanup>) {
    if let Some(cleanup) = cleanup {
        cleanup.run();
    }
}

struct ResolvedPluginSourceRoot {
    cleanup: Option<SourceCleanup>,
    path: String,
}

impl ResolvedPluginSourceRoot {
    fn local(path: String) -> ResolvedPluginSourceRoot {
        ResolvedPluginSourceRoot {
            cleanup: None,
            path,
        }
    }

    fn archive(archive: ResolvedZipPluginSourceRoot) -> ResolvedPluginSourceRoot {
        ResolvedPluginSourceRoot {
            path: archive.path.clone(),
            cleanup: Some(SourceCleanup::Archive(archive)),
        }
    }
}

/// The directory a plugin can be read from, fetched when its source is on the network.
fn resolve_plugin_source_root(
    plugin: &PluginOfMarketplace<'_>,
    host: &MarketplaceHost,
    cancel: &CancelToken,
) -> Result<ResolvedPluginSourceRoot, PluginError> {
    throw_if_aborted(cancel)?;
    let entry = plugin.entry;
    let marketplace_dir = match plugin.source_root {
        Some(source_root) => source_root.to_string(),
        None => dirname(&get_marketplace_manifest_path(
            plugin.storage_root,
            plugin.marketplace,
        )),
    };
    let stored;
    let manifest = match plugin.manifest {
        Some(manifest) => Some(manifest),
        None => {
            stored = load_marketplace_manifest_sync(plugin.storage_root, plugin.marketplace)?;
            stored.as_ref()
        }
    };
    let plugin_base_dir = resolve_marketplace_plugin_base_dir(marketplace_dir, manifest);
    match &entry.source {
        // The bundled plugins: these words are no paths, the plugin is in its cache directory.
        Some(Value::String(source)) if source == "filesystem" || source == "sea" => {
            let computed = get_plugin_cache_dir(
                plugin.storage_root,
                plugin.marketplace,
                &entry.name,
                entry.version.as_deref().unwrap_or(DEFAULT_VERSION),
            );
            entry
                .cache_path
                .iter()
                .filter(|path| !path.is_empty())
                .chain([&computed])
                .find(|path| directory_exists(path))
                .map(|path| ResolvedPluginSourceRoot::local(path.clone()))
                .ok_or_else(|| {
                    PluginError::new(format!(
                        "Bundled plugin cache directory missing: {}@{}",
                        entry.name, plugin.marketplace
                    ))
                })
        }
        Some(Value::String(source)) => {
            let relative = source.strip_prefix("./").unwrap_or(source);
            resolve_inside(&plugin_base_dir, relative)
                .into_iter()
                .chain([resolve_path(&host.cwd, source)])
                .find(|path| directory_exists(path))
                .map(ResolvedPluginSourceRoot::local)
                .ok_or_else(|| {
                    PluginError::new(format!("Unsupported or missing plugin source: {source}"))
                })
        }
        Some(Value::Object(source)) => resolve_declared_plugin_source(plugin, source, host, cancel),
        _ => {
            let local_by_name = join(&plugin_base_dir, &entry.name);
            if directory_exists(&local_by_name) {
                return Ok(ResolvedPluginSourceRoot::local(local_by_name));
            }
            Err(PluginError::new(format!(
                "Plugin source is not supported for {}@{}",
                entry.name, plugin.marketplace
            )))
        }
    }
}

fn unsupported_plugin_source(source: &str) -> PluginError {
    PluginError::of_kind(
        PluginErrorKind::UnsupportedPluginSource,
        format!("Plugin source is recognized but not supported in this runtime: {source}"),
    )
}

fn resolve_declared_plugin_source(
    plugin: &PluginOfMarketplace<'_>,
    source: &JsonRecord,
    host: &MarketplaceHost,
    cancel: &CancelToken,
) -> Result<ResolvedPluginSourceRoot, PluginError> {
    let repository = |url: String| RepositoryPluginSource {
        path: text_of(source, "path").map(str::to_string),
        reference: text_of(source, "ref").map(str::to_string),
        sha: identity_pin(source),
        url,
    };
    let kind = text_of(source, "source").unwrap_or_default();
    match kind {
        "directory" => {
            let path = read_required_plugin_source_string(source, "path", "directory path")?;
            let path = resolve_path(&host.cwd, path);
            if directory_exists(&path) {
                return Ok(ResolvedPluginSourceRoot::local(path));
            }
            Err(PluginError::new(format!(
                "Plugin source directory does not exist: {path}"
            )))
        }
        "github" => {
            let repo = read_required_plugin_source_string(source, "repo", "GitHub repo")?;
            let url = format!("https://github.com/{repo}.git");
            resolve_repository_plugin_source(&repository(url), host, cancel)
        }
        "git" => {
            let url = read_required_plugin_source_string(source, "url", "Git URL")?;
            resolve_repository_plugin_source(&repository(url.to_string()), host, cancel)
        }
        "url" => {
            let url = read_required_plugin_source_string(source, "url", "URL")?;
            match text_of(source, "type").unwrap_or_default() {
                "zip" => resolve_zip_plugin_source(
                    &ResolveHttpZipSourceInput {
                        headers: read_plugin_source_headers(source)?,
                        path: read_optional_zip_plugin_source_path(source)?,
                        sha256: Some(read_required_zip_plugin_source_sha256(source)?.to_string()),
                        strip_root: read_optional_zip_plugin_source_strip_root(source)?,
                        url: url.to_string(),
                        client: host.client.clone(),
                        temp_dir: Some(host.temp_dir()),
                        ..ResolveHttpZipSourceInput::default()
                    },
                    cancel,
                )
                .map(ResolvedPluginSourceRoot::archive),
                "" | "git" => {
                    resolve_repository_plugin_source(&repository(url.to_string()), host, cancel)
                }
                other => Err(unsupported_plugin_source(&format!("url:{other}"))),
            }
        }
        "git-subdir" => {
            let path = read_required_plugin_source_string(source, "path", "git-subdir path")?;
            let url = read_required_plugin_source_string(source, "url", "git-subdir URL")?;
            let input = RepositoryPluginSource {
                path: Some(path.to_string()),
                ..repository(normalize_git_url(url))
            };
            resolve_repository_plugin_source(&input, host, cancel)
        }
        "npm" | "pip" => Err(unsupported_plugin_source(kind)),
        // A wrong declaration never falls back to a directory of the plugin's name: that would
        // install something else.
        _ => Err(PluginError::new(format!(
            "Plugin source is invalid or unsupported for {}@{}: {}",
            plugin.entry.name,
            plugin.marketplace,
            if kind.is_empty() {
                "missing kind"
            } else {
                kind
            }
        ))),
    }
}

/// [`read_plugin_source_identity_pin`] by its older name.
pub fn read_plugin_source_sha(source: Option<&Value>) -> Option<String> {
    read_plugin_source_identity_pin(source)
}

/// What identifies the content of a source: the digest of an archive, else the commit (`sha`, or
/// `commit` as older and foreign catalogs write it).
pub fn read_plugin_source_identity_pin(source: Option<&Value>) -> Option<String> {
    record_of(source).and_then(identity_pin)
}

fn identity_pin(source: &JsonRecord) -> Option<String> {
    let digest = read_zip_plugin_source_sha256(Some(&Value::Object(source.clone())));
    digest.filter(|digest| !digest.is_empty()).or_else(|| {
        text_of(source, "sha")
            .or_else(|| text_of(source, "commit"))
            .map(str::to_string)
    })
}

fn read_required_zip_plugin_source_sha256(source: &JsonRecord) -> Result<&str, PluginError> {
    text_of(source, "sha256")
        .ok_or_else(|| PluginError::new("Plugin zip source sha256 is required"))
}

fn read_required_plugin_source_string<'a>(
    source: &'a JsonRecord,
    field: &str,
    label: &str,
) -> Result<&'a str, PluginError> {
    text_of(source, field)
        .filter(|value| !js_trim(value).is_empty())
        .ok_or_else(|| {
            PluginError::new(format!(
                "Plugin {label} source requires a non-empty {field}"
            ))
        })
}

fn read_optional_zip_plugin_source_path(
    source: &JsonRecord,
) -> Result<Option<String>, PluginError> {
    match source.get("path") {
        None => Ok(None),
        Some(Value::String(path)) => Ok(Some(path.clone())),
        Some(_) => Err(PluginError::new("Plugin zip source path must be a string")),
    }
}

fn read_optional_zip_plugin_source_strip_root(
    source: &JsonRecord,
) -> Result<Option<bool>, PluginError> {
    match source.get("stripRoot") {
        None => Ok(None),
        Some(Value::Bool(strip_root)) => Ok(Some(*strip_root)),
        Some(_) => Err(PluginError::new(
            "Plugin zip source stripRoot must be a boolean",
        )),
    }
}

fn read_plugin_source_headers(
    source: &JsonRecord,
) -> Result<Option<Vec<(String, String)>>, PluginError> {
    let headers = match source.get("headers") {
        None => return Ok(None),
        Some(Value::Object(headers)) => headers,
        Some(_) => {
            return Err(PluginError::new(
                "Plugin zip source headers must be an object",
            ));
        }
    };
    js_entries(headers)
        .into_iter()
        .map(|(key, value)| match value {
            Value::String(text) => Ok((key.clone(), text.clone())),
            _ => Err(PluginError::new(format!(
                "Plugin zip source header must be a string: {key}"
            ))),
        })
        .collect::<Result<_, _>>()
        .map(Some)
}

/// A plugin in a repository.
struct RepositoryPluginSource {
    path: Option<String>,
    reference: Option<String>,
    sha: Option<String>,
    url: String,
}

fn resolve_git_plugin_source(
    input: &RepositoryPluginSource,
    host: &MarketplaceHost,
    cancel: &CancelToken,
) -> Result<ResolvedPluginSourceRoot, PluginError> {
    let dir = clone_plugin_source(input, host, cancel)?;
    let cleanup = SourceCleanup::Directory(dir.clone());
    let Some(path) = input.path.as_ref().filter(|path| !path.is_empty()) else {
        return Ok(ResolvedPluginSourceRoot {
            cleanup: Some(cleanup),
            path: dir,
        });
    };
    // The original leaves the clone behind when the operation is cancelled right here.
    throw_if_aborted(cancel).inspect_err(|_| clean_source(Some(&cleanup)))?;
    match resolve_inside(&dir, path).filter(|subdir| directory_exists(subdir)) {
        Some(path) => Ok(ResolvedPluginSourceRoot {
            cleanup: Some(cleanup),
            path,
        }),
        None => Err(append_plugin_source_cleanup_error(
            PluginError::new(format!("Plugin source subdirectory does not exist: {path}")),
            cleanup.run().as_ref(),
        )),
    }
}

/// The archive of a public GitHub repository, else a clone.
fn resolve_repository_plugin_source(
    input: &RepositoryPluginSource,
    host: &MarketplaceHost,
    cancel: &CancelToken,
) -> Result<ResolvedPluginSourceRoot, PluginError> {
    let archive = resolve_github_archive_source(
        &ResolveGitHubArchiveSourceInput {
            path: input.path.clone(),
            pin: input.sha.clone().or_else(|| input.reference.clone()),
            url: input.url.clone(),
            client: host.client.clone(),
            temp_dir: Some(host.temp_dir()),
        },
        cancel,
    );
    match archive {
        Ok(archive) => Ok(ResolvedPluginSourceRoot::archive(archive)),
        Err(error) if should_fallback_github_archive_to_git(&error) => {
            resolve_git_plugin_source(input, host, cancel)
        }
        Err(error) => Err(create_archive_fetch_error(&input.url, &error)),
    }
}

fn clone_plugin_source(
    input: &RepositoryPluginSource,
    host: &MarketplaceHost,
    cancel: &CancelToken,
) -> Result<String, PluginError> {
    let dir = make_temporary_directory(&join(&host.temp_dir(), PLUGIN_SOURCE_TEMP_PREFIX))?;
    let sha = input.sha.as_deref().filter(|sha| !sha.is_empty());
    let mut args = vec!["clone"];
    if sha.is_none() {
        args.extend(["--depth", "1"]);
    }
    if let Some(reference) = input.reference.as_deref().filter(|text| !text.is_empty()) {
        args.extend(["--branch", reference]);
    }
    args.extend([input.url.as_str(), dir.as_str()]);
    let cloned = exec_git_clone_with_retry(&args, &dir, host, cancel).and_then(|()| match sha {
        Some(sha) => exec_git_command(&["-C", &dir, "checkout", sha], host, cancel),
        None => Ok(()),
    });
    match cloned {
        Ok(()) => Ok(dir),
        Err(error) => {
            let cleanup_error = SourceCleanup::Directory(dir).run();
            Err(append_plugin_source_cleanup_error(
                error,
                cleanup_error.as_ref(),
            ))
        }
    }
}

fn normalize_git_url(value: &str) -> String {
    if js_test("^[^/]+/[^/]+$", value) && !value.contains(':') {
        return format!("https://github.com/{value}.git");
    }
    value.to_string()
}

fn resolve_marketplace_plugin_base_dir(
    marketplace_dir: String,
    manifest: Option<&PluginMarketplaceManifest>,
) -> String {
    manifest
        .and_then(|manifest| manifest.plugin_root.as_deref())
        .filter(|plugin_root| !plugin_root.is_empty())
        .and_then(|plugin_root| resolve_inside(&marketplace_dir, plugin_root))
        .filter(|resolved| directory_exists(resolved))
        .unwrap_or(marketplace_dir)
}

/// Writes the manifest of a plugin that has none and whose entry is not strict.
fn ensure_marketplace_entry_manifest(
    entry: &PluginMarketplaceEntry,
    target: &str,
) -> Result<(), PluginError> {
    if find_plugin_manifest_path(target).is_some() || entry.strict != Some(false) {
        return Ok(());
    }
    let manifest_dir = join(target, ".claude-plugin");
    make_directories(&manifest_dir)?;
    write_json_file(
        &join(&manifest_dir, "plugin.json"),
        &create_manifest_from_marketplace_entry(entry),
    )
}

fn assert_zip_plugin_install_root(
    root_path: &str,
    entry: &PluginMarketplaceEntry,
    marketplace: &str,
) -> Result<(), PluginError> {
    let read = read_plugin_manifest_from_root(root_path, entry)?.ok_or_else(|| {
        PluginError::new(format!(
            "Plugin manifest not found: {}@{marketplace}",
            entry.name
        ))
    })?;
    if read.manifest.name != entry.name {
        return Err(PluginError::new(name_mismatch(&read.manifest, entry)));
    }
    Ok(())
}

fn name_mismatch(manifest: &PluginManifest, entry: &PluginMarketplaceEntry) -> String {
    format!(
        "Plugin manifest name '{}' does not match marketplace entry '{}'",
        manifest.name, entry.name
    )
}

fn create_manifest_from_marketplace_entry(entry: &PluginMarketplaceEntry) -> JsonRecord {
    let mut raw = entry.raw.clone();
    for key in ENTRY_ONLY_KEYS {
        raw.shift_remove(key);
    }
    raw.insert("name".into(), json!(entry.name));
    let version = entry.version.as_deref().unwrap_or(DEFAULT_VERSION);
    raw.insert("version".into(), json!(version));
    raw
}

/// A catalog that was read from its source.
struct LoadMarketplaceResult {
    cleanup: Option<SourceCleanup>,
    manifest: PluginMarketplaceManifest,
    /// The directory it was in.
    source_root: Option<String>,
}

fn unsupported_marketplace_source(source: &str) -> PluginError {
    PluginError::of_kind(
        PluginErrorKind::UnsupportedMarketplaceSource,
        format!("Marketplace source is recognized but not supported in this runtime: {source}"),
    )
}

/// Reads a catalog from its source. With `persist` a catalog in a directory is stored at once.
fn load_marketplace_from_source(
    source: &MarketplaceSource,
    storage_root: &str,
    persist: bool,
    host: &MarketplaceHost,
    cancel: &CancelToken,
) -> Result<LoadMarketplaceResult, PluginError> {
    throw_if_aborted(cancel)?;
    let text = |key: &str| text_of(source, key);
    let member = |key: &str| js_string_of(source.get(key));
    let persist_directory = |directory: &str, manifest: &PluginMarketplaceManifest| {
        if persist {
            stage_marketplace_directory(
                Some(directory),
                storage_root,
                &manifest.name,
                &manifest.raw,
                cancel,
            )?
            .finalize();
        }
        Ok::<(), PluginError>(())
    };
    let kind = member("source");
    match kind.as_str() {
        "settings" => Ok(LoadMarketplaceResult {
            cleanup: None,
            manifest: normalize_marketplace_manifest(
                record_of(source.get("marketplace"))
                    .ok_or_else(|| PluginError::new("Marketplace manifest is invalid"))?,
            ),
            source_root: None,
        }),
        "file" => {
            let path = member("path");
            Ok(LoadMarketplaceResult {
                cleanup: None,
                manifest: parse_required_marketplace_manifest(&read_json(&path)?)?,
                source_root: Some(dirname(&path)),
            })
        }
        "directory" => {
            let path = member("path");
            let file = find_marketplace_manifest_path(&path, None).ok_or_else(|| {
                PluginError::new(format!(
                    "Marketplace manifest not found in directory: {path}"
                ))
            })?;
            let manifest = parse_required_marketplace_manifest(&read_json(&file)?)?;
            persist_directory(&path, &manifest)?;
            Ok(LoadMarketplaceResult {
                cleanup: None,
                manifest,
                source_root: Some(path),
            })
        }
        "url" => {
            let headers = record_of(source.get("headers")).map(|headers| {
                js_entries(headers)
                    .into_iter()
                    .map(|(name, value)| (name.clone(), js_string(value)))
                    .collect()
            });
            let timeout = MARKETPLACE_JSON_TIMEOUT_MS;
            let parsed = request_marketplace_json(host, &member("url"), headers, cancel, timeout)?;
            Ok(LoadMarketplaceResult {
                cleanup: None,
                manifest: parse_required_marketplace_manifest(&parsed)?,
                source_root: None,
            })
        }
        "github" | "git" => {
            let (url, missing) = if kind == "github" {
                let repo = member("repo");
                let named = address_for_message(&repo);
                let missing = format!("Marketplace manifest not found in GitHub repo: {named}");
                (format!("https://github.com/{repo}.git"), missing)
            } else {
                let url = member("url");
                let named = address_for_message(&url);
                let missing = format!("Marketplace manifest not found in git repo: {named}");
                (url, missing)
            };
            let sparse_paths = texts_of(source.get("sparsePaths")).unwrap_or_default();
            let resolved = resolve_repository_marketplace_source(
                &url,
                text("ref"),
                &sparse_paths,
                host,
                cancel,
            )?;
            let read = || {
                let file = find_marketplace_manifest_path(&resolved.path, text("path"))
                    .ok_or_else(|| PluginError::new(missing))?;
                let manifest = parse_required_marketplace_manifest(&read_json(&file)?)?;
                persist_directory(&resolved.path, &manifest)?;
                Ok(manifest)
            };
            match read() {
                Ok(manifest) => Ok(LoadMarketplaceResult {
                    cleanup: resolved.cleanup,
                    manifest,
                    source_root: Some(resolved.path),
                }),
                Err(error) => {
                    let cleanup_error = resolved.cleanup.as_ref().and_then(SourceCleanup::run);
                    Err(append_plugin_source_cleanup_error(
                        error,
                        cleanup_error.as_ref(),
                    ))
                }
            }
        }
        other => Err(unsupported_marketplace_source(other)),
    }
}

fn resolve_repository_marketplace_source(
    url: &str,
    reference: Option<&str>,
    sparse_paths: &[String],
    host: &MarketplaceHost,
    cancel: &CancelToken,
) -> Result<ResolvedPluginSourceRoot, PluginError> {
    // An archive holds the whole repository: a large one that a sparse checkout can fetch would
    // fail at the limit of a download, so a source with `sparsePaths` goes to git at once.
    if sparse_paths.is_empty() {
        let archive = resolve_github_archive_source(
            &ResolveGitHubArchiveSourceInput {
                path: None,
                pin: reference.map(str::to_string),
                url: url.to_string(),
                client: host.client.clone(),
                temp_dir: Some(host.temp_dir()),
            },
            cancel,
        );
        match archive {
            Ok(archive) => return Ok(ResolvedPluginSourceRoot::archive(archive)),
            Err(error) if should_fallback_github_archive_to_git(&error) => {}
            Err(error) => return Err(create_archive_fetch_error(url, &error)),
        }
    }
    let dir = clone_marketplace_source(url, reference, sparse_paths, host, cancel)?;
    Ok(ResolvedPluginSourceRoot {
        cleanup: Some(SourceCleanup::Directory(dir.clone())),
        path: dir,
    })
}

fn clone_marketplace_source(
    url: &str,
    reference: Option<&str>,
    sparse_paths: &[String],
    host: &MarketplaceHost,
    cancel: &CancelToken,
) -> Result<String, PluginError> {
    let dir = make_temporary_directory(&join(&host.temp_dir(), MARKETPLACE_SOURCE_TEMP_PREFIX))?;
    let mut args = vec!["clone", "--depth", "1"];
    if let Some(reference) = reference.filter(|reference| !reference.is_empty()) {
        args.extend(["--branch", reference]);
    }
    if !sparse_paths.is_empty() {
        args.extend(["--filter=blob:none", "--sparse"]);
    }
    args.extend([url, dir.as_str()]);
    let cloned = exec_git_clone_with_retry(&args, &dir, host, cancel).and_then(|()| {
        if sparse_paths.is_empty() {
            return Ok(());
        }
        let mut args = vec!["-C", dir.as_str(), "sparse-checkout", "set"];
        args.extend(sparse_paths.iter().map(String::as_str));
        exec_git_command(&args, host, cancel)
    });
    match cloned {
        Ok(()) => Ok(dir),
        Err(error) => {
            remove_path(&dir)?;
            Err(error)
        }
    }
}

fn exec_git_clone_with_retry(
    args: &[&str],
    target_dir: &str,
    host: &MarketplaceHost,
    cancel: &CancelToken,
) -> Result<(), PluginError> {
    let mut attempt = 1;
    loop {
        let result = throw_if_aborted(cancel)
            .and_then(|()| {
                if attempt > 1 {
                    remove_path(target_dir)?;
                    make_directories(target_dir)?;
                }
                Ok(())
            })
            .and_then(|()| exec_git_command(args, host, cancel));
        match result {
            // Only an error of the network is tried again: one of the access, the path or the
            // repository would be the same the next time.
            Err(error)
                if attempt < GIT_CLONE_MAX_ATTEMPTS && is_retryable_git_clone_error(&error) =>
            {
                let delay = Duration::from_millis(GIT_CLONE_RETRY_DELAY_MS * attempt);
                host.clock
                    .sleep(delay, cancel)
                    .map_err(|_| PluginError::cancelled())?;
                attempt += 1;
            }
            result => return result,
        }
    }
}

fn exec_git_command(
    args: &[&str],
    host: &MarketplaceHost,
    cancel: &CancelToken,
) -> Result<(), PluginError> {
    throw_if_aborted(cancel)?;
    // The variable is for a git outside of `PATH`, and a test can prove with it that the archive
    // path needs no git.
    let configured = host.env.get("ZCODE_GIT_BINARY").map(|path| js_trim(path));
    let git_binary = configured.filter(|path| !path.is_empty()).unwrap_or("git");
    let mut spec = ChildSpec::new(git_binary)
        .args(args.iter().copied())
        .cwd(&host.cwd)
        .clear_env()
        .process_group(false)
        .max_output(GIT_COMMAND_MAX_OUTPUT_BYTES);
    for (name, value) in build_marketplace_git_env(&host.env) {
        spec = spec.env(name, value);
    }
    let failed = |stdout: String, stderr: String| {
        PluginError::of_kind(
            PluginErrorKind::CommandFailed {
                stdout,
                stderr: stderr.clone(),
            },
            format!("Command failed: {git_binary} {}\n{stderr}", args.join(" ")),
        )
    };
    match run_child(
        &spec,
        cancel,
        Some(GIT_COMMAND_TIMEOUT),
        host.clock.as_ref(),
    ) {
        Ok(_) | Err(RtError::Cancelled(_)) if cancel.is_cancelled() => Err(PluginError::of_kind(
            PluginErrorKind::Cancelled,
            "The operation was aborted",
        )),
        Ok(output) if output.success() && !output.truncated => Ok(()),
        Ok(output) => Err(failed(output.stdout_lossy(), output.stderr_lossy())),
        Err(RtError::Io(error)) => {
            let error = PluginError::system(&error, "spawn", git_binary);
            if !is_command_unavailable_error(&error) {
                return Err(error);
            }
            let source = args
                .iter()
                .find(|arg| {
                    arg.contains("://") || arg.starts_with("git@") || arg.starts_with("git+")
                })
                .or(args.last())
                .copied();
            Err(create_git_unavailable_error(
                source.unwrap_or("Git operation"),
                None,
            ))
        }
        Err(error) => Err(PluginError::new(error.to_string())),
    }
}

fn is_retryable_git_clone_error(error: &PluginError) -> bool {
    let mut output = error.message.to_lowercase();
    if let PluginErrorKind::CommandFailed { stdout, stderr } = &error.kind {
        output.push_str(&format!("\n{stdout}\n{stderr}").to_lowercase());
    }
    RETRYABLE_GIT_OUTPUT
        .iter()
        .any(|text| output.contains(text))
}

/// Exchanges a marketplace's directory for a copy of `source_dir`, or for an empty one, with the
/// catalog in it. The state file names the exchange when it counts: a failure in between leaves
/// the last generation readable, also for a catalog that came without a directory.
fn stage_marketplace_directory(
    source_dir: Option<&str>,
    storage_root: &str,
    marketplace: &str,
    manifest: &JsonRecord,
    cancel: &CancelToken,
) -> Result<AtomicDirectoryActivation, PluginError> {
    activate_directory_atomically(&ActivateDirectoryAtomicallyInput {
        authority_path: Some(&join(storage_root, KNOWN_MARKETPLACES_FILE)),
        prepare: Some(&|staged_path| {
            write_json_file(&join(staged_path, MARKETPLACE_FILE), manifest)
        }),
        cancel,
        source_path: source_dir,
        target_path: &dirname(&get_marketplace_manifest_path(storage_root, marketplace)),
    })
}

/// A change of the known marketplaces that can be taken back.
struct KnownMarketplaceActivation {
    previous: Option<KnownMarketplaceRecord>,
    record: KnownMarketplaceRecord,
    settled: bool,
    storage_root: String,
}

fn upsert_known_marketplace(
    storage_root: &str,
    record: &KnownMarketplaceRecord,
) -> Result<KnownMarketplaceActivation, PluginError> {
    let mut known = load_known_marketplaces_sync(storage_root)?;
    let mut previous = None;
    match known.iter_mut().find(|item| item.id() == record.id()) {
        Some(item) => {
            previous = Some(item.clone());
            let added_at = item.0.get("addedAt").filter(|at| !at.is_null()).cloned();
            item.0.shift_remove("cacheTransactionId");
            item.0.shift_remove("lastRefreshFailure");
            item.0.extend(record.0.clone());
            if let Some(added_at) = added_at {
                item.0.insert("addedAt".into(), added_at);
            }
        }
        None => known.push(record.clone()),
    }
    write_known_marketplaces(storage_root, &known)?;
    Ok(KnownMarketplaceActivation {
        previous,
        record: record.clone(),
        settled: false,
        storage_root: storage_root.to_string(),
    })
}

impl KnownMarketplaceActivation {
    fn finalize(&mut self) {
        self.settled = true;
    }

    fn rollback(&mut self) -> Result<(), PluginError> {
        if self.settled {
            return Ok(());
        }
        let mut current = load_known_marketplaces_sync(&self.storage_root)?;
        let index = current
            .iter()
            .position(|item| item.id() == self.record.id())
            .filter(|index| {
                ["lastUpdated", "cacheTransactionId"]
                    .iter()
                    .all(|key| current[*index].0.get(*key) == self.record.0.get(*key))
            })
            .ok_or_else(|| {
                PluginError::new(format!(
                    "Cannot roll back marketplace authority after concurrent update: {}",
                    self.record.id()
                ))
            })?;
        match &self.previous {
            Some(previous) => current[index] = previous.clone(),
            None => {
                current.remove(index);
            }
        }
        write_known_marketplaces(&self.storage_root, &current)?;
        self.settled = true;
        Ok(())
    }
}

fn persist_marketplace_refresh_failure(
    storage_root: &str,
    marketplace: &str,
    failure: Value,
) -> Result<(), PluginError> {
    let mut known = load_known_marketplaces_sync(storage_root)?;
    let Some(record) = known.iter_mut().find(|record| record.id() == marketplace) else {
        return Ok(());
    };
    record.0.insert("lastRefreshFailure".into(), failure);
    write_known_marketplaces(storage_root, &known)
}

fn known_marketplaces_file(marketplaces: &[KnownMarketplaceRecord]) -> Value {
    json!({ "version": 1, "marketplaces": marketplaces })
}

fn write_known_marketplaces(
    storage_root: &str,
    marketplaces: &[KnownMarketplaceRecord],
) -> Result<(), PluginError> {
    write_json_file(
        &join(storage_root, KNOWN_MARKETPLACES_FILE),
        &known_marketplaces_file(marketplaces),
    )
}

/// The write of the default list: directly, without an exchange.
fn write_known_marketplaces_sync(
    storage_root: &str,
    marketplaces: &[KnownMarketplaceRecord],
) -> Result<(), PluginError> {
    let path = join(storage_root, KNOWN_MARKETPLACES_FILE);
    make_directories(&dirname(&path))?;
    let text = json_file_text(&known_marketplaces_file(marketplaces))?;
    std::fs::write(&path, text).map_err(|error| PluginError::system(&error, "open", &path))
}

fn default_marketplace_source_from_string(source: &str) -> MarketplaceSource {
    let trimmed = js_trim(source);
    if js_test("^[^/]+/[^/]+(?:[#@].+)?$", trimmed) && !trimmed.contains(':') {
        let (repo, reference) = split_github_shorthand(trimmed);
        return source_with_ref("github", "repo", repo, reference);
    }
    source_with_ref("url", "url", trimmed, None)
}

fn normalize_installed_plugins_state(value: Option<&Value>) -> InstalledPluginsState {
    let plugins = match record_of(value).and_then(|file| file.get("plugins")) {
        Some(Value::Object(plugins)) => js_entries(plugins)
            .into_iter()
            .flat_map(|(id, entry)| normalize_installed_plugin_record_from_map(id, entry))
            .collect(),
        Some(Value::Array(plugins)) => plugins
            .iter()
            .filter_map(InstalledPluginRecord::read)
            .collect(),
        _ => Vec::new(),
    };
    InstalledPluginsState {
        version: 1,
        plugins,
    }
}

/// The records of one plugin in the form of version 2: an object or a list per id.
fn normalize_installed_plugin_record_from_map(
    plugin_id: &str,
    entry: &Value,
) -> Vec<InstalledPluginRecord> {
    let entries = entry
        .as_array()
        .map_or(std::slice::from_ref(entry), Vec::as_slice);
    let Ok((name, marketplace)) = parse_plugin_id(plugin_id) else {
        return Vec::new();
    };
    let read = |item: &JsonRecord| {
        let install_path = text_of(item, "installPath").filter(|path| !path.is_empty())?;
        let installed_at = text_of(item, "installedAt").map_or_else(
            || zc_json::date::to_iso(0),
            |installed_at| installed_at.to_string(),
        );
        let scope = match text_of(item, "scope") {
            Some("project" | "local") => InstallScope::Workspace,
            _ => InstallScope::User,
        };
        let mut record = JsonRecord::new();
        record.insert("id".into(), json!(plugin_id));
        record.insert("name".into(), json!(name));
        record.insert("marketplace".into(), json!(marketplace));
        let version = text_of(item, "version").unwrap_or(DEFAULT_VERSION);
        record.insert("version".into(), json!(version));
        record.insert("installPath".into(), json!(install_path));
        record.insert("installedAt".into(), json!(installed_at));
        if let Some(updated_at) = text_of(item, "lastUpdated") {
            record.insert("updatedAt".into(), json!(updated_at));
        }
        record.insert("scope".into(), json!(scope.as_str()));
        Some(InstalledPluginRecord(record))
    };
    entries
        .iter()
        .filter_map(Value::as_object)
        .filter_map(read)
        .collect()
}

fn parse_required_marketplace_manifest(
    value: &Value,
) -> Result<PluginMarketplaceManifest, PluginError> {
    parse_marketplace_manifest(value)
        .ok_or_else(|| PluginError::new("Marketplace manifest is invalid"))
}

fn parse_marketplace_manifest(value: &Value) -> Option<PluginMarketplaceManifest> {
    let value = value.as_object()?;
    let name = js_trim(text_of(value, "name").unwrap_or_default());
    if !is_valid_name(name) {
        return None;
    }
    let plugins = match value.get("plugins") {
        Some(Value::Array(plugins)) => plugins.clone(),
        Some(Value::Object(plugins)) => js_entries(plugins)
            .into_iter()
            .map(|(name, plugin)| {
                let mut entry = JsonRecord::new();
                entry.insert("name".into(), json!(name));
                entry.extend(plugin.as_object().cloned().unwrap_or_default());
                Value::Object(entry)
            })
            .collect(),
        _ => Vec::new(),
    };
    let mut manifest = value.clone();
    manifest.insert("name".into(), json!(name));
    manifest.insert("plugins".into(), Value::Array(plugins));
    Some(normalize_marketplace_manifest(&manifest))
}

/// Reads the members of a catalog. A value that has the form of a read catalog already (an object
/// `raw` beside a name and a list) is taken as it is.
fn normalize_marketplace_manifest(value: &JsonRecord) -> PluginMarketplaceManifest {
    let normalized = record_text(value, "name")
        && value.get("plugins").is_some_and(Value::is_array)
        && value.get("raw").is_some_and(Value::is_object);
    let owned = |record: &JsonRecord, key: &str| text_of(record, key).map(str::to_string);
    let items = value
        .get("plugins")
        .and_then(Value::as_array)
        .map(Vec::as_slice)
        .unwrap_or_default();
    if normalized {
        return PluginMarketplaceManifest {
            name: owned(value, "name").unwrap_or_default(),
            description: owned(value, "description"),
            plugins: items.iter().map(read_normalized_entry).collect(),
            allow_cross_marketplace_dependencies_on: texts_of(
                value.get("allowCrossMarketplaceDependenciesOn"),
            ),
            plugin_root: owned(value, "pluginRoot"),
            featured: texts_of(value.get("featured")),
            raw: record_of(value.get("raw")).cloned().unwrap_or_default(),
        };
    }
    let no_metadata = JsonRecord::new();
    let metadata = record_of(value.get("metadata")).unwrap_or(&no_metadata);
    let featured = texts_of(value.get("featured")).map(|names| {
        names
            .into_iter()
            .filter(|name| !js_trim(name).is_empty())
            .collect::<Vec<_>>()
    });
    PluginMarketplaceManifest {
        name: js_string_of(value.get("name")),
        description: owned(value, "description").or_else(|| owned(metadata, "description")),
        plugins: items
            .iter()
            .filter_map(Value::as_object)
            .filter_map(normalize_entry)
            .collect(),
        allow_cross_marketplace_dependencies_on: texts_of(
            value.get("allowCrossMarketplaceDependenciesOn"),
        ),
        plugin_root: owned(metadata, "pluginRoot"),
        featured: featured.filter(|names| !names.is_empty()),
        raw: value.clone(),
    }
}

fn entry_members(entry: &JsonRecord, name: &str) -> PluginMarketplaceEntry {
    let owned = |key: &str| text_of(entry, key).map(str::to_string);
    PluginMarketplaceEntry {
        name: name.to_string(),
        category: owned("category"),
        description: owned("description"),
        version: owned("version"),
        source: entry.get("source").cloned(),
        cache_path: owned("cachePath"),
        strict: entry.get("strict").and_then(Value::as_bool),
        tags: texts_of(entry.get("tags")),
        ..PluginMarketplaceEntry::default()
    }
}

fn normalize_entry(entry: &JsonRecord) -> Option<PluginMarketplaceEntry> {
    let name = js_trim(text_of(entry, "name").unwrap_or_default());
    if name.is_empty() {
        return None;
    }
    let dependencies = entry
        .get("dependencies")
        .and_then(Value::as_array)
        .map(|items| items.iter().filter_map(normalize_dependency_ref).collect());
    Some(PluginMarketplaceEntry {
        dependencies,
        listing: parse_entry_store_listing(entry),
        raw: entry.clone(),
        ..entry_members(entry, name)
    })
}

/// An entry of a catalog that is taken unchecked.
fn read_normalized_entry(value: &Value) -> PluginMarketplaceEntry {
    let Some(entry) = value.as_object() else {
        return PluginMarketplaceEntry::default();
    };
    PluginMarketplaceEntry {
        dependencies: texts_of(entry.get("dependencies")),
        listing: entry
            .get("listing")
            .and_then(|listing| serde_json::from_value(listing.clone()).ok()),
        raw: record_of(entry.get("raw")).cloned().unwrap_or_default(),
        ..entry_members(entry, text_of(entry, "name").unwrap_or_default())
    }
}

/// How the store shows a catalog entry: every member is optional, and an entry without any of
/// them has no listing. An author is a text or an object; the localized members are maps.
pub fn parse_entry_store_listing(entry: &JsonRecord) -> Option<PluginStoreListing> {
    let read_string = |key: &str| {
        text_of(entry, key)
            .filter(|text| !js_trim(text).is_empty())
            .map(str::to_string)
    };
    let read_string_map = |key: &str| {
        let map: Vec<(String, String)> = js_entries(record_of(entry.get(key))?)
            .into_iter()
            .filter_map(|(locale, text)| Some((locale.clone(), text.as_str()?.to_string())))
            .collect();
        (!map.is_empty()).then(|| map.into_iter().collect())
    };
    let read_string_list_map = |key: &str| {
        let map: Vec<(String, Vec<String>)> = js_entries(record_of(entry.get(key))?)
            .into_iter()
            .filter_map(|(locale, list)| {
                let items = texts_of(Some(list)).filter(|items| !items.is_empty())?;
                Some((locale.clone(), items))
            })
            .collect();
        (!map.is_empty()).then(|| map.into_iter().collect())
    };
    let author = entry
        .get("author")
        .and_then(normalize_author_value)
        .unwrap_or_default();
    let example_prompts: Vec<String> = texts_of(entry.get("examplePrompts"))
        .unwrap_or_default()
        .into_iter()
        .filter(|prompt| !js_trim(prompt).is_empty())
        .collect();
    let listing = PluginStoreListing {
        display_name: read_string("displayName"),
        display_name_i18n: read_string_map("displayName_i18n"),
        description_i18n: read_string_map("description_i18n"),
        icon: read_string("icon"),
        category: read_string("category"),
        publisher_type: match text_of(entry, "publisherType") {
            Some("official") => Some(PluginPublisherType::Official),
            Some("community") => Some(PluginPublisherType::Community),
            _ => None,
        },
        author: author.name,
        author_url: author.url,
        homepage: read_string("homepage"),
        privacy_policy: read_string("privacyPolicy"),
        terms_of_service: read_string("termsOfService"),
        hero_image: read_string("heroImage"),
        example_prompts: (!example_prompts.is_empty()).then_some(example_prompts),
        example_prompts_i18n: read_string_list_map("examplePrompts_i18n"),
        // Only the boolean counts: a text "true" or a 1 is a mistake of the catalog and must not
        // put a hint of a paid plan on a free plugin.
        requires_paid_plan: (entry.get("requiresPaidPlan") == Some(&Value::Bool(true)))
            .then_some(true),
    };
    (listing != PluginStoreListing::default()).then_some(listing)
}

/// An author in either form, one rule for `plugin.json` and catalog entries.
pub fn normalize_author_value(value: &Value) -> Option<PluginAuthor> {
    let part = |text: Option<&str>| {
        let text = js_trim(text?);
        (!text.is_empty()).then(|| text.to_string())
    };
    let author = match value {
        Value::String(name) => PluginAuthor {
            name: part(Some(name)),
            url: None,
        },
        Value::Object(record) => PluginAuthor {
            name: part(text_of(record, "name")),
            url: part(text_of(record, "url")),
        },
        _ => return None,
    };
    (author != PluginAuthor::default()).then_some(author)
}

/// `name`, `name@marketplace` or `{ name, marketplace? }`; a version range `@^...` at the end of a
/// text is dropped.
fn normalize_dependency_ref(value: &Value) -> Option<String> {
    if let Some(text) = value.as_str() {
        let end = text
            .rfind('@')
            .filter(|at| text[at + 1..].starts_with('^'))
            .unwrap_or(text.len());
        return Some(text[..end].to_string());
    }
    let record = value.as_object()?;
    let part = |key: &str| js_trim(text_of(record, key).unwrap_or_default());
    match (part("name"), part("marketplace")) {
        ("", _) => None,
        (name, "") => Some(name.to_string()),
        (name, marketplace) => Some(format!("{name}@{marketplace}")),
    }
}

fn find_marketplace_manifest_path(root_path: &str, explicit_path: Option<&str>) -> Option<String> {
    explicit_path
        .filter(|path| !path.is_empty())
        .into_iter()
        .chain([CLAUDE_MARKETPLACE_FILE, MARKETPLACE_FILE])
        .filter_map(|candidate| resolve_inside(root_path, candidate))
        .find(|path| file_exists(path))
}

fn find_plugin_manifest_path(root_path: &str) -> Option<String> {
    PLUGIN_MANIFEST_PATHS
        .iter()
        .map(|candidate| join(root_path, candidate))
        .find(|path| file_exists(path))
}

/// The version of the cache directory and of the record: the one in the plugin's manifest, which
/// the loader shows too, else the entry's. A manifest that cannot be read does not stop the
/// installation; the checks report it.
fn resolve_installed_plugin_version(root_path: &str, entry: &PluginMarketplaceEntry) -> String {
    find_plugin_manifest_path(root_path)
        .and_then(|path| read_json(&path).ok())
        .and_then(|manifest| {
            text_of(manifest.as_object()?, "version")
                .filter(|version| !js_trim(version).is_empty())
                .map(str::to_string)
        })
        .or_else(|| entry.version.clone())
        .unwrap_or_else(|| DEFAULT_VERSION.to_string())
}

struct ReadPluginManifest {
    manifest: PluginManifest,
    /// The file; none for a manifest made from the entry.
    manifest_path: Option<String>,
}

fn read_plugin_manifest_from_root(
    root_path: &str,
    entry: &PluginMarketplaceEntry,
) -> Result<Option<ReadPluginManifest>, PluginError> {
    let Some(manifest_path) = find_plugin_manifest_path(root_path) else {
        return Ok((entry.strict == Some(false)).then(|| ReadPluginManifest {
            manifest: entry_manifest(entry),
            manifest_path: None,
        }));
    };
    let parsed = read_json(&manifest_path)?;
    let record = parsed
        .as_object()
        .ok_or_else(|| PluginError::new("Plugin manifest must be a JSON object"))?;
    let name = js_trim(text_of(record, "name").unwrap_or_default());
    if !is_valid_name(name) {
        return Err(PluginError::new(format!("Invalid plugin name: {name}")));
    }
    let version = text_of(record, "version").unwrap_or(DEFAULT_VERSION);
    Ok(Some(ReadPluginManifest {
        manifest: plugin_manifest_from_record(record, name.to_string(), Some(version.to_string())),
        manifest_path: Some(manifest_path),
    }))
}

fn entry_manifest(entry: &PluginMarketplaceEntry) -> PluginManifest {
    let version = entry.version.as_deref().unwrap_or(DEFAULT_VERSION);
    plugin_manifest_from_record(
        &create_manifest_from_marketplace_entry(entry),
        entry.name.clone(),
        Some(version.to_string()),
    )
}

/// Checks a plugin's directory against its entry: the manifest, its name, the components this
/// program does not run, the options without a value and the servers.
fn validate_plugin_root(
    entry: &PluginMarketplaceEntry,
    marketplace: &str,
    root_path: &str,
    storage_root: &str,
    host: &MarketplaceHost,
) -> Vec<PluginValidationDiagnostic> {
    let plugin_id = format!("{}@{marketplace}", entry.name);
    let failed = |code, message| {
        error_diagnostic(code, message, Some(root_path.to_string()), Some(&plugin_id))
    };
    let read = match read_plugin_manifest_from_root(root_path, entry) {
        Ok(Some(read)) => read,
        Ok(None) => {
            return vec![failed(
                PluginDiagnosticCode::PluginManifestNotFound,
                format!("Plugin manifest not found: {plugin_id}"),
            )];
        }
        Err(error) => {
            return vec![failed(
                PluginDiagnosticCode::PluginManifestInvalid,
                error.message,
            )];
        }
    };
    let manifest_path = read.manifest_path.unwrap_or_else(|| root_path.to_string());
    let mut diagnostics = Vec::new();
    if read.manifest.name != entry.name {
        diagnostics.push(error_diagnostic(
            PluginDiagnosticCode::PluginManifestInvalid,
            name_mismatch(&read.manifest, entry),
            Some(manifest_path.clone()),
            Some(&plugin_id),
        ));
    }
    push_manifest_compatibility_diagnostics(
        &mut diagnostics,
        &read.manifest,
        &manifest_path,
        &plugin_id,
    );
    let loaded = LoadedPlugin {
        id: plugin_id,
        manifest: read.manifest,
        manifest_path,
        marketplace: marketplace.to_string(),
        root_path: root_path.to_string(),
        source: PluginSource::Cache,
    };
    push_mcp_validation_diagnostics(&mut diagnostics, &loaded, storage_root, host);
    diagnostics
}

fn push_manifest_compatibility_diagnostics(
    diagnostics: &mut Vec<PluginValidationDiagnostic>,
    manifest: &PluginManifest,
    manifest_path: &str,
    plugin_id: &str,
) {
    for (key, value) in [
        ("channels", &manifest.channels),
        ("lspServers", &manifest.lsp_servers),
        ("outputStyles", &manifest.output_styles),
        ("settings", &manifest.settings),
    ] {
        if value.is_some() {
            diagnostics.push(warning_diagnostic(
                PluginDiagnosticCode::PluginUnsupportedComponent,
                format!("Plugin component is diagnostic-only in this ZCode runtime: {key}"),
                Some(manifest_path),
                plugin_id,
            ));
        }
    }
    let options = manifest
        .user_config
        .iter()
        .flat_map(|options| options.iter());
    for (key, option) in options {
        if option.required == Some(true) && option.default.is_none() {
            diagnostics.push(warning_diagnostic(
                PluginDiagnosticCode::PluginVariableMissing,
                format!("Required plugin userConfig has no default and must be configured: {key}"),
                Some(manifest_path),
                plugin_id,
            ));
        }
    }
    if manifest
        .mcp_servers
        .as_ref()
        .is_some_and(contains_mcp_bundle_source)
    {
        diagnostics.push(warning_diagnostic(
            PluginDiagnosticCode::PluginMarketplaceSourceUnsupported,
            "MCPB/DXT plugin bundles are recognized but not supported in this runtime".to_string(),
            Some(manifest_path),
            plugin_id,
        ));
    }
}

fn push_mcp_validation_diagnostics(
    diagnostics: &mut Vec<PluginValidationDiagnostic>,
    loaded: &LoadedPlugin,
    storage_root: &str,
    host: &MarketplaceHost,
) {
    let definitions = load_plugin_mcp_server_definitions(loaded, diagnostics);
    resolve_plugin_mcp_servers(
        &ResolvePluginMcpServersInput {
            data_path: &get_plugin_data_dir(storage_root, &loaded.id),
            definitions: Some(&definitions),
            env: &PluginEnv::new(),
            loaded,
            options: &PluginOptionValues::default(),
            working_directory: &host.cwd,
        },
        diagnostics,
    );
}

fn contains_mcp_bundle_source(value: &Value) -> bool {
    match value {
        Value::String(path) => path.ends_with(".mcpb") || path.ends_with(".dxt"),
        Value::Array(items) => items.iter().any(contains_mcp_bundle_source),
        _ => false,
    }
}

/// Checks how an entry declares its source. (The original can add the diagnostics of
/// [`push_entry_compatibility_diagnostics`] here; its one caller asks for them later.)
fn validate_marketplace_entry_shape(
    entry: &PluginMarketplaceEntry,
    marketplace: &str,
) -> Vec<PluginValidationDiagnostic> {
    let plugin_id = format!("{}@{marketplace}", entry.name);
    let failed = |code, message| error_diagnostic(code, message, None, Some(&plugin_id));
    let mut diagnostics = Vec::new();
    if entry.source.is_none() {
        diagnostics.push(failed(
            PluginDiagnosticCode::PluginMarketplaceInvalid,
            format!("Plugin has no install source: {plugin_id}"),
        ));
    }
    let Some(source) = record_of(entry.source.as_ref()) else {
        return diagnostics;
    };
    let kind = text_of(source, "source").unwrap_or_default();
    if matches!(kind, "npm" | "pip") {
        diagnostics.push(warning_diagnostic(
            PluginDiagnosticCode::PluginMarketplaceSourceUnsupported,
            format!("Plugin source is recognized but not supported in V1 install: {kind}"),
            None,
            &plugin_id,
        ));
    }
    if kind == "url" {
        let source_type = text_of(source, "type").unwrap_or_default();
        if !matches!(source_type, "" | "git" | "zip") {
            diagnostics.push(failed(
                PluginDiagnosticCode::PluginMarketplaceSourceUnsupported,
                format!("Plugin URL source type is not supported: {source_type}"),
            ));
        }
        if let Err(error) = check_url_source(source, source_type) {
            diagnostics.push(failed(
                PluginDiagnosticCode::PluginMarketplaceInvalid,
                error.message,
            ));
        }
    }
    diagnostics
}

fn check_url_source(source: &JsonRecord, source_type: &str) -> Result<(), PluginError> {
    read_required_plugin_source_string(source, "url", "URL")?;
    if source_type == "zip" {
        let sha256 = read_required_zip_plugin_source_sha256(source)?.to_lowercase();
        if !is_sha256(&sha256) {
            return Err(PluginError::new(
                "Plugin zip source sha256 must be a 64 character hex string",
            ));
        }
        read_plugin_source_headers(source)?;
        read_optional_zip_plugin_source_path(source)?;
        read_optional_zip_plugin_source_strip_root(source)?;
    }
    Ok(())
}

fn push_entry_compatibility_diagnostics(
    diagnostics: &mut Vec<PluginValidationDiagnostic>,
    entry: &PluginMarketplaceEntry,
    marketplace: &str,
) {
    let plugin_id = format!("{}@{marketplace}", entry.name);
    push_manifest_compatibility_diagnostics(
        diagnostics,
        &entry_manifest(entry),
        &plugin_id,
        &plugin_id,
    );
}

/// The note on a plugin whose source is on the network. A marketplace may list many of them, and
/// fetching each would hold up the settings page: they are checked when one is installed or
/// checked by itself.
fn get_marketplace_source_validation_deferral(
    entry: &PluginMarketplaceEntry,
    marketplace: &str,
) -> Option<PluginValidationDiagnostic> {
    let source = record_of(entry.source.as_ref())?;
    let kind = text_of(source, "source").unwrap_or_default();
    let source_type = text_of(source, "type").unwrap_or_default();
    if !matches!(kind, "github" | "git" | "url" | "git-subdir")
        || (kind == "url" && !matches!(source_type, "" | "git" | "zip"))
    {
        return None;
    }
    let label = text_of(source, "repo")
        .or_else(|| text_of(source, "url"))
        .unwrap_or(kind);
    Some(warning_diagnostic(
        PluginDiagnosticCode::PluginValidationDeferred,
        format!(
            "Remote plugin source validation is deferred until install or single-plugin validate: \
             {label}"
        ),
        None,
        &format!("{}@{marketplace}", entry.name),
    ))
}

fn push_dependency_diagnostics(
    diagnostics: &mut Vec<PluginValidationDiagnostic>,
    manifest: Option<&PluginMarketplaceManifest>,
    marketplace: &str,
    name: &str,
    load: LoadManifest<'_>,
) {
    let allowed = allowed_marketplaces(manifest);
    if let Err(error) = resolve_dependency_closure(name, marketplace, &allowed, load) {
        let plugin_id = format!("{name}@{marketplace}");
        diagnostics.push(to_validation_diagnostic(&error, Some(&plugin_id)));
    }
}

fn to_validation_diagnostic(
    error: &PluginError,
    plugin_id: Option<&str>,
) -> PluginValidationDiagnostic {
    let message = error.message.as_str();
    let code = if matches!(
        error.kind,
        PluginErrorKind::UnsupportedMarketplaceSource | PluginErrorKind::UnsupportedPluginSource
    ) {
        PluginDiagnosticCode::PluginMarketplaceSourceUnsupported
    } else if let Some(code) = get_plugin_source_diagnostic_code(error) {
        code
    } else if message.contains("Cross-marketplace dependency") {
        PluginDiagnosticCode::PluginDependencyCrossMarketplace
    } else if message.contains("dependency cycle") {
        PluginDiagnosticCode::PluginDependencyCycle
    } else if message.contains("Dependency not found")
        || message.contains("Marketplace not found for dependency")
    {
        PluginDiagnosticCode::PluginDependencyMissing
    } else {
        PluginDiagnosticCode::PluginMarketplaceInvalid
    };
    error_diagnostic(
        code,
        message.to_string(),
        None,
        plugin_id.filter(|id| !id.is_empty()),
    )
}

/// `JSON.parse`.
fn parse_json(text: &str) -> Result<Value, PluginError> {
    js_json_parse(text).map_err(PluginError::new)
}

fn read_json(path: &str) -> Result<Value, PluginError> {
    parse_json(&read_text(path)?)
}

/// The content of a stored file; `None` when it is missing or no JSON.
fn read_json_file_sync(path: &str) -> Result<Option<Value>, PluginError> {
    Ok(read_json(&recover_atomic_target_sync(path)?).ok())
}

fn json_file_text(value: &impl Serialize) -> Result<String, PluginError> {
    let value = serde_json::to_value(value).map_err(|error| PluginError::new(error.to_string()))?;
    let value = match value {
        Value::Object(record) => Value::Object(js_ordered(record)),
        other => other,
    };
    Ok(format!("{}\n", to_string_pretty(&value, 2)))
}

fn write_json_file(path: &str, value: &impl Serialize) -> Result<(), PluginError> {
    write_file_atomically(path, json_file_text(value)?.as_bytes())
}

fn get_plugin_cache_dir(
    storage_root: &str,
    marketplace: &str,
    name: &str,
    version: &str,
) -> String {
    [marketplace, name, version]
        .iter()
        .fold(join(storage_root, "cache"), |path, part| {
            join(&path, &sanitize_plugin_id(part))
        })
}

/// The directory of a plugin's own data, the one the loader gives the plugin.
pub fn get_plugin_data_dir(storage_root: &str, plugin_id: &str) -> String {
    join(&join(storage_root, "data"), &sanitize_plugin_id(plugin_id))
}

/// The name and the marketplace of `<name>@<marketplace>`.
fn parse_plugin_id(plugin_id: &str) -> Result<(&str, &str), PluginError> {
    plugin_id
        .rsplit_once('@')
        .filter(|(name, marketplace)| !name.is_empty() && !marketplace.is_empty())
        .ok_or_else(|| {
            PluginError::new(format!(
                "Plugin id must use <name>@<marketplace>: {plugin_id}"
            ))
        })
}

fn qualify_dependency(dependency: &str, marketplace: &str) -> String {
    if dependency.contains('@') {
        return dependency.to_string();
    }
    format!("{dependency}@{marketplace}")
}

/// The absolute path of an input that is written as one.
fn resolve_path_input(input: &str, host: &MarketplaceHost) -> Option<String> {
    if let Some(rest) = input.strip_prefix('~') {
        let home = host.env.get("HOME").map(String::as_str).unwrap_or_default();
        return Some(join(home, rest));
    }
    let bytes = input.as_bytes();
    let drive = bytes.len() > 2
        && bytes[0].is_ascii_alphabetic()
        && bytes[1] == b':'
        && matches!(bytes[2], b'/' | b'\\');
    let path = ["./", "../", "/"]
        .iter()
        .any(|prefix| input.starts_with(prefix));
    (path || drive).then(|| resolve_path(&host.cwd, input))
}

fn split_ref(input: &str) -> (&str, Option<&str>) {
    match input.rsplit_once('#') {
        Some((url, reference)) => (url, Some(reference)),
        None => (input, None),
    }
}

/// `owner/repo#ref` or `owner/repo@ref`, at the last of the two characters.
fn split_github_shorthand(input: &str) -> (&str, Option<&str>) {
    match input.rfind(['#', '@']).filter(|index| *index > 0) {
        Some(index) => (&input[..index], Some(&input[index + 1..])),
        None => (input, None),
    }
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use zc_rt::RtResult;

    use super::*;
    use crate::plugins::helpers::probe::{RecordedClient, SourcesCase, scratch, with_nodes_texts};

    const ICON_BASE: &str = "https://icons.test/assets/";

    /// Every wait 100 times shorter, as in the probe.
    struct FastClock(SystemClock);

    impl Clock for FastClock {
        fn now_ms(&self) -> u64 {
            self.0.now_ms()
        }

        fn wall_ms(&self) -> i64 {
            self.0.wall_ms()
        }

        fn sleep(&self, duration: Duration, cancel: &CancelToken) -> RtResult<()> {
            self.0.sleep(duration / 100, cancel)
        }

        fn schedule(&self, after: Duration, task: Box<dyn FnOnce() + Send>) -> Scheduled {
            self.0.schedule(after / 100, task)
        }
    }

    fn host(root: &Path, client: Option<Arc<dyn HttpClientPort>>) -> MarketplaceHost {
        let path = |name: &str| root.join(name).display().to_string();
        let search = std::env::var("PATH").expect("a search path");
        let env = [
            ("HOME", path("home")),
            ("TMPDIR", path("temporary")),
            ("PATH", search),
        ];
        MarketplaceHost {
            env: env.map(|(name, value)| (name.to_string(), value)).into(),
            cwd: path("cwd"),
            client,
            clock: Arc::new(FastClock(SystemClock::new())),
            icon_base: Some(ICON_BASE.to_string()),
        }
    }

    fn lines(record: &str) -> impl Iterator<Item = Value> {
        record
            .lines()
            .map(|line| serde_json::from_str(line).expect("a JSON row"))
    }

    fn mask(text: &str, masks: &[(&str, &str)]) -> String {
        masks
            .iter()
            .fold(text.to_string(), |text, (pattern, name)| {
                let regex = JsRegex::new(pattern, "g").expect("a valid mask");
                let found: Vec<_> = regex.find_iter(&text).map(|found| found.range()).collect();
                let mut text = text;
                for range in found.into_iter().rev() {
                    text.replace_range(range, name);
                }
                text
            })
    }

    const NOW: (&str, &str) = (r"20(?:2[6-9]|3\d)-\d\d-\d\dT\d\d:\d\d:\d\d\.\d{3}Z", "NOW");

    /// The value with the masks of the probes.
    fn masked(value: &Value, root: &Path) -> Value {
        let text = serde_json::to_string(value).expect("a JSON text");
        let text = text.replace(&root.display().to_string(), "SCRATCH");
        let text = mask(
            &text,
            &[
                NOW,
                (
                    "[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}",
                    "UUID",
                ),
                ("polybius-plugin-zip-[A-Za-z0-9]+", "TEMP-plugin-zip"),
                ("polybius-plugin-src-[A-Za-z0-9]+", "TEMP-plugin-src"),
                (
                    "polybius-marketplace-src-[A-Za-z0-9]+",
                    "TEMP-marketplace-src",
                ),
                // This program's name in the header, the original's in the record.
                ("polybius-plugin-installer", "ZCode-Plugin-Installer"),
                (r"\.stage-[A-Za-z0-9_-]+", ".stage-RANDOM"),
            ],
        );
        serde_json::from_str(&text).expect("a JSON value")
    }

    fn to_json(value: impl Serialize) -> Value {
        serde_json::to_value(value).expect("a JSON value")
    }

    /// `undefined` is an absent member of a recorded row.
    fn optional(value: Option<impl Serialize>) -> Option<Value> {
        value.map(to_json)
    }

    /// Group A: marketplace_readers_probe.out.
    #[test]
    fn the_readers_read_what_the_original_reads() {
        let root = scratch("marketplace-readers");
        for file in [
            "cwd/market.json",
            "cwd/market.txt",
            "cwd/dir/marketplace.json",
            "home/market.json",
            "home/dir/x",
            "cwd/a/b/x",
        ] {
            let path = root.join(file);
            std::fs::create_dir_all(path.parent().expect("a parent")).expect("a directory");
            std::fs::write(path, "{}").expect("a file");
        }
        let host = host(&root, None);
        let record = include_str!("../../../../lanes/t23/marketplace_readers_probe.out");
        let mut count = 0;
        for row in lines(record) {
            let text = serde_json::to_string(&row["args"]).expect("a JSON text");
            let text = text.replace("SCRATCH", &root.display().to_string());
            let args: Value = serde_json::from_str(&text).expect("the arguments");
            let argument = |index: usize| args[index].as_str().expect("a text");
            let first = &args[0];
            let result: Result<Option<Value>, PluginError> = match row["fn"].as_str() {
                Some("parseMarketplaceSourceInput") => {
                    parse_marketplace_source_input(argument(0), &host)
                        .map(|value| optional(Some(value)))
                }
                Some("parsePluginIconSources") => {
                    let icons = parse_plugin_icon_sources(first, Some(ICON_BASE));
                    let text = serde_json::to_string(&icons).expect("a JSON text");
                    let text = text.replace(ICON_BASE, "ICONBASE/");
                    assert!(parse_plugin_icon_sources(first, None).is_empty());
                    Ok(serde_json::from_str(&text.replace("ICONBASE//", "ICONBASE/")).ok())
                }
                Some("applyClaudePluginIcons") => {
                    let icons: Vec<(String, String)> =
                        serde_json::from_value(args[1].clone()).expect("the icons");
                    let manifest = first.as_object().expect("a manifest");
                    let changed = apply_claude_plugin_icons(manifest, &icons);
                    assert_eq!(json!(changed.is_none()), row["same"], "{row}");
                    Ok(optional(Some(changed.unwrap_or_else(|| manifest.clone()))))
                }
                Some("parseEntryStoreListing") => Ok(optional(parse_entry_store_listing(
                    first.as_object().expect("an entry"),
                ))),
                Some("normalizeAuthorValue") => Ok(optional(normalize_author_value(first))),
                Some("readPluginSourceIdentityPin") => {
                    Ok(optional(read_plugin_source_identity_pin(Some(first))))
                }
                Some("readPluginSourceSha") => Ok(optional(read_plugin_source_sha(Some(first)))),
                Some("getMarketplaceManifestPath") => Ok(optional(Some(
                    get_marketplace_manifest_path(argument(0), argument(1)),
                ))),
                Some("getPluginDataDir") => Ok(optional(Some(get_plugin_data_dir(
                    argument(0),
                    argument(1),
                )))),
                Some("resolveInstalledPluginRoot") => {
                    let record = serde_json::from_value(args[1].clone()).expect("a record");
                    resolve_installed_plugin_root(argument(0), &record)
                        .map(|value| optional(Some(value)))
                }
                Some("buildMarketplaceGitEnv") => {
                    let env = serde_json::from_value(first.clone()).expect("an environment");
                    Ok(optional(Some(build_marketplace_git_env(&env))))
                }
                other => panic!("an unknown function {other:?}"),
            };
            let (value, error) = match result {
                Ok(value) => (value, None),
                Err(error) => (None, Some(json!(error.message))),
            };
            let masked = |value: Option<Value>| value.map(|value| masked(&value, &root));
            assert_eq!(masked(value).as_ref(), row.get("value"), "{row}");
            assert_eq!(masked(error).as_ref(), row.get("error"), "{row}");
            count += 1;
        }
        assert_eq!(count, 174);
    }

    fn put(path: &Path, text: &Value) {
        std::fs::create_dir_all(path.parent().expect("a parent")).expect("a directory");
        match text.as_str() {
            Some(text) => std::fs::write(path, text).expect("a file"),
            None => remove_path(&path.display().to_string()).expect("a missing file"),
        }
    }

    fn file_text(path: &Path) -> Value {
        std::fs::read_to_string(path).map_or(Value::Null, Value::String)
    }

    /// Group B: marketplace_state_probe.out.
    #[test]
    fn the_stored_state_is_read_and_written_as_by_the_original() {
        let root = scratch("marketplace-state");
        let storage = root.display().to_string();
        let host = host(&root, None);
        let (known, installed) = (
            root.join(KNOWN_MARKETPLACES_FILE),
            root.join(INSTALLED_PLUGINS_FILE),
        );
        let mut count = 0;
        for row in lines(include_str!(
            "../../../../lanes/t23/marketplace_state_probe.out"
        )) {
            let check = |actual: Value, key: &str| {
                assert_eq!(masked(&actual, &root), row[key], "{key} of {row}");
            };
            match row["kind"].as_str().expect("a kind") {
                "known" => {
                    put(&known, &row["text"]);
                    let loaded = load_known_marketplaces_sync(&storage).expect("the records");
                    check(to_json(loaded), "loaded");
                    let ensured = ensure_default_plugin_marketplaces(&storage, &host);
                    check(to_json(ensured.expect("the records")), "ensured");
                    check(file_text(&known), "file");
                }
                "remove" => {
                    put(&known, &row["text"]);
                    let name = row["remove"].as_str().expect("an id");
                    remove_marketplace(name, &storage).expect("a removal");
                    check(file_text(&known), "file");
                }
                "installed" => {
                    put(&installed, &row["text"]);
                    let loaded = load_installed_plugins_sync(&storage).expect("the state");
                    check(to_json(&loaded), "loaded");
                    save_installed_plugins(&storage, &loaded).expect("a stored state");
                    check(file_text(&installed), "file");
                }
                "manifest" => {
                    let path = get_marketplace_manifest_path(&storage, "mk");
                    put(Path::new(&path), &row["text"]);
                    let loaded =
                        load_marketplace_manifest_sync(&storage, "mk").expect("a readable file");
                    if row["name"] == "raw member" {
                        // Taken unchecked: both entries count, and the catalog is its `raw`.
                        let loaded = loaded.expect("a catalog");
                        assert_eq!(loaded.plugins.len(), 2);
                        assert_eq!(loaded.plugins[0].name, " kept as is ");
                        assert_eq!(json!(loaded.raw), row["loaded"]["raw"]);
                    } else {
                        check(to_json(loaded), "loaded");
                    }
                }
                "uninstall" => {
                    let home = root.join(format!("uninstall-{count}"));
                    for file in ["cache/m/p/1.0.0/x", "data/p@m/y", "data/q@m/y"] {
                        put(&home.join(file), &json!("x"));
                    }
                    let install_path = home.join("cache/m/p/1.0.0").display().to_string();
                    let record = |id: &str, path: &str| {
                        json!({ "id": id, "name": "p", "marketplace": "m", "version": "1.0.0",
                            "installPath": path, "installedAt": "2020-01-01T00:00:00.000Z",
                            "scope": "user", "note": "kept" })
                    };
                    let plugins = [record("p@m", &install_path), record("q@m", "/i")];
                    let text = json!({ "version": 1, "plugins": plugins }).to_string();
                    put(&home.join(INSTALLED_PLUGINS_FILE), &json!(text));
                    let option = |key: &str| row["options"][key] == json!(true);
                    let removed = uninstall_marketplace_plugin(
                        row["options"]["pluginId"].as_str().unwrap_or("p@m"),
                        &home.display().to_string(),
                        UninstallMarketplacePluginOptions {
                            remove_cache: option("removeCache"),
                            keep_data: option("keepData"),
                        },
                    );
                    let place = format!("uninstall-{count}");
                    let named = |value: Value| {
                        let text = value.to_string().replace(&place, "uninstall");
                        serde_json::from_str::<Value>(&text).expect("a JSON value")
                    };
                    check(named(to_json(removed.expect("a result"))), "result");
                    check(named(file_text(&home.join(INSTALLED_PLUGINS_FILE))), "file");
                    let tree = SourcesCase::dump_directory(&home);
                    let mut tree: Vec<String> = tree
                        .as_object()
                        .expect("a tree")
                        .iter()
                        .map(|(path, text)| match text {
                            Value::Null => format!("{path}/"),
                            _ => path.clone(),
                        })
                        .collect();
                    tree.sort();
                    let mut expected: Vec<String> =
                        serde_json::from_value(row["tree"].clone()).expect("a tree");
                    expected.sort();
                    assert_eq!(tree, expected, "{row}");
                }
                other => panic!("an unknown kind {other}"),
            }
            count += 1;
        }
        assert_eq!(count, 45);
    }

    /// One case of marketplace_steps_probe.out.
    struct StepsCase {
        client: Arc<RecordedClient>,
        host: MarketplaceHost,
        name: String,
        root: PathBuf,
    }

    impl StepsCase {
        fn new(row: &Value, scratch: &Path) -> StepsCase {
            let (kind, name) = (&row["kind"], &row["name"]);
            let name = format!("{kind}-{name}").replace('"', "").replace(' ', "-");
            let root = scratch.join(&name);
            for (path, text) in row["before"].as_object().expect("a tree") {
                let path = root.join(path);
                if text.is_null() {
                    std::fs::create_dir_all(&path).expect("a directory");
                    continue;
                }
                let text = text.as_str().expect("a text");
                let text = text.replace("SCRATCH", &root.display().to_string());
                if path.ends_with("git") {
                    // A child writes the program: a file that this process has open for writing
                    // while another test starts a child cannot be run.
                    let spec =
                        ChildSpec::shell(format!("cat > '{0}' && chmod +x '{0}'", path.display()))
                            .stdin_bytes(text);
                    let clock = SystemClock::new();
                    let written = run_child(&spec, &CancelToken::new(), None, &clock);
                    assert!(written.expect("a shell").success());
                    continue;
                }
                put(&path, &json!(text));
            }
            let client = Arc::new(RecordedClient::new(&row["answers"]));
            let mut host = host(&root, Some(client.clone()));
            let git = if kind == "git" { "git" } else { "no-git" };
            host.env.insert(
                "ZCODE_GIT_BINARY".into(),
                root.join(git).display().to_string(),
            );
            host.cwd = root.display().to_string();
            StepsCase {
                client,
                host,
                name,
                root,
            }
        }

        fn run(&self, step: &Value) -> Result<Value, PluginError> {
            let storage = self.root.join("storage").display().to_string();
            let text = |key: &str| step[key].as_str();
            let required = |key: &str| text(key).unwrap_or_else(|| panic!("no {key}: {step}"));
            let source = || step["source"].as_object().expect("a source").clone();
            let host = &self.host;
            let cancel = CancelToken::new();
            if step["abort"] == json!(true) {
                cancel.cancel(CancelReason::User);
            }
            Ok(match required("op") {
                "add" => to_json(add_marketplace(
                    &AddMarketplaceInput {
                        expected_id: text("expectedId"),
                        source: &source(),
                        storage_root: &storage,
                        trusted_id: text("trustedId"),
                    },
                    host,
                    &cancel,
                )?),
                "update" => to_json(update_marketplace(
                    text("marketplace"),
                    &storage,
                    host,
                    &cancel,
                )?),
                "remove" => to_json(remove_marketplace(required("marketplace"), &storage)?),
                "ensure" => to_json(ensure_marketplace_manifest_available(
                    required("marketplace"),
                    &storage,
                    host,
                    &cancel,
                )?),
                "install" => {
                    let allowed = texts_of(step.get("allow"));
                    to_json(install_marketplace_plugin(
                        &InstallMarketplacePluginInput {
                            marketplace: required("marketplace"),
                            name: required("name"),
                            storage_root: &storage,
                            scope: match text("scope") {
                                Some("workspace") => InstallScope::Workspace,
                                _ => InstallScope::User,
                            },
                            allow_cross_marketplaces: allowed.as_deref(),
                        },
                        host,
                        &cancel,
                    )?)
                }
                "uninstall" => to_json(uninstall_marketplace_plugin(
                    required("pluginId"),
                    &storage,
                    UninstallMarketplacePluginOptions {
                        remove_cache: step["removeCache"] == json!(true),
                        keep_data: step["keepData"] == json!(true),
                    },
                )?),
                "validate" => to_json(validate_marketplace_plugin(
                    required("marketplace"),
                    required("name"),
                    &storage,
                    host,
                )?),
                "describe" => to_json(describe_marketplace_plugin(
                    required("marketplace"),
                    required("name"),
                    &storage,
                    host,
                    None,
                )?),
                "validateSource" => to_json(validate_marketplace_source(
                    &ValidateMarketplaceSourceInput {
                        expected_id: text("expectedId"),
                        plugin_name: text("pluginName"),
                        source: &source(),
                        storage_root: &storage,
                    },
                    host,
                    &cancel,
                )),
                "validateLocal" => to_json(validate_local_plugin_path(
                    required("path"),
                    &storage,
                    host,
                    &cancel,
                )),
                "enrich" => to_json(enrich_cached_claude_marketplace_icons(
                    &storage, host, None,
                )?),
                other => panic!("an unknown operation {other}"),
            })
        }

        /// The requests of a step. The icon list and the catalog are fetched by two threads: the
        /// original sends the first one first. A failed catalog does not wait for the icons, so
        /// the last request may still be on its way.
        fn requests(&self, expected: usize) -> Value {
            let clock = SystemClock::new();
            for _ in 0..500 {
                if self.client.request_count() >= expected {
                    break;
                }
                let slept = clock.sleep(Duration::from_millis(10), &CancelToken::new());
                slept.expect("an uncancelled sleep");
            }
            let mut requests = self.client.take_requests();
            requests.sort_by_key(|request| {
                !request["url"]
                    .as_str()
                    .is_some_and(|url| url.starts_with(ICON_BASE))
            });
            Value::Array(requests)
        }
    }

    /// Groups C, D and E: every step of the record with its result, the files it changed and its
    /// requests.
    fn steps_equal_the_original(kind: &str, cases: usize, steps: usize) {
        let scratch = scratch(&format!("marketplace-steps-{kind}"));
        let record = include_str!("../../../../lanes/t23/marketplace_steps_probe.out");
        let record = with_nodes_texts("lanes/t23/marketplace_steps_probe.out", record);
        let (mut case_count, mut step_count) = (0, 0);
        for row in lines(&record).filter(|row| row["kind"] == kind) {
            let case = StepsCase::new(&row, &scratch);
            let mut before = SourcesCase::dump_directory(&case.root);
            for step in row["steps"].as_array().expect("steps") {
                let text = step[0].to_string();
                let text = text.replace("SCRATCH", &case.root.display().to_string());
                let input = serde_json::from_str(&text).expect("a step");
                let result = match case.run(&input) {
                    Ok(value) => json!({ "value": value }),
                    Err(error) => json!({ "error": error.message }),
                };
                let place = format!("{} {}", case.name, step[0]);
                assert_eq!(masked(&result, &case.root), step[1], "result of {place}");
                let after = SourcesCase::dump_directory(&case.root);
                let (old, new) = (
                    before.as_object().expect("a tree"),
                    after.as_object().expect("a tree"),
                );
                let gone = old.keys().filter(|path| !new.contains_key(*path));
                let mut changes: JsonRecord =
                    gone.map(|path| (path.clone(), json!(false))).collect();
                let changed = new
                    .iter()
                    .filter(|(path, text)| old.get(*path) != Some(*text));
                changes.extend(changed.map(|(path, text)| (path.clone(), text.clone())));
                let changes = masked(&Value::Object(changes), &case.root);
                assert_eq!(changes, step[2], "changes of {place}");
                let expected = step[3].as_array().expect("requests").len();
                let requests = masked(&case.requests(expected), &case.root);
                assert_eq!(requests, step[3], "requests of {place}");
                before = after;
                step_count += 1;
            }
            case_count += 1;
        }
        assert_eq!((case_count, step_count), (cases, steps));
    }

    #[test]
    fn local_marketplaces_go_through_their_life_as_in_the_original() {
        steps_equal_the_original("local", 12, 151);
    }

    #[test]
    fn remote_marketplaces_and_archives_are_fetched_as_by_the_original() {
        steps_equal_the_original("remote", 12, 60);
    }

    #[test]
    fn git_is_called_as_by_the_original() {
        steps_equal_the_original("git", 3, 21);
    }

    /// Without the address nothing is requested and no stored icon counts.
    #[test]
    fn without_an_icon_address_no_icon_is_fetched() {
        let root = scratch("marketplace-no-icons");
        let client = Arc::new(RecordedClient::new(&json!({})));
        let mut host = host(&root, Some(client.clone()));
        host.icon_base = None;
        let list = json!([{ "name": "p", "icon": "plugins/p.png" }]).to_string();
        put(&root.join(PLUGIN_ICON_SOURCES_FILE), &json!(list));
        let storage = root.display().to_string();
        let icons = load_claude_plugin_icon_sources(&storage, &host, &CancelToken::new());
        assert!(icons.is_empty());
        assert_eq!(client.request_count(), 0);
        assert_eq!(MarketplaceHost::of_process().icon_base, None);
    }

    /// The leaks of all cases come in one failure; the texts themselves are never shown.
    #[test]
    fn no_refusal_of_a_catalog_names_a_password_or_a_query() {
        let root = scratch("marketplace-refusals");
        let url = "https://invented-user:invented-password@h.test/m.json?key=invented-query";
        let mut leaks = Vec::new();
        for (case, answer, named) in [
            (
                "a redirect without a location",
                json!({ "status": 302 }),
                "missing Location header: https://h.test/m.json?...",
            ),
            (
                "too many redirects",
                json!({ "status": 302, "headers": { "location": url } }),
                "exceeded redirect limit: https://h.test/m.json?...",
            ),
        ] {
            let client = Arc::new(RecordedClient::new(&json!({ url: answer })));
            let host = host(&root, Some(client));
            let error = request_marketplace_json(&host, url, None, &CancelToken::new(), 1000)
                .expect_err("refused");
            if !error.message.contains(named) {
                leaks.push(format!("{case}: the text does not name the cut address"));
            }
            for (word, what) in [
                ("invented-user", "the user name"),
                ("invented-password", "the password"),
                ("invented-query", "the content of the query"),
            ] {
                if error.message.contains(word) {
                    leaks.push(format!("{case}: the text holds {what}"));
                }
            }
        }
        assert!(leaks.is_empty(), "{leaks:#?}");
    }

    /// The caller's lock is taken for the write of a missing catalog and for nothing else.
    #[test]
    fn a_write_lock_is_taken_only_for_a_write() {
        let root = scratch("marketplace-lock");
        let host = host(&root, None);
        let storage = root.join("storage").display().to_string();
        let catalog = json!({ "name": "m", "plugins": [{ "name": "p", "source": "./p" }] });
        put(
            &root.join("m/marketplace.json"),
            &json!(catalog.to_string()),
        );
        put(
            &root.join("m/p/.claude-plugin/plugin.json"),
            &json!(r#"{"name":"p"}"#),
        );
        let source = source_with_ref("directory", "path", &format!("{}/m", root.display()), None);
        let known = json!({ "marketplaces": [
            { "id": "m", "name": "m", "pluginCount": 0, "source": source },
            { "id": "claude-plugins-official", "name": "c", "pluginCount": 0, "source": {} },
        ] });
        put(
            &root.join("storage/known_marketplaces.json"),
            &json!(known.to_string()),
        );
        let taken = std::cell::Cell::new(0);
        let lock = |write: &mut dyn FnMut() -> Result<(), PluginError>| {
            taken.set(taken.get() + 1);
            write()
        };
        for expected in [1, 1] {
            let described = describe_marketplace_plugin("m", "p", &storage, &host, Some(&lock));
            let described = described.expect("a description");
            assert_eq!(described.diagnostics, []);
            assert_eq!(taken.get(), expected);
        }
    }
}
