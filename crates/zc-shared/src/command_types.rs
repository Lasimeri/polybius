//! Port of `packages/shared/src/command-types.ts`: command type definitions.
//!
//! `UserCommand extends CommandInfo` and `PluginCommand extends Omit<CommandInfo, "filePath">`
//! repeat the inherited fields; `ZCodeCommand` dispatches on `source`.

use serde::{Deserialize, Serialize};

use crate::settings_source::SettingsDirectoryLocation;
use crate::zcode_task_types_core::{literal_tag, tagged_union};

/// Where a command comes from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum CommandSource {
    /// `"user"`
    User,
    /// `"plugin"`
    Plugin,
}

/// The agent a command belongs to.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum CommandAgentSource {
    /// `"zcodeAgent"`
    ZcodeAgent,
}

/// The common fields of a command.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CommandInfo {
    /// The command name.
    pub name: String,
    /// The prompt.
    pub prompt: String,
    /// The file content.
    pub content: String,
    /// The file path.
    pub file_path: String,
    /// The description.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    /// The argument hint.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub argument_hint: Option<String>,
}

literal_tag!(
    /// The source of a [`UserCommand`].
    UserCommandSource => "user"
);
literal_tag!(
    /// The source of a [`PluginCommand`].
    PluginCommandSource => "plugin"
);
literal_tag!(
    /// The scope of a [`PluginCommand`].
    PluginCommandScope => "global"
);

/// The scope of a user command.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum UserCommandScope {
    /// `"global"`
    Global,
    /// `"project"`
    Project,
}

/// A command the user wrote.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UserCommand {
    /// The command name.
    pub name: String,
    /// The prompt.
    pub prompt: String,
    /// The file content.
    pub content: String,
    /// The file path.
    pub file_path: String,
    /// The description.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    /// The argument hint.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub argument_hint: Option<String>,
    /// The command id.
    pub id: String,
    /// Always `"user"`.
    pub source: UserCommandSource,
    /// The agent.
    pub agent_source: CommandAgentSource,
    /// Where the command file lives.
    pub location: SettingsDirectoryLocation,
    /// Whether it is enabled.
    pub enabled: bool,
    /// Global or project scope.
    pub scope: UserCommandScope,
    /// The project of a project command.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub project_path: Option<String>,
}

/// A command a plugin provides.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PluginCommand {
    /// The command name.
    pub name: String,
    /// The prompt.
    pub prompt: String,
    /// The file content.
    pub content: String,
    /// The description.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    /// The argument hint.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub argument_hint: Option<String>,
    /// The command id.
    pub id: String,
    /// Always `"plugin"`.
    pub source: PluginCommandSource,
    /// Whether it is enabled.
    pub enabled: bool,
    /// The plugin name.
    pub plugin_name: String,
    /// The plugin marketplace.
    pub plugin_marketplace: String,
    /// Whether the plugin is enabled.
    pub plugin_enabled: bool,
    /// Always `"global"`.
    pub scope: PluginCommandScope,
    /// The file path.
    pub file_path: String,
}

tagged_union!(
    /// A user or plugin command.
    pub enum ZCodeCommand("source") {
        /// A user command.
        User(UserCommand) = "user",
        /// A plugin command.
        Plugin(PluginCommand) = "plugin",
    }
);

/// Whether the command is a user command.
pub fn is_user_command(command: &ZCodeCommand) -> bool {
    matches!(command, ZCodeCommand::User(_))
}

/// Whether the command is a plugin command.
pub fn is_plugin_command(command: &ZCodeCommand) -> bool {
    matches!(command, ZCodeCommand::Plugin(_))
}

/// The editable part of a command.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CommandConfig {
    /// The command name.
    pub name: String,
    /// The prompt.
    pub prompt: String,
    /// The description.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    /// The argument hint.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub argument_hint: Option<String>,
    /// The file path.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub file_path: Option<String>,
}

/// Where a command is stored.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum CommandStorageLevel {
    /// `"user"`
    User,
    /// `"project"`
    Project,
}

/// Why user-scope commands are unavailable.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CommandsCapabilityUserScopeReason {
    /// `"desktop_only"`
    DesktopOnly,
}

/// What the command list can do here.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CommandsCapability {
    /// Whether user-scope commands are available.
    pub user_scope_available: bool,
    /// Why not.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub user_scope_reason: Option<CommandsCapabilityUserScopeReason>,
}

/// The command list.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CommandsListResult {
    /// All commands.
    pub commands: Vec<ZCodeCommand>,
    /// The user commands.
    pub user_commands: Vec<UserCommand>,
    /// The plugin commands.
    pub plugin_commands: Vec<PluginCommand>,
    /// The capability.
    pub capability: CommandsCapability,
}

/// Creates a command.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CommandCreateParams {
    /// The command.
    pub config: CommandConfig,
    /// The agent.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub agent_source: Option<CommandAgentSource>,
    /// Where to store it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub storage_level: Option<CommandStorageLevel>,
    /// The workspace of a project command.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub workspace_path: Option<String>,
}

/// Updates a command.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CommandUpdateParams {
    /// The command.
    pub command_id: String,
    /// The new configuration.
    pub config: CommandConfig,
    /// The agent.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub agent_source: Option<CommandAgentSource>,
    /// The previous file path.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub old_file_path: Option<String>,
    /// Where to store it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub storage_level: Option<CommandStorageLevel>,
    /// The workspace of a project command.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub workspace_path: Option<String>,
}

/// Deletes a command.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CommandDeleteParams {
    /// The command.
    pub command_id: String,
    /// Its file.
    pub file_path: String,
    /// The agent.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub agent_source: Option<CommandAgentSource>,
}

/// Enables or disables a command.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CommandSetEnabledParams {
    /// The command.
    pub command_id: String,
    /// Its file.
    pub file_path: String,
    /// Whether to enable it.
    pub enabled: bool,
    /// The agent.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub agent_source: Option<CommandAgentSource>,
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn commands_dispatch_on_source() {
        let user = json!({
            "name": "review", "prompt": "p", "content": "c", "filePath": "/c/review.md",
            "id": "u1", "source": "user", "agentSource": "zcodeAgent",
            "location": {"source": "zcode", "scope": "user", "directoryPath": "/c"},
            "enabled": true, "scope": "global"
        });
        let plugin = json!({
            "name": "lint", "prompt": "p", "content": "c", "id": "p1", "source": "plugin",
            "enabled": true, "pluginName": "tools", "pluginMarketplace": "m",
            "pluginEnabled": false, "scope": "global", "filePath": "/p/lint.md"
        });
        let typed: Vec<ZCodeCommand> =
            serde_json::from_value(json!([user.clone(), plugin.clone()])).expect("typed");
        assert!(is_user_command(&typed[0]));
        assert!(is_plugin_command(&typed[1]));
        assert_eq!(serde_json::to_value(&typed[0]).expect("serializes"), user);
        assert_eq!(serde_json::to_value(&typed[1]).expect("serializes"), plugin);
    }
}
