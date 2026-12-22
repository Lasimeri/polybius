//! Port of `apps/zcode-cli/packages/contracts/src/config/index.ts`: the config port, scoped
//! configuration with change notification.
//!
//! Differences from the TypeScript:
//! - `ConfigKey` (an `as const` object plus the union of its values) is an enum carrying the
//!   dotted key strings; `ConfigScope` likewise, with `ConfigScopePriority` as
//!   [`ConfigScope::priority`] plus [`CONFIG_SCOPE_PRIORITY`].
//! - `ConfigValue<K>`, a conditional type mapping each key to its value type, is the JSON value
//!   of the key (the shapes are listed on [`ConfigValue`]); the generic `get`/`set`/`subscribe`
//!   of the port take and return it.
//! - `Partial<RuntimeConfig[...]>` of the patch is one struct per section with every field
//!   optional; records keyed by a name or a path are `interfaces::shared::JsRecord`s, which keep
//!   the JavaScript key order of the configuration they are read from and written to
//!   (lanes/q3/API.md, decision C2).
//! - `DefaultRuntimeConfig` is [`default_runtime_config`]; `Unsubscribe` is a boxed `FnOnce`.

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use crate::hooks::index::{HookEventMatchers, HooksRuntimeConfig, HooksRuntimeConfigPatch};
use crate::interfaces::mcp_port::McpServerConfig;
use crate::interfaces::session_port::CollaborationMode;
use crate::interfaces::shared::JsRecord;
use crate::plugins::index::{PluginConfig, PluginMarketplaceConfig, PluginOptionValues};

// ============================================================
// Config Key Types
// ============================================================

/// Declares an enum of dotted config keys with `as_str()` and `ALL`.
macro_rules! key_enum {
    ($(#[$meta:meta])* $name:ident { $($(#[$vmeta:meta])* $variant:ident = $text:literal,)+ }) => {
        $(#[$meta])*
        #[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
        pub enum $name {
            $(
                $(#[$vmeta])*
                #[doc = concat!("`\"", $text, "\"`")]
                #[serde(rename = $text)]
                $variant,
            )+
        }

        impl $name {
            /// Every value, in declaration order.
            pub const ALL: &'static [$name] = &[$($name::$variant),+];

            /// The wire string.
            pub fn as_str(self) -> &'static str {
                match self {
                    $($name::$variant => $text,)+
                }
            }
        }
    };
}

key_enum!(
    /// The configuration keys.
    ConfigKey {
        ModelStreamIdleTimeout = "modelStream.idleTimeoutMs",
        // Permission
        PermissionMode = "permission.mode",
        PermissionAllowedTools = "permission.allowedTools",
        PermissionDisallowedTools = "permission.disallowedTools",
        PermissionAutoApproveHighRisk = "permission.autoApproveHighRisk",
        PermissionAllowMediumRiskInAuto = "permission.allowMediumRiskInAuto",
        // Storage
        StorageDir = "storage.dir",
        StorageSessionDbPath = "storage.sessionDbPath",
        // Network
        HttpProxy = "network.httpProxy",
        NoProxy = "network.noProxy",
        CaCertFile = "network.caCertFile",
        HttpTimeout = "network.timeout",
        // Features
        FeatureCompact = "features.compact",
        FeatureRewind = "features.rewind",
        FeatureSubagent = "features.subagent",
        FeatureMemory = "features.memory",
        FeatureSkill = "features.skill",
        FeatureMcp = "features.mcp",
        // Memory
        MemoryUse = "memory.use",
        // MCP
        McpServers = "mcp.servers",
        // Plugins
        PluginsEnabled = "plugins.enabled",
        PluginsDirs = "plugins.dirs",
        PluginsEnabledPlugins = "plugins.enabledPlugins",
        PluginsExtraKnownMarketplaces = "plugins.extraKnownMarketplaces",
        PluginsOptions = "plugins.options",
        PluginsSuppressedBuiltins = "plugins.suppressedBuiltins",
        // Skills
        SkillsEnabled = "skills.enabled",
        SkillsIncludeInstructions = "skills.includeInstructions",
        SkillsMetadataBudget = "skills.metadataBudget",
        SkillsRoots = "skills.roots",
        // Skill / command availability overrides (filtered by the absolute path of SKILL.md /
        // the command .md)
        SkillOverrides = "skill",
        CommandOverrides = "command",
        // Logging
        LogLevel = "logging.level",
        LogFormat = "logging.format",
        // Tool Concurrency
        ToolConcurrencyMax = "toolConcurrency.maxConcurrency",
        // Model anomaly guards
        ModelAnomalyGuard = "modelAnomalyGuard",
        // Hooks
        Hooks = "hooks",
        // UI
        UiLocale = "ui.locale",
        UiTheme = "ui.theme",
    }
);

// ============================================================
// Config Value Types
// ============================================================

/// The value of a configuration key (`ConfigValue<K>`), as JSON:
/// - `modelStream.idleTimeoutMs`, `network.timeout`, `skills.metadataBudget`,
///   `toolConcurrency.maxConcurrency`: a number;
/// - `permission.mode`: a `CollaborationMode`;
/// - `permission.allowedTools`, `permission.disallowedTools`, `skills.roots`, `plugins.dirs`,
///   `plugins.suppressedBuiltins`: a list of strings;
/// - the boolean switches (`permission.autoApproveHighRisk`, `permission.allowMediumRiskInAuto`,
///   `features.*`, `skills.enabled`, `skills.includeInstructions`, `memory.use`,
///   `plugins.enabled`): a boolean;
/// - `storage.dir`, `storage.sessionDbPath`, `network.httpProxy`, `network.noProxy`,
///   `network.caCertFile`: a string or absent;
/// - `skill`, `command`: name -> [`SkillCommandOverride`];
/// - `mcp.servers`: name -> `McpServerConfig`; `plugins.enabledPlugins`: id -> boolean;
///   `plugins.extraKnownMarketplaces`: name -> marketplace; `plugins.options`: id -> values;
/// - `logging.level`: [`LogLevelSetting`]; `logging.format`: [`LogFormat`];
/// - `modelAnomalyGuard`: [`ModelAnomalyGuardConfig`]; `hooks`: `HooksRuntimeConfig`;
/// - `ui.locale`: [`UiLocale`]; `ui.theme`: [`UiThemePreference`].
pub type ConfigValue = Value;

// ============================================================
// Config Scope
// ============================================================

key_enum!(
    /// Where a configuration value comes from, lowest priority first.
    ConfigScope {
        System = "system",
        User = "user",
        Project = "project",
        Session = "session",
        Env = "env",
        Cli = "cli",
    }
);

impl ConfigScope {
    /// `ConfigScopePriority[scope]`: a higher number wins.
    pub fn priority(self) -> i64 {
        match self {
            ConfigScope::System => 0,
            ConfigScope::User => 10,
            ConfigScope::Project => 20,
            ConfigScope::Session => 30,
            ConfigScope::Env => 40,
            ConfigScope::Cli => 50,
        }
    }
}

/// `ConfigScopePriority`: each scope with its priority.
pub const CONFIG_SCOPE_PRIORITY: [(ConfigScope, i64); 6] = [
    (ConfigScope::System, 0),
    (ConfigScope::User, 10),
    (ConfigScope::Project, 20),
    (ConfigScope::Session, 30),
    (ConfigScope::Env, 40),
    (ConfigScope::Cli, 50),
];

// ============================================================
// Config Source
// ============================================================

/// One source of a key's value.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ConfigSource {
    pub scope: ConfigScope,
    pub key: ConfigKey,
    pub value: Value,
    /// For file-based configs, the file path.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub path: Option<String>,
}

// ============================================================
// Skill / Command availability overrides
// ============================================================

/// Overrides whether one skill or command (by absolute path) is available. Entries that are not
/// listed are available by default; only an explicit `enable: false` filters them out at
/// discovery.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct SkillCommandOverride {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub enable: Option<bool>,
}

// ============================================================
// Runtime Config
// ============================================================

/// `"debug" | "info" | "warn" | "error"`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum LogLevelSetting {
    /// `"debug"`
    #[serde(rename = "debug")]
    Debug,
    /// `"info"`
    #[serde(rename = "info")]
    Info,
    /// `"warn"`
    #[serde(rename = "warn")]
    Warn,
    /// `"error"`
    #[serde(rename = "error")]
    Error,
}

/// `"text" | "json"`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum LogFormat {
    /// `"text"`
    #[serde(rename = "text")]
    Text,
    /// `"json"`
    #[serde(rename = "json")]
    Json,
}

/// `RuntimeConfig["permission"]`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PermissionRuntimeConfig {
    pub mode: CollaborationMode,
    pub allowed_tools: Vec<String>,
    pub disallowed_tools: Vec<String>,
    pub auto_approve_high_risk: bool,
    pub allow_medium_risk_in_auto: bool,
}

/// `RuntimeConfig["storage"]`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StorageRuntimeConfig {
    pub dir: String,
    pub session_db_path: String,
}

/// `RuntimeConfig["network"]`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NetworkRuntimeConfig {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub http_proxy: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub no_proxy: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ca_cert_file: Option<String>,
    pub timeout: i64,
}

/// `RuntimeConfig["features"]`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct FeaturesRuntimeConfig {
    pub compact: bool,
    pub rewind: bool,
    pub subagent: bool,
    pub memory: bool,
    pub skill: bool,
    pub mcp: bool,
}

/// `RuntimeConfig["memory"]`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct MemoryRuntimeConfig {
    #[serde(rename = "use")]
    pub use_: bool,
}

/// `RuntimeConfig["mcp"]`.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct McpRuntimeConfig {
    /// Server name -> configuration.
    pub servers: JsRecord<McpServerConfig>,
}

/// `RuntimeConfig["skills"]`; any other key (a skill path) is kept in `extra`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SkillsRuntimeConfig {
    pub enabled: bool,
    pub include_instructions: bool,
    pub metadata_budget: i64,
    pub roots: Vec<String>,
    /// `[skillPath: string]: boolean | number | string[] | { enable?: boolean }`.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// `RuntimeConfig["logging"]`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct LoggingRuntimeConfig {
    pub level: LogLevelSetting,
    pub format: LogFormat,
}

/// `RuntimeConfig["ui"]`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct UiRuntimeConfig {
    pub locale: UiLocale,
    pub theme: UiThemePreference,
}

/// The effective configuration.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RuntimeConfig {
    pub model_stream: ModelStreamConfig,
    pub permission: PermissionRuntimeConfig,
    pub storage: StorageRuntimeConfig,
    pub network: NetworkRuntimeConfig,
    pub features: FeaturesRuntimeConfig,
    pub memory: MemoryRuntimeConfig,
    pub mcp: McpRuntimeConfig,
    pub plugins: PluginConfig,
    pub skills: SkillsRuntimeConfig,
    /// The key is the absolute path of a SKILL.md; `enable: false` disables that skill.
    pub skill_overrides: JsRecord<SkillCommandOverride>,
    /// The key is the absolute path of a command .md; `enable: false` disables that command.
    pub command_overrides: JsRecord<SkillCommandOverride>,
    pub logging: LoggingRuntimeConfig,
    pub tool_concurrency: ToolConcurrencyConfig,
    pub model_anomaly_guard: ModelAnomalyGuardConfig,
    pub hooks: HooksRuntimeConfig,
    pub ui: UiRuntimeConfig,
}

/// `Partial<ModelStreamConfig>`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ModelStreamConfigPatch {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub idle_timeout_ms: Option<i64>,
}

/// `Partial<RuntimeConfig["permission"]>`.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PermissionRuntimeConfigPatch {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mode: Option<CollaborationMode>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub allowed_tools: Option<Vec<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub disallowed_tools: Option<Vec<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub auto_approve_high_risk: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub allow_medium_risk_in_auto: Option<bool>,
}

/// `Partial<RuntimeConfig["storage"]>`.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StorageRuntimeConfigPatch {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dir: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub session_db_path: Option<String>,
}

/// `Partial<RuntimeConfig["network"]>`.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NetworkRuntimeConfigPatch {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub http_proxy: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub no_proxy: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ca_cert_file: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub timeout: Option<i64>,
}

/// `Partial<RuntimeConfig["features"]>`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct FeaturesRuntimeConfigPatch {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub compact: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rewind: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub subagent: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub memory: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub skill: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mcp: Option<bool>,
}

/// `Partial<RuntimeConfig["memory"]>`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct MemoryRuntimeConfigPatch {
    #[serde(rename = "use", default, skip_serializing_if = "Option::is_none")]
    pub use_: Option<bool>,
}

/// `Partial<RuntimeConfig["mcp"]>`.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct McpRuntimeConfigPatch {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub servers: Option<JsRecord<McpServerConfig>>,
}

/// `Partial<RuntimeConfig["plugins"]>`.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PluginConfigPatch {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dirs: Option<Vec<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub enabled: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub enabled_plugins: Option<JsRecord<bool>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub extra_known_marketplaces: Option<JsRecord<PluginMarketplaceConfig>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub options: Option<JsRecord<PluginOptionValues>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub suppressed_builtins: Option<Vec<String>>,
}

/// `Partial<RuntimeConfig["skills"]>`.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SkillsRuntimeConfigPatch {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub enabled: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub include_instructions: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub metadata_budget: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub roots: Option<Vec<String>>,
    /// Skill path keys.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// `Partial<RuntimeConfig["logging"]>`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct LoggingRuntimeConfigPatch {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub level: Option<LogLevelSetting>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub format: Option<LogFormat>,
}

/// `Partial<RuntimeConfig["toolConcurrency"]>`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ToolConcurrencyConfigPatch {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_concurrency: Option<i64>,
}

/// `Partial<RuntimeConfig["modelAnomalyGuard"]>`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ModelAnomalyGuardConfigPatch {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tool_call_warning_threshold: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub repeated_tool_call_warning_threshold: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_budget_warnings_per_turn: Option<i64>,
}

/// `Partial<RuntimeConfig["ui"]>`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct UiRuntimeConfigPatch {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub locale: Option<UiLocale>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub theme: Option<UiThemePreference>,
}

/// A change to the configuration.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RuntimeConfigPatch {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model_stream: Option<ModelStreamConfigPatch>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub permission: Option<PermissionRuntimeConfigPatch>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub storage: Option<StorageRuntimeConfigPatch>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub network: Option<NetworkRuntimeConfigPatch>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub features: Option<FeaturesRuntimeConfigPatch>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub memory: Option<MemoryRuntimeConfigPatch>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mcp: Option<McpRuntimeConfigPatch>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub plugins: Option<PluginConfigPatch>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub skills: Option<SkillsRuntimeConfigPatch>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub skill_overrides: Option<JsRecord<SkillCommandOverride>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub command_overrides: Option<JsRecord<SkillCommandOverride>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub logging: Option<LoggingRuntimeConfigPatch>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tool_concurrency: Option<ToolConcurrencyConfigPatch>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model_anomaly_guard: Option<ModelAnomalyGuardConfigPatch>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hooks: Option<HooksRuntimeConfigPatch>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ui: Option<UiRuntimeConfigPatch>,
}

/// `"en-US" | "zh-CN" | "fa-IR"`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum SupportedLocale {
    /// `"en-US"`
    #[serde(rename = "en-US")]
    EnUs,
    /// `"zh-CN"`
    #[serde(rename = "zh-CN")]
    ZhCn,
    /// `"fa-IR"`
    #[serde(rename = "fa-IR")]
    FaIr,
}

/// `SupportedLocale | "auto"`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum UiLocale {
    /// `"en-US"`
    #[serde(rename = "en-US")]
    EnUs,
    /// `"zh-CN"`
    #[serde(rename = "zh-CN")]
    ZhCn,
    /// `"fa-IR"`
    #[serde(rename = "fa-IR")]
    FaIr,
    /// `"auto"`
    #[serde(rename = "auto")]
    Auto,
}

/// `"dark" | "light"`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum UiThemeMode {
    /// `"dark"`
    #[serde(rename = "dark")]
    Dark,
    /// `"light"`
    #[serde(rename = "light")]
    Light,
}

/// `UiThemeMode | "auto"`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum UiThemePreference {
    /// `"dark"`
    #[serde(rename = "dark")]
    Dark,
    /// `"light"`
    #[serde(rename = "light")]
    Light,
    /// `"auto"`
    #[serde(rename = "auto")]
    Auto,
}

pub const DEFAULT_MODEL_STREAM_IDLE_TIMEOUT_MS: i64 = 600_000;

/// The model stream settings.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ModelStreamConfig {
    pub idle_timeout_ms: i64,
}

/// `DefaultRuntimeConfig`.
pub fn default_runtime_config() -> RuntimeConfig {
    RuntimeConfig {
        model_stream: ModelStreamConfig {
            idle_timeout_ms: DEFAULT_MODEL_STREAM_IDLE_TIMEOUT_MS,
        },
        permission: PermissionRuntimeConfig {
            mode: CollaborationMode::Build,
            allowed_tools: Vec::new(),
            disallowed_tools: Vec::new(),
            auto_approve_high_risk: false,
            allow_medium_risk_in_auto: false,
        },
        storage: StorageRuntimeConfig {
            dir: concat!("~/", zc_shared::data_root_dir_name!()).to_string(),
            session_db_path: concat!("~/", zc_shared::data_root_dir_name!(), "/cli/db/db.sqlite")
                .to_string(),
        },
        network: NetworkRuntimeConfig {
            http_proxy: None,
            no_proxy: None,
            ca_cert_file: None,
            timeout: 180_000,
        },
        features: FeaturesRuntimeConfig {
            compact: true,
            rewind: true,
            subagent: true,
            memory: true,
            skill: true,
            mcp: true,
        },
        memory: MemoryRuntimeConfig { use_: true },
        mcp: McpRuntimeConfig::default(),
        plugins: PluginConfig {
            dirs: Vec::new(),
            enabled: true,
            enabled_plugins: JsRecord::new(),
            extra_known_marketplaces: JsRecord::new(),
            options: JsRecord::new(),
            suppressed_builtins: Vec::new(),
        },
        skills: SkillsRuntimeConfig {
            enabled: true,
            include_instructions: true,
            metadata_budget: 20_000,
            roots: Vec::new(),
            extra: Map::new(),
        },
        skill_overrides: JsRecord::new(),
        command_overrides: JsRecord::new(),
        logging: LoggingRuntimeConfig {
            level: LogLevelSetting::Info,
            format: LogFormat::Text,
        },
        tool_concurrency: ToolConcurrencyConfig {
            max_concurrency: 10,
        },
        model_anomaly_guard: ModelAnomalyGuardConfig {
            tool_call_warning_threshold: None,
            max_budget_warnings_per_turn: 3,
            repeated_tool_call_warning_threshold: 3,
        },
        hooks: HooksRuntimeConfig {
            enabled: false,
            events: HookEventMatchers::default(),
            max_output_bytes: 32_768,
            timeout_ms: 60_000,
        },
        ui: UiRuntimeConfig {
            locale: UiLocale::EnUs,
            theme: UiThemePreference::Auto,
        },
    }
}

// ============================================================
// Tool Concurrency Config
// ============================================================

/// How many tool calls run at once.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ToolConcurrencyConfig {
    pub max_concurrency: i64,
}

/// The thresholds of the model anomaly guards.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ModelAnomalyGuardConfig {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tool_call_warning_threshold: Option<i64>,
    pub repeated_tool_call_warning_threshold: i64,
    pub max_budget_warnings_per_turn: i64,
}

// ============================================================
// Config Port Interface
// ============================================================

/// `Unsubscribe`: removes a subscription.
pub type Unsubscribe = Box<dyn FnOnce() + Send>;

/// The handler of [`ConfigObserver::subscribe`]: `(value, prev)`.
pub type ConfigChangeHandler = Box<dyn Fn(&ConfigValue, &ConfigValue) + Send + Sync>;

/// The handler of [`ConfigObserver::subscribe_all`]: `(key, value, prev)`.
pub type ConfigAnyChangeHandler = Box<dyn Fn(ConfigKey, &Value, &Value) + Send + Sync>;

/// Scoped subscriptions to configuration changes.
pub trait ConfigObserver: Send + Sync {
    fn subscribe(&self, key: ConfigKey, handler: ConfigChangeHandler) -> Unsubscribe;
    fn subscribe_all(&self, handler: ConfigAnyChangeHandler) -> Unsubscribe;
}

/// The configuration boundary.
pub trait ConfigPort: Send + Sync {
    /// Gets a configuration value.
    fn get(&self, key: ConfigKey) -> ConfigValue;
    fn get_all(&self) -> RuntimeConfig;

    /// Checks whether a key exists.
    fn has(&self, key: ConfigKey) -> bool;

    /// Sets a configuration value (runtime only, not persisted by default).
    fn set(&self, key: ConfigKey, value: ConfigValue);

    /// Gets the observer for scoped subscriptions.
    fn observe(&self) -> std::sync::Arc<dyn ConfigObserver>;

    /// Gets all sources of a key (for debugging and audit).
    fn get_sources(&self, key: ConfigKey) -> Vec<ConfigSource>;

    /// Merges additional configuration (for example from a file or the environment).
    fn merge(&self, config: &RuntimeConfigPatch, scope: ConfigScope);
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn the_default_config_serializes_to_the_typescript_default() {
        let value = serde_json::to_value(default_runtime_config()).expect("serializes");
        assert_eq!(
            value,
            json!({
                "modelStream": { "idleTimeoutMs": 600000 },
                "permission": {
                    "mode": "build",
                    "allowedTools": [],
                    "disallowedTools": [],
                    "autoApproveHighRisk": false,
                    "allowMediumRiskInAuto": false
                },
                "storage": { "dir": "~/.polybius", "sessionDbPath": "~/.polybius/cli/db/db.sqlite" },
                "network": { "timeout": 180000 },
                "features": { "compact": true, "rewind": true, "subagent": true, "memory": true, "skill": true, "mcp": true },
                "memory": { "use": true },
                "mcp": { "servers": {} },
                "plugins": {
                    "dirs": [],
                    "enabled": true,
                    "enabledPlugins": {},
                    "extraKnownMarketplaces": {},
                    "options": {},
                    "suppressedBuiltins": []
                },
                "skills": { "enabled": true, "includeInstructions": true, "metadataBudget": 20000, "roots": [] },
                "skillOverrides": {},
                "commandOverrides": {},
                "logging": { "level": "info", "format": "text" },
                "toolConcurrency": { "maxConcurrency": 10 },
                "modelAnomalyGuard": { "repeatedToolCallWarningThreshold": 3, "maxBudgetWarningsPerTurn": 3 },
                "hooks": { "enabled": false, "events": {}, "maxOutputBytes": 32768, "timeoutMs": 60000 },
                "ui": { "locale": "en-US", "theme": "auto" }
            })
        );
    }

    #[test]
    fn keys_and_scopes_carry_their_strings_and_priorities() {
        assert_eq!(
            ConfigKey::ModelStreamIdleTimeout.as_str(),
            "modelStream.idleTimeoutMs"
        );
        assert_eq!(ConfigKey::SkillOverrides.as_str(), "skill");
        assert_eq!(ConfigKey::ALL.len(), 39);
        for (scope, priority) in CONFIG_SCOPE_PRIORITY {
            assert_eq!(scope.priority(), priority);
        }
        assert_eq!(
            serde_json::to_value(ConfigKey::UiTheme).expect("serializes"),
            json!("ui.theme")
        );
    }
}
