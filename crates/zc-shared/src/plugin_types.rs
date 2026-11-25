//! Port of `packages/shared/src/plugin-types.ts`: the plugin overview shapes.
//!
//! `shell?: true | string` is a `serde_json::Value` (a boolean `true` or a string).

use serde::{Deserialize, Serialize};
use serde_json::{Number, Value};

/// A plugin marketplace.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PluginMarketplaceSummary {
    /// The marketplace id.
    pub id: String,
    /// The name.
    pub name: String,
    /// Where it comes from.
    pub source: String,
    /// Where it is installed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub install_location: Option<String>,
    /// When it was last updated.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_updated: Option<String>,
    /// How many plugins it offers.
    pub plugin_count: u64,
    /// The description.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    /// Whether it is the official marketplace.
    pub is_official: bool,
}

/// A component a plugin provides.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum PluginComponentType {
    /// `"agent"`
    Agent,
    /// `"command"`
    Command,
    /// `"skill"`
    Skill,
    /// `"hook"`
    Hook,
    /// `"mcp"`
    Mcp,
    /// `"lsp"`
    Lsp,
}

/// Where a plugin is installed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum PluginScope {
    /// `"workspace"`
    Workspace,
    /// `"user"`
    User,
}

/// How a hook runs.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum PluginHookType {
    /// `"command"`
    Command,
    /// `"process"`
    Process,
}

/// One hook of a plugin.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PluginHookDetail {
    /// The arguments.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub args: Option<Vec<String>>,
    /// Whether the hook runs asynchronously.
    #[serde(rename = "async", default, skip_serializing_if = "Option::is_none")]
    pub async_: Option<bool>,
    /// The command.
    pub command: String,
    /// The event.
    pub event: String,
    /// The matcher.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub matcher: Option<String>,
    /// Whether the hook can run here.
    pub runnable: bool,
    /// `true` or the shell to use.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub shell: Option<Value>,
    /// The file the hook is defined in.
    pub source_path: String,
    /// The status message.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub status_message: Option<String>,
    /// The timeout in seconds.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub timeout: Option<Number>,
    /// The timeout in milliseconds.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub timeout_ms: Option<Number>,
    /// How the hook runs.
    #[serde(rename = "type")]
    pub type_: PluginHookType,
}

/// A plugin a marketplace offers.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AvailablePluginSummary {
    /// The plugin id.
    pub id: String,
    /// The name.
    pub name: String,
    /// The marketplace.
    pub marketplace: String,
    /// The description.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    /// The version.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub version: Option<String>,
    /// Whether it is installed.
    pub installed: bool,
    /// Its components.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub component_types: Option<Vec<PluginComponentType>>,
}

/// The scope a plugin is installed in natively.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum PluginNativeScope {
    /// `"user"`
    User,
    /// `"project"`
    Project,
    /// `"local"`
    Local,
}

/// An installed plugin.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct InstalledPluginSummary {
    /// The plugin id.
    pub id: String,
    /// The name.
    pub name: String,
    /// The marketplace.
    pub marketplace: String,
    /// The description.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    /// The version.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub version: Option<String>,
    /// Whether it is enabled.
    pub enabled: bool,
    /// Where it is installed.
    pub scope: PluginScope,
    /// The install path.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub install_path: Option<String>,
    /// The native scope.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub native_scope: Option<PluginNativeScope>,
    /// The project of a project-scoped install.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub project_path: Option<String>,
    /// When it was installed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub installed_at: Option<String>,
    /// Its components.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub component_types: Option<Vec<PluginComponentType>>,
    /// Its hooks.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hook_details: Option<Vec<PluginHookDetail>>,
}

/// Why plugins are not supported.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PluginsCapabilityReason {
    /// `"desktop_only"`
    DesktopOnly,
    /// `"missing_cli"`
    MissingCli,
}

/// Whether plugins are supported here.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PluginsCapability {
    /// Whether they are supported.
    pub supported: bool,
    /// Why not.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason: Option<PluginsCapabilityReason>,
}

/// The plugin overview.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PluginsOverviewResult {
    /// The marketplaces.
    pub marketplaces: Vec<PluginMarketplaceSummary>,
    /// The plugins on offer.
    pub available_plugins: Vec<AvailablePluginSummary>,
    /// The installed plugins.
    pub installed_plugins: Vec<InstalledPluginSummary>,
    /// The capability.
    pub capability: PluginsCapability,
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn installed_plugin_round_trips() {
        let value = json!({
            "id": "p@m", "name": "p", "marketplace": "m", "enabled": true, "scope": "user",
            "nativeScope": "project", "componentTypes": ["skill", "hook"],
            "hookDetails": [{"async": true, "command": "run", "event": "PreToolUse",
                "runnable": true, "shell": true, "sourcePath": "/p/hooks.json",
                "timeout": 1.5, "type": "command"}]
        });
        let typed: InstalledPluginSummary =
            serde_json::from_value(value.clone()).expect("deserializes");
        assert_eq!(
            zc_json::stringify::to_string(&serde_json::to_value(&typed).expect("serializes")),
            zc_json::stringify::to_string(&value)
        );
    }
}
