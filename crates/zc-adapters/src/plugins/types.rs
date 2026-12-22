//! Port of `apps/zcode-cli/packages/adapters/src/plugins/types.ts`: the values the plugin loader
//! hands from step to step.
//!
//! Differences: `PluginAbortOptions.signal` is a `&CancelToken` parameter of the functions that
//! take it. `PluginComponents.hooks` is `HookEventMatchers`, the contracts' form of
//! `Partial<Record<HookEventName, HookMatcherConfig[]>>`.

use zc_contracts::commands::index::CustomCommandRoot;
use zc_contracts::hooks::index::HookEventMatchers;
use zc_contracts::interfaces::mcp_port::McpServerConfig;
use zc_contracts::interfaces::shared::JsRecord;
use zc_contracts::plugins::index::{
    PluginHookDetail, PluginManifest, PluginSource, PluginUserConfigOption,
};
use zc_contracts::skills::index::SkillRoot;

use serde_json::{Map, Value};

use super::helpers::plugin_option_value;

/// `{ ...record, name, version } as PluginManifest`: the cast of a parsed manifest. The original
/// checks nothing, so a member of an unknown shape stays as it is where the contract has a JSON
/// value (an explicit `null` too: it is not the same as an absent member), and is absent where
/// the contract has a text.
pub fn plugin_manifest_from_record(
    record: &Map<String, Value>,
    name: String,
    version: Option<String>,
) -> PluginManifest {
    let value = |key: &str| record.get(key).cloned();
    let text = |key: &str| record.get(key).and_then(Value::as_str).map(str::to_string);
    PluginManifest {
        agents: value("agents"),
        author: value("author"),
        channels: value("channels"),
        commands: value("commands"),
        dependencies: value("dependencies"),
        description: text("description"),
        homepage: text("homepage"),
        hooks: value("hooks"),
        keywords: value("keywords"),
        license: text("license"),
        lsp_servers: value("lspServers"),
        mcp_servers: value("mcpServers"),
        name,
        output_styles: value("outputStyles"),
        repository: text("repository"),
        settings: value("settings"),
        skills: value("skills"),
        ui: value("ui"),
        user_config: record
            .get("userConfig")
            .and_then(Value::as_object)
            .map(|options| {
                options
                    .iter()
                    .map(|(key, option)| (key.clone(), user_config_option(option)))
                    .collect()
            }),
        version,
    }
}

fn user_config_option(value: &Value) -> PluginUserConfigOption {
    let flag = |key: &str| value.get(key).and_then(Value::as_bool);
    let text = |key: &str| value.get(key).and_then(Value::as_str).map(str::to_string);
    PluginUserConfigOption {
        default: value.get("default").and_then(plugin_option_value),
        description: text("description"),
        title: text("title"),
        required: flag("required"),
        sensitive: flag("sensitive"),
        type_: value
            .get("type")
            .and_then(|kind| serde_json::from_value(kind.clone()).ok()),
    }
}

/// A directory that may hold a plugin.
#[derive(Debug, Clone, PartialEq)]
pub struct PluginCandidate {
    /// On without an entry in `enabledPlugins`.
    pub default_enabled: bool,
    /// The marketplace.
    pub marketplace: String,
    /// The directory.
    pub root_path: String,
    /// Where it comes from.
    pub source: PluginSource,
}

/// A candidate whose manifest was read.
#[derive(Debug, Clone, PartialEq)]
pub struct LoadedPlugin {
    /// `<name>@<marketplace>`.
    pub id: String,
    /// The manifest.
    pub manifest: PluginManifest,
    /// The manifest file.
    pub manifest_path: String,
    /// The marketplace.
    pub marketplace: String,
    /// The directory.
    pub root_path: String,
    /// Where it comes from.
    pub source: PluginSource,
}

/// What an enabled plugin contributes.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct PluginComponents {
    /// The command roots.
    pub command_roots: Vec<CustomCommandRoot>,
    /// The hooks per event.
    pub hooks: HookEventMatchers,
    /// The hooks as they are shown.
    pub hook_details: Vec<PluginHookDetail>,
    /// The MCP servers by their namespaced name.
    pub mcp_servers: JsRecord<McpServerConfig>,
    /// The number of skills.
    pub skill_count: i64,
    /// The skill roots.
    pub skill_roots: Vec<SkillRoot>,
}
