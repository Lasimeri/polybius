//! Port of `packages/shared/src/subagents-types.ts`: the subagent (agent profile) settings
//! types, the plugin override reader and the stable state ids.
//!
//! Differences from the TypeScript: `BuiltInSubagentModelSelectionOverrides`
//! (`Partial<Record<BuiltInSubagentName, ModelSelection>>`) is a struct with one optional field
//! per built-in agent; `PluginSubagentModelSelectionOverrides` is an ordered
//! `Vec<(String, ModelSelection)>` (the TS object keeps insertion order); `createAgentStateId`
//! takes [`AgentStateIdInput`].

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::model_selection::{ModelSelection, model_selection_schema};
use crate::zcode_task_types_core::ZCodeProvider;

/// Where an agent is defined.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum AgentScope {
    /// Built in.
    BuiltIn,
    /// The workspace.
    Workspace,
    /// The user.
    User,
}

impl AgentScope {
    /// The wire value.
    pub fn as_str(self) -> &'static str {
        match self {
            AgentScope::BuiltIn => "built-in",
            AgentScope::Workspace => "workspace",
            AgentScope::User => "user",
        }
    }
}

/// Who provides an agent.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum AgentSource {
    /// Built in.
    BuiltIn,
    /// The user.
    User,
    /// A plugin.
    Plugin,
}

impl AgentSource {
    /// The wire value.
    pub fn as_str(self) -> &'static str {
        match self {
            AgentSource::BuiltIn => "built-in",
            AgentSource::User => "user",
            AgentSource::Plugin => "plugin",
        }
    }
}

/// The built-in subagents.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum BuiltInSubagentName {
    /// `general-purpose`.
    #[serde(rename = "general-purpose")]
    GeneralPurpose,
    /// `Explore`.
    #[serde(rename = "Explore")]
    Explore,
}

/// Model overrides of the built-in subagents.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct BuiltInSubagentModelSelectionOverrides {
    /// `general-purpose`.
    #[serde(
        rename = "general-purpose",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub general_purpose: Option<ModelSelection>,
    /// `Explore`.
    #[serde(rename = "Explore", default, skip_serializing_if = "Option::is_none")]
    pub explore: Option<ModelSelection>,
}

/// Model overrides of plugin subagents, by stable id, in insertion order.
pub type PluginSubagentModelSelectionOverrides = Vec<(String, ModelSelection)>;

/// The formal reader only accepts structured overrides; it does not interpret the old double
/// map nor re-match providers while reading.
pub fn parse_plugin_subagent_model_selection_overrides(
    value: &Value,
) -> PluginSubagentModelSelectionOverrides {
    let Value::Object(map) = value else {
        return Vec::new();
    };
    let schema = model_selection_schema();
    zc_json::stringify::js_entries(map)
        .into_iter()
        .filter(|(id, _)| id.starts_with("plugin:"))
        .filter_map(|(id, candidate)| {
            let parsed = schema.safe_parse(candidate);
            if !parsed.success {
                return None;
            }
            let selection = zc_schema::typed::from_value::<ModelSelection>(parsed.data?).ok()?;
            Some((id.clone(), selection))
        })
        .collect()
}

/// The permission mode of an agent.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum AgentPermissionMode {
    /// `acceptEdits`.
    AcceptEdits,
    /// `auto`.
    Auto,
    /// `bypassPermissions`.
    BypassPermissions,
    /// `default`.
    Default,
    /// `dontAsk`.
    DontAsk,
    /// `plan`.
    Plan,
}

/// The color of an agent.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum AgentColor {
    /// Red.
    Red,
    /// Blue.
    Blue,
    /// Green.
    Green,
    /// Yellow.
    Yellow,
    /// Purple.
    Purple,
    /// Orange.
    Orange,
    /// Pink.
    Pink,
    /// Cyan.
    Cyan,
}

/// Which scopes a subagent list covers.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum SubagentsListMode {
    /// Every runtime scope.
    AllRuntimeScopes,
    /// The settings user scope only.
    SettingsUserOnly,
}

/// How many MCP servers an agent has, for a debug text: a server's environment or headers can hold
/// a key, so nothing of a server is shown.
fn server_count(servers: &Option<Vec<Value>>) -> Option<usize> {
    servers.as_ref().map(Vec::len)
}

impl std::fmt::Debug for AgentSummary {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let AgentSummary {
            id,
            name,
            description,
            system_prompt,
            color,
            model_selection,
            default_model_selection,
            model_selection_override,
            tools,
            disallowed_tools,
            inject_agents_md,
            skills,
            permission_mode,
            max_turns,
            background,
            mcp_servers,
            path,
            scope,
            source,
            enabled,
            read_only,
            project_path,
            plugin_id,
            plugin_name,
            diagnostics,
        } = self;
        f.debug_struct("AgentSummary")
            .field("id", id)
            .field("name", name)
            .field("description", description)
            .field("system_prompt", system_prompt)
            .field("color", color)
            .field("model_selection", model_selection)
            .field("default_model_selection", default_model_selection)
            .field("model_selection_override", model_selection_override)
            .field("tools", tools)
            .field("disallowed_tools", disallowed_tools)
            .field("inject_agents_md", inject_agents_md)
            .field("skills", skills)
            .field("permission_mode", permission_mode)
            .field("max_turns", max_turns)
            .field("background", background)
            .field("mcp_servers", &server_count(mcp_servers))
            .field("path", path)
            .field("scope", scope)
            .field("source", source)
            .field("enabled", enabled)
            .field("read_only", read_only)
            .field("project_path", project_path)
            .field("plugin_id", plugin_id)
            .field("plugin_name", plugin_name)
            .field("diagnostics", diagnostics)
            .finish()
    }
}

/// A listed agent.
#[derive(Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AgentSummary {
    /// The id.
    pub id: String,
    /// The name.
    pub name: String,
    /// The description.
    pub description: String,
    /// The system prompt.
    pub system_prompt: String,
    /// The color.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub color: Option<AgentColor>,
    /// The model selection.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model_selection: Option<ModelSelection>,
    /// The default model selection.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub default_model_selection: Option<ModelSelection>,
    /// The model selection override.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model_selection_override: Option<ModelSelection>,
    /// The allowed tools.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tools: Option<Vec<String>>,
    /// The disallowed tools.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub disallowed_tools: Option<Vec<String>>,
    /// Whether AGENTS.md is injected.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub inject_agents_md: Option<bool>,
    /// The skills.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub skills: Option<Vec<String>>,
    /// The permission mode.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub permission_mode: Option<AgentPermissionMode>,
    /// The maximum turns.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_turns: Option<u64>,
    /// Runs in the background.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub background: Option<bool>,
    /// The MCP servers.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mcp_servers: Option<Vec<Value>>,
    /// The definition path.
    pub path: String,
    /// The scope.
    pub scope: AgentScope,
    /// The source.
    pub source: AgentSource,
    /// Enabled.
    pub enabled: bool,
    /// Read only.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub read_only: Option<bool>,
    /// The project path.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub project_path: Option<String>,
    /// The plugin.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub plugin_id: Option<String>,
    /// The plugin name.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub plugin_name: Option<String>,
    /// The diagnostics.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub diagnostics: Option<Vec<AgentDiagnostic>>,
}

/// A diagnostic of an agent definition.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AgentDiagnostic {
    /// The code.
    pub code: String,
    /// The message.
    pub message: String,
    /// The path.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub path: Option<String>,
}

/// Why the user scope is unavailable.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AgentsUserScopeReason {
    /// Only on the desktop.
    DesktopOnly,
}

/// The agents capability.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AgentsCapability {
    /// Whether the user scope is available.
    pub user_scope_available: bool,
    /// Why not.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub user_scope_reason: Option<AgentsUserScopeReason>,
}

/// The result of listing agents.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AgentsListResult {
    /// The agents.
    pub agents: Vec<AgentSummary>,
    /// The user agents.
    pub user_agents: Vec<AgentSummary>,
    /// The plugin agents.
    pub plugin_agents: Vec<AgentSummary>,
    /// The capability.
    pub capability: AgentsCapability,
    /// The diagnostics.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub diagnostics: Option<Vec<AgentDiagnostic>>,
}

impl std::fmt::Debug for SubAgentConfig {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let SubAgentConfig {
            name,
            description,
            system_prompt,
            color,
            model_selection,
            tools,
            disallowed_tools,
            inject_agents_md,
            skills,
            permission_mode,
            max_turns,
            background,
            mcp_servers,
        } = self;
        f.debug_struct("SubAgentConfig")
            .field("name", name)
            .field("description", description)
            .field("system_prompt", system_prompt)
            .field("color", color)
            .field("model_selection", model_selection)
            .field("tools", tools)
            .field("disallowed_tools", disallowed_tools)
            .field("inject_agents_md", inject_agents_md)
            .field("skills", skills)
            .field("permission_mode", permission_mode)
            .field("max_turns", max_turns)
            .field("background", background)
            .field("mcp_servers", &server_count(mcp_servers))
            .finish()
    }
}

/// An agent configuration, for creating / updating an agent.
#[derive(Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SubAgentConfig {
    /// The name.
    pub name: String,
    /// The description.
    pub description: String,
    /// The system prompt.
    pub system_prompt: String,
    /// The color.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub color: Option<AgentColor>,
    /// The model selection.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model_selection: Option<ModelSelection>,
    /// The allowed tools.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tools: Option<Vec<String>>,
    /// The disallowed tools.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub disallowed_tools: Option<Vec<String>>,
    /// Whether AGENTS.md is injected.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub inject_agents_md: Option<bool>,
    /// The skills.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub skills: Option<Vec<String>>,
    /// The permission mode.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub permission_mode: Option<AgentPermissionMode>,
    /// The maximum turns.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_turns: Option<u64>,
    /// Runs in the background.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub background: Option<bool>,
    /// The MCP servers.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mcp_servers: Option<Vec<Value>>,
}

/// The scope an agent is written to.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum AgentWriteScope {
    /// The user.
    User,
    /// The workspace.
    Workspace,
}

/// The parameters of creating an agent.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AgentCreateParams {
    /// The configuration.
    pub config: SubAgentConfig,
    /// The provider.
    pub provider: ZCodeProvider,
    /// The scope.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub scope: Option<AgentWriteScope>,
    /// The workspace path.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub workspace_path: Option<String>,
    /// The workspace identity.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub workspace_identity: Option<String>,
}

/// The parameters of updating an agent.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AgentUpdateParams {
    /// The agent.
    pub agent_id: String,
    /// The configuration.
    pub config: SubAgentConfig,
    /// The old file path.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub old_file_path: Option<String>,
    /// The provider.
    pub provider: ZCodeProvider,
    /// The scope.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub scope: Option<AgentWriteScope>,
    /// The workspace path.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub workspace_path: Option<String>,
    /// The workspace identity.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub workspace_identity: Option<String>,
}

/// The parameters of deleting an agent.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AgentDeleteParams {
    /// The agent.
    pub agent_id: String,
    /// The file path.
    pub file_path: String,
}

/// The parameters of overriding a built-in subagent's model.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BuiltInSubagentModelOverrideParams {
    /// The built-in agent.
    pub agent_name: BuiltInSubagentName,
    /// The model selection (absent clears the override).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model_selection: Option<ModelSelection>,
}

/// The parameters of overriding a plugin subagent's model.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PluginSubagentModelOverrideParams {
    /// The agent.
    pub agent_id: String,
    /// The model selection (absent clears the override).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model_selection: Option<ModelSelection>,
}

/// The stable id of a plugin subagent: `plugin:<pluginId>:<bare name lowercased>`. pluginId is
/// `<name>@<marketplace>` without a version, so the id survives plugin upgrades and overrides
/// stay. Services and the CLI bootstrap both key agents-state.json by it, so they must share one
/// implementation.
pub fn create_plugin_agent_state_id(plugin_id: &str, agent_name: &str) -> String {
    format!(
        "plugin:{plugin_id}:{}",
        agent_name
            .trim_matches(zc_json::number::is_js_whitespace)
            .to_lowercase()
    )
}

/// The input of [`create_agent_state_id`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AgentStateIdInput<'a> {
    /// The agent name.
    pub name: &'a str,
    /// The scope.
    pub scope: AgentScope,
    /// The source.
    pub source: AgentSource,
}

/// The stable state id of an agent: `<source>:<scope>:<name lowercased>`.
pub fn create_agent_state_id(input: AgentStateIdInput<'_>) -> String {
    format!(
        "{}:{}:{}",
        input.source.as_str(),
        input.scope.as_str(),
        input
            .name
            .trim_matches(zc_json::number::is_js_whitespace)
            .to_lowercase()
    )
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    /// A server's environment or headers can hold a key. A failure names the case, not the text.
    #[test]
    fn the_debug_text_of_an_agent_counts_its_servers_and_shows_no_value() {
        let servers = json!([{ "files": { "env": { "NAME": "invented-key" } } }, "plain"]);
        let config: SubAgentConfig = serde_json::from_value(json!({
            "name": "audit", "description": "audits", "systemPrompt": "Body", "maxTurns": 5,
            "mcpServers": servers,
        }))
        .expect("a config");
        let summary: AgentSummary = serde_json::from_value(json!({
            "id": "user:user:audit", "name": "audit", "description": "audits",
            "systemPrompt": "Body", "maxTurns": 5, "mcpServers": servers,
            "path": "/invented/audit.md", "scope": "user", "source": "user", "enabled": true,
        }))
        .expect("a summary");
        let without = SubAgentConfig {
            mcp_servers: None,
            ..config.clone()
        };
        let params = AgentCreateParams {
            config: config.clone(),
            provider: ZCodeProvider::Glm,
            scope: None,
            workspace_path: None,
            workspace_identity: None,
        };
        for (case, text) in [
            ("config", format!("{config:?}")),
            ("summary", format!("{summary:?}")),
            ("a type that holds a config", format!("{params:?}")),
        ] {
            assert!(!text.contains("invented-key"), "{case}: a value is shown");
            assert!(!text.contains("plain"), "{case}: a name is shown");
            assert!(text.contains("mcp_servers: Some(2)"), "{case}: no count");
            assert!(text.contains("max_turns: Some(5)"), "{case}: a member");
        }
        assert!(format!("{without:?}").contains("mcp_servers: None"));
    }

    #[test]
    fn plugin_overrides_keep_only_plugin_ids_with_valid_selections() {
        let value = json!({
            "plugin:a@m:reader": {"providerId": "p", "modelId": "m"},
            "built-in:user:x": {"providerId": "p", "modelId": "m"},
            "plugin:b@m:writer": 3
        });
        let parsed = parse_plugin_subagent_model_selection_overrides(&value);
        let ids: Vec<&str> = parsed.iter().map(|(id, _)| id.as_str()).collect();
        assert!(ids.contains(&"plugin:a@m:reader"));
        assert!(!ids.contains(&"built-in:user:x"));
        assert!(parse_plugin_subagent_model_selection_overrides(&json!([1])).is_empty());
    }

    #[test]
    fn state_ids_are_lowercased_and_trimmed() {
        assert_eq!(
            create_plugin_agent_state_id("x@market", " Reader "),
            "plugin:x@market:reader"
        );
        assert_eq!(
            create_agent_state_id(AgentStateIdInput {
                name: "Explore",
                scope: AgentScope::BuiltIn,
                source: AgentSource::BuiltIn,
            }),
            "built-in:built-in:explore"
        );
    }
}
