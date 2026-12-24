//! Port of `apps/zcode-cli/packages/contracts/src/plugins/index.ts`: plugin contracts (manifest,
//! metadata, diagnostics, store listing, reference catalog) and the plugin discovery port.
//!
//! Differences from the TypeScript:
//! - Records of typed values keyed by an id or a name (`enabledPlugins`, `options`,
//!   `extraKnownMarketplaces`, `userConfig`, `mcpServers`, `pluginListingsById`, i18n maps) are
//!   `interfaces::shared::JsRecord`s: they are written to configuration files and shown, so
//!   they keep the JavaScript key order (lanes/q3/API.md, decision C2).
//!   `PluginLoadOutcome.hooks` (`Partial<Record<HookEventName, ...>>`) is lane o4's
//!   `HookEventMatchers`.
//! - `string | number | boolean` values are [`PluginOptionValue`]; `PluginUiSurfaceTitle` is an
//!   untagged enum; unknown manifest members are JSON values.
//! - `PluginOperationOptions.signal` is the `cancel` parameter; the options keep `context`.

use std::collections::BTreeSet;

use serde::{Deserialize, Serialize};
use serde_json::{Number, Value};
use zc_rt::CancelToken;

use crate::interfaces::shared::JsRecord;

use crate::commands::index::CustomCommandRoot;
use crate::hooks::index::{HookEventMatchers, HookEventName, HookShell};
use crate::interfaces::mcp_port::McpServerConfig;
use crate::interfaces::session_port::PortError;
use crate::skills::index::SkillRoot;
use crate::tracing::tracer::{ExecutionContext, TraceContext};

pub const ZCODE_OFFICIAL_PLUGIN_MARKETPLACE: &str = "zcode-plugins-official";
pub const CLAUDE_OFFICIAL_PLUGIN_MARKETPLACE: &str = "claude-plugins-official";
pub const ZCODE_INLINE_PLUGIN_MARKETPLACE: &str = "inline";
pub const ZCODE_PLUGIN_HOST_COMMAND: &str = "__zcode-plugin-host";
/// Hidden subcommand: the sandbox child process entry of dynamic workflows
/// (`__zcode-dwf-child <entry path>`; the last argv is the entry file the harness wrote, the
/// payload does not go through the command line).
///
/// The same family and mechanism as [`ZCODE_PLUGIN_HOST_COMMAND`]: a SEA single-file binary
/// does not interpret Node CLI flags, so the harness's default spawn
/// `node --max-old-space-size=... <entry>` would hand the flags to the strict parseArgs under
/// SEA and always fail. Under SEA the binary re-executes itself and `run.ts` dispatches
/// **before** parseArgs. The constant lives in contracts and not in dynamic-workflow-runtime:
/// the latter deliberately does not depend on contracts (the app-free proof); bootstrap passes
/// it to the harness as argsPrefix after detecting SEA.
pub const ZCODE_DWF_CHILD_COMMAND: &str = "__zcode-dwf-child";

/// `isOfficialMarketplaceId(id)`.
pub fn is_official_marketplace_id(id: &str) -> bool {
    id == ZCODE_OFFICIAL_PLUGIN_MARKETPLACE || id == CLAUDE_OFFICIAL_PLUGIN_MARKETPLACE
}

/// Declares a string enum: one serde rename per variant.
macro_rules! string_enum {
    ($(#[$meta:meta])* $name:ident { $($variant:ident = $text:literal,)+ }) => {
        $(#[$meta])*
        #[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
        pub enum $name {
            $(
                #[doc = concat!("`\"", $text, "\"`")]
                #[serde(rename = $text)]
                $variant,
            )+
        }
    };
}

string_enum!(
    /// Where a plugin comes from.
    PluginSource {
        Official = "official",
        Inline = "inline",
        Cache = "cache",
    }
);

string_enum!(
    /// How serious a plugin diagnostic is.
    PluginDiagnosticSeverity {
        Warning = "warning",
        Error = "error",
    }
);

string_enum!(
    /// What a plugin diagnostic is about.
    PluginDiagnosticCode {
        PluginRootNotFound = "plugin_root_not_found",
        PluginManifestNotFound = "plugin_manifest_not_found",
        PluginManifestInvalid = "plugin_manifest_invalid",
        PluginComponentPathInvalid = "plugin_component_path_invalid",
        PluginUnsupportedComponent = "plugin_unsupported_component",
        PluginSkillRootEmpty = "plugin_skill_root_empty",
        PluginMcpReadFailed = "plugin_mcp_read_failed",
        PluginMcpInvalid = "plugin_mcp_invalid",
        PluginMcpServerDisabled = "plugin_mcp_server_disabled",
        PluginHookReadFailed = "plugin_hook_read_failed",
        PluginHookInvalid = "plugin_hook_invalid",
        PluginHookUnsupportedEvent = "plugin_hook_unsupported_event",
        PluginDependencyInvalid = "plugin_dependency_invalid",
        PluginDependencyMissing = "plugin_dependency_missing",
        PluginDependencyCycle = "plugin_dependency_cycle",
        PluginDependencyCrossMarketplace = "plugin_dependency_cross_marketplace",
        PluginMarketplaceInvalid = "plugin_marketplace_invalid",
        PluginMarketplaceDeclarationReserved = "plugin_marketplace_declaration_reserved",
        PluginGitUnavailable = "plugin_git_unavailable",
        PluginArchiveFetchFailed = "plugin_archive_fetch_failed",
        PluginMarketplaceSourceUnsupported = "plugin_marketplace_source_unsupported",
        PluginValidationDeferred = "plugin_validation_deferred",
        PluginVariableMissing = "plugin_variable_missing",
        PluginDuplicateId = "plugin_duplicate_id",
        PluginNotFound = "plugin_not_found",
        PluginAmbiguousName = "plugin_ambiguous_name",
    }
);

/// `string | number | boolean`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum PluginOptionValue {
    String(String),
    Number(Number),
    Boolean(bool),
}

string_enum!(
    /// The kind of value a user config option takes.
    PluginUserConfigOptionType {
        String = "string",
        Number = "number",
        Boolean = "boolean",
        Directory = "directory",
        File = "file",
    }
);

/// One option a plugin asks the user to configure.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct PluginUserConfigOption {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub default: Option<PluginOptionValue>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub required: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sensitive: Option<bool>,
    #[serde(rename = "type", default, skip_serializing_if = "Option::is_none")]
    pub type_: Option<PluginUserConfigOptionType>,
}

/// `Record<string, PluginOptionValue>`.
pub type PluginOptionValues = JsRecord<PluginOptionValue>;

/// Where a marketplace is fetched from, discriminated by `source`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "source", rename_all_fields = "camelCase")]
pub enum PluginMarketplaceSourceConfig {
    #[serde(rename = "url")]
    Url {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        headers: Option<JsRecord<String>>,
        url: String,
    },
    #[serde(rename = "github")]
    Github {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        path: Option<String>,
        #[serde(rename = "ref", default, skip_serializing_if = "Option::is_none")]
        ref_: Option<String>,
        repo: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        sparse_paths: Option<Vec<String>>,
    },
    #[serde(rename = "git")]
    Git {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        path: Option<String>,
        #[serde(rename = "ref", default, skip_serializing_if = "Option::is_none")]
        ref_: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        sparse_paths: Option<Vec<String>>,
        url: String,
    },
    #[serde(rename = "npm")]
    Npm { package: String },
    #[serde(rename = "file")]
    File { path: String },
    #[serde(rename = "directory")]
    Directory { path: String },
}

/// A marketplace the user added.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PluginMarketplaceConfig {
    pub source: PluginMarketplaceSourceConfig,
}

string_enum!(
    /// `"command" | "process"`.
    PluginHookDetailType {
        Command = "command",
        Process = "process",
    }
);

/// One hook a plugin declares, as the details UI shows it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PluginHookDetail {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub args: Option<Vec<String>>,
    #[serde(rename = "async", default, skip_serializing_if = "Option::is_none")]
    pub async_: Option<bool>,
    pub command: String,
    pub event: HookEventName,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub matcher: Option<String>,
    pub runnable: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub shell: Option<HookShell>,
    pub source_path: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub status_message: Option<String>,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        with = "crate::events::session_events::js_number_opt"
    )]
    pub timeout: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub timeout_ms: Option<i64>,
    #[serde(rename = "type")]
    pub type_: PluginHookDetailType,
}

string_enum!(
    /// The component groups of the details UI, in display order: agent / command / skill /
    /// hook / mcp.
    PluginComponentKind {
        Agent = "agent",
        Command = "command",
        Skill = "skill",
        Hook = "hook",
        Mcp = "mcp",
    }
);

/// One component of a plugin.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PluginComponentItem {
    pub name: String,
    /// The description from the component's frontmatter or manifest; absent when missing,
    /// never invented.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
}

/// The components of one kind.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PluginComponentGroup {
    pub kind: PluginComponentKind,
    pub items: Vec<PluginComponentItem>,
}

string_enum!(
    /// Who maintains a plugin in the official marketplace.
    PluginPublisherType {
        Official = "official",
        Community = "community",
    }
);

/// Store listing: the presentation metadata a marketplace catalog entry carries, describing
/// "how to show it in the store", without affecting what the plugin does. Every field is
/// optional; when one is missing the UI follows its degradation matrix (letter avatar, hidden
/// section, omitted info line).
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PluginStoreListing {
    /// The card and details name; falls back to the plugin's name slug.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub display_name: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub display_name_i18n: Option<JsRecord<String>>,
    /// The localized versions of the catalog entry description (the description itself has its
    /// own field).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description_i18n: Option<JsRecord<String>>,
    /// The icon image: an https URL or the local resource path of a built-in plugin.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub icon: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub category: Option<String>,
    /// Maintenance ownership within the official marketplace; plays no part in execution
    /// permissions or install-source decisions.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub publisher_type: Option<PluginPublisherType>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub author: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub author_url: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub homepage: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub privacy_policy: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub terms_of_service: Option<String>,
    /// The hero banner of the details page.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hero_image: Option<String>,
    /// Example prompt chips of the details page; a click starts a new session prefilled.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub example_prompts: Option<Vec<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub example_prompts_i18n: Option<JsRecord<Vec<String>>>,
    /// Works best with a paid plan: the catalog entry declares `requiresPaidPlan: true`, and the
    /// store card and the details title show a hint icon. It states a usage condition, not that
    /// the plugin is a paid product, so it plays no part in install gating or billing; the name
    /// does not bind to a specific plan product, so renaming a plan does not outdate it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub requires_paid_plan: Option<bool>,
}

/// `plugin.json`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PluginManifest {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub agents: Option<Value>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub author: Option<Value>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub channels: Option<Value>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub commands: Option<Value>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dependencies: Option<Value>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub homepage: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hooks: Option<Value>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub keywords: Option<Value>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub license: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub lsp_servers: Option<Value>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mcp_servers: Option<Value>,
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub output_styles: Option<Value>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub repository: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub settings: Option<Value>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub skills: Option<Value>,
    /// Plugin UI: the `ui.surfaces[]` panel entry declarations, parsed by the adapters.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ui: Option<Value>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub user_config: Option<JsRecord<PluginUserConfigOption>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub version: Option<String>,
}

string_enum!(
    /// The panel lifecycle: the first version only accepts the session level; `draft` waits
    /// until it is needed.
    PluginUiSurfaceAvailability {
        Session = "session",
    }
);

/// A title: a single string or a map keyed by locale (`{ "zh-CN": "...", "en-US": "..." }`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum PluginUiSurfaceTitle {
    Text(String),
    Localized(JsRecord<String>),
}

/// One panel a plugin declares.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PluginUiSurfaceDefinition {
    pub id: String,
    pub title: PluginUiSurfaceTitle,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub icon: Option<String>,
    /// The run-time namespaced MCP server name (`plugin:${name}:${server}`); the UI calls
    /// mcp/uiReadResource with it directly.
    pub server: String,
    /// The raw server key declared in the manifest, for diagnostics and display only.
    pub declared_server: String,
    /// Must start with `ui://`.
    pub resource_uri: String,
    pub availability: PluginUiSurfaceAvailability,
}

/// The plugin settings.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PluginConfig {
    pub dirs: Vec<String>,
    pub enabled: bool,
    pub enabled_plugins: JsRecord<bool>,
    pub extra_known_marketplaces: JsRecord<PluginMarketplaceConfig>,
    pub options: JsRecord<PluginOptionValues>,
    pub suppressed_builtins: Vec<String>,
}

/// What the loader knows about one plugin.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PluginMetadata {
    /// The author name from the manifest (plugin.json), normalized to a string; the details
    /// page falls back to it when the store listing has none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub author: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub author_url: Option<String>,
    pub command_root_count: i64,
    /// The authoritative component list (names plus optional descriptions), enumerated by the
    /// loader from the plugin root while parsing, regardless of the enabled state. The details
    /// UI shows it directly and need not join Skills/Commands/Agents itself.
    pub components: Vec<PluginComponentGroup>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub configured_options: Option<PluginOptionValues>,
    pub data_path: String,
    pub declared_mcp_server_names: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    pub enabled: bool,
    /// The manifest (plugin.json) homepage; the details page falls back to it when the store
    /// listing has none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub homepage: Option<String>,
    pub id: String,
    pub manifest_path: String,
    pub marketplace: String,
    pub mcp_server_names: Vec<String>,
    pub name: String,
    pub hook_details: Vec<PluginHookDetail>,
    pub root_path: String,
    pub skill_count: i64,
    pub skill_root_count: i64,
    pub source: PluginSource,
    /// The parsed (validated) `ui.surfaces[]` of the manifest; absent when none is declared or
    /// all are invalid.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ui_surfaces: Option<Vec<PluginUiSurfaceDefinition>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub user_config: Option<JsRecord<PluginUserConfigOption>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub version: Option<String>,
}

/// A problem found while loading plugins.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PluginDiagnostic {
    pub code: PluginDiagnosticCode,
    pub message: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub path: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub plugin_id: Option<String>,
    pub severity: PluginDiagnosticSeverity,
}

// ============================================================
// The identity catalog contract of plugin references in a conversation (the @ Plugin
// capability hint). Semantics: the catalog is frozen when the Session (App) is created and
// only carries identities and declared capabilities; the capabilities actually injected are
// intersected with the live inventory on every turn.
// ============================================================

/// One plugin of the reference catalog.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PluginReferenceCatalogEntry {
    /// The stable plugin ID `${manifest.name}@${marketplace}`, the only identity of a canonical
    /// plugin:// link.
    pub plugin_id: String,
    /// The manifest name (the namespace base of Skill/MCP/Subagent run-time names), for display
    /// and provenance matching only, not authoritative.
    pub name: String,
    pub marketplace: String,
    /// The enabled state when the catalog was frozen; disabled entries stay for the
    /// `disabled_in_session` diagnostic and cannot be referenced.
    pub enabled: bool,
    /// The stable IDs of other enabled plugins sharing this entry's manifest.name. Non-empty is
    /// a V1 fail-closed conflict: the picker disables it and the runtime skips it as ambiguous;
    /// no last-write-wins and no guessing by display name.
    pub conflicting_plugin_ids: Vec<String>,
    /// The declared Skill qualified names (`${name}:${skill}`); from the component enumeration,
    /// decoupled from live discovery.
    pub skill_qualified_names: Vec<String>,
    /// The declared namespaced MCP server names (`plugin:${name}:${server}`).
    pub mcp_server_names: Vec<String>,
    /// The declared canonical Subagent names (`${name}:${agent}`); from the component
    /// enumeration.
    pub subagent_names: Vec<String>,
    /// The plugin root, only for the runtime to trace live Skills/Subagents back to it
    /// (rootPath prefix test). Must never enter a provider reminder or a protocol projection:
    /// paths are not part of the identifiers-only contract.
    pub root_path: String,
    /// Panel entry declarations (A5); the host looks up panel definitions in the catalog the
    /// session froze.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ui_surfaces: Option<Vec<PluginUiSurfaceDefinition>>,
}

/// The reference catalog.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct PluginReferenceCatalog {
    pub plugins: Vec<PluginReferenceCatalogEntry>,
}

/// What a discovery loaded.
#[derive(Debug, Clone)]
pub struct PluginLoadOutcome {
    pub command_roots: Vec<CustomCommandRoot>,
    pub diagnostics: Vec<PluginDiagnostic>,
    /// Hook event -> matchers.
    pub hooks: HookEventMatchers,
    /// Server name -> configuration.
    pub mcp_servers: JsRecord<McpServerConfig>,
    /// Store listings keyed by full plugin ID, for CLI/TUI display; not used for run-time
    /// identity decisions.
    pub plugin_listings_by_id: Option<JsRecord<PluginStoreListing>>,
    pub plugins: Vec<PluginMetadata>,
    pub skill_roots: Vec<SkillRoot>,
}

/// What [`PluginPort::discover_plugins`] loads.
#[derive(Debug, Clone, PartialEq)]
pub struct PluginDiscoverRequest {
    pub config: PluginConfig,
    /// Name -> value (`undefined` values are `None`).
    pub env: Option<JsRecord<Option<String>>>,
    // Bootstrap can pass the official plugin ids that are "safe to be on by default", so the
    // user can use them without `zcode plugins enable` first (for example the content-only
    // skill-creator). Empty by default; existing plugins (including heavy ones such as
    // ios-simulator / android-emulator) behave as before.
    pub official_plugins_enabled_by_default: Option<BTreeSet<String>>,
    pub official_plugin_roots: Option<Vec<String>>,
    pub storage_root: String,
    pub trace: Option<TraceContext>,
    pub working_directory: String,
}

/// The `options` of [`PluginPort::discover_plugins`].
#[derive(Clone, Default)]
pub struct PluginOperationOptions {
    pub context: Option<ExecutionContext>,
}

/// The plugin discovery boundary.
pub trait PluginPort: Send + Sync {
    fn discover_plugins(
        &self,
        request: &PluginDiscoverRequest,
        options: &PluginOperationOptions,
        cancel: &CancelToken,
    ) -> Result<PluginLoadOutcome, PortError>;
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn official_marketplaces_are_the_two_known_ids() {
        assert!(is_official_marketplace_id("zcode-plugins-official"));
        assert!(is_official_marketplace_id("claude-plugins-official"));
        assert!(!is_official_marketplace_id("inline"));
    }

    #[test]
    fn marketplace_sources_and_surfaces_cross_json() {
        let cases = [
            json!({ "source": "github", "repo": "a/b", "ref": "main", "sparsePaths": ["x"] }),
            json!({ "source": "npm", "package": "p" }),
        ];
        for value in cases {
            let source: PluginMarketplaceSourceConfig =
                serde_json::from_value(value.clone()).expect("reads");
            assert_eq!(serde_json::to_value(&source).expect("writes"), value);
        }
        let surface = json!({
            "id": "board",
            "title": { "en-US": "Board" },
            "server": "plugin:p:s",
            "declaredServer": "s",
            "resourceUri": "ui://board",
            "availability": "session"
        });
        let parsed: PluginUiSurfaceDefinition =
            serde_json::from_value(surface.clone()).expect("reads");
        assert!(matches!(parsed.title, PluginUiSurfaceTitle::Localized(_)));
        assert_eq!(serde_json::to_value(&parsed).expect("writes"), surface);
        let option: PluginUserConfigOption =
            serde_json::from_value(json!({ "default": 3, "type": "number" })).expect("reads");
        assert_eq!(option.default, Some(PluginOptionValue::Number(3.into())));
    }

    #[test]
    fn hook_details_keep_a_timeout_in_fractions_of_a_second() {
        for (timeout, text) in [(1.5, "\"timeout\":1.5"), (30.0, "\"timeout\":30")] {
            let detail = PluginHookDetail {
                args: None,
                async_: None,
                command: "x".to_string(),
                event: HookEventName::Stop,
                matcher: None,
                runnable: true,
                shell: None,
                source_path: "plugin.json".to_string(),
                status_message: None,
                timeout: Some(timeout),
                timeout_ms: None,
                type_: PluginHookDetailType::Command,
            };
            let written = serde_json::to_string(&detail).expect("writes");
            assert!(written.contains(&format!("{text},")), "{written}");
            let read: PluginHookDetail = serde_json::from_str(&written).expect("reads");
            assert_eq!(read, detail);
        }
    }
}
