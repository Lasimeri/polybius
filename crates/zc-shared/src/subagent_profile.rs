//! Port of `packages/shared/src/subagent-profile.ts`: the runtime agent profile and its
//! cross-process schema.
//!
//! Differences from the TypeScript: `readonly string[]` fields are `Vec<String>`; the inline
//! color union reuses [`AgentColor`]. `permissionModeRestrictOnly` is a field of the in-process
//! type only (skipped when absent), exactly as the strict schema leaves it out.

use serde::{Deserialize, Serialize};
use zc_schema::schema::{Schema, array, boolean, enum_, number, object, string};

use crate::model_selection::{ModelSelection, model_selection_schema};
use crate::subagents_types::{AgentColor, AgentPermissionMode};

/// Where an agent profile comes from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum AgentProfileSource {
    /// Built in.
    BuiltIn,
    /// The project.
    Project,
    /// The user.
    User,
}

/// The memory scope of an agent.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum AgentMemoryScope {
    /// The user.
    User,
    /// The project.
    Project,
    /// Local.
    Local,
}

/// A runtime agent profile.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AgentProfile {
    /// Runs in the background.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub background: Option<bool>,
    /// The color.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub color: Option<AgentColor>,
    /// The description.
    pub description: String,
    /// The disallowed tools.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub disallowed_tools: Option<Vec<String>>,
    /// Whether AGENTS.md is injected.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub inject_agents_md: Option<bool>,
    /// The maximum turns.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_turns: Option<u64>,
    /// The MCP servers.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mcp_servers: Option<Vec<String>>,
    /// The memory scope.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub memory: Option<AgentMemoryScope>,
    /// The model selection.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model_selection: Option<ModelSelection>,
    /// The name.
    pub name: String,
    /// The definition path.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub path: Option<String>,
    /// The permission mode.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub permission_mode: Option<AgentPermissionMode>,
    /// permissionMode may only tighten the parent session mode. Set by the plugin loader inside
    /// the CLI process; it does not enter the cross-process schema below, and the strict schema
    /// rejects it if it is ever sent across the boundary.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub permission_mode_restrict_only: Option<bool>,
    /// The skills.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub skills: Option<Vec<String>>,
    /// The source.
    pub source: AgentProfileSource,
    /// The system prompt.
    pub system_prompt: String,
    /// The allowed tools.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tools: Option<Vec<String>>,
}

/// A diagnostic of parsing an agent profile.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AgentProfileParseDiagnostic {
    /// The code.
    pub code: String,
    /// The message.
    pub message: String,
    /// The path.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub path: Option<String>,
}

/// The result of loading agent profiles.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AgentProfileLoadResult {
    /// The diagnostics.
    pub diagnostics: Vec<AgentProfileParseDiagnostic>,
    /// The profiles.
    pub profiles: Vec<AgentProfile>,
}

/// The cross-process boundary of the complete runtime profile (`agentProfileSchema`); no
/// settings summary stands in for it.
pub fn agent_profile_schema() -> Schema {
    object([
        ("name", string().min(1)),
        ("description", string()),
        ("source", enum_(&["built-in", "project", "user"])),
        ("systemPrompt", string()),
        ("path", string().optional()),
        ("modelSelection", model_selection_schema().optional()),
        ("background", boolean().optional()),
        ("injectAgentsMd", boolean().optional()),
        (
            "color",
            enum_(&[
                "red", "blue", "green", "yellow", "purple", "orange", "pink", "cyan",
            ])
            .optional(),
        ),
        (
            "permissionMode",
            enum_(&[
                "acceptEdits",
                "auto",
                "bypassPermissions",
                "default",
                "dontAsk",
                "plan",
            ])
            .optional(),
        ),
        ("memory", enum_(&["user", "project", "local"]).optional()),
        ("maxTurns", number().int().positive().optional()),
        ("tools", array(string()).readonly().optional()),
        ("disallowedTools", array(string()).readonly().optional()),
        ("skills", array(string()).readonly().optional()),
        ("mcpServers", array(string()).readonly().optional()),
    ])
    .strict()
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn profiles_cross_the_boundary_strictly() {
        let profile = json!({
            "name": "reader", "description": "d", "source": "built-in", "systemPrompt": "p",
            "color": "cyan", "permissionMode": "dontAsk", "memory": "local", "maxTurns": 3,
            "tools": ["Read"], "mcpServers": ["fs"]
        });
        let parsed = agent_profile_schema().parse(&profile).expect("valid");
        let typed: AgentProfile = zc_schema::typed::from_value(parsed).expect("typed");
        assert_eq!(typed.source, AgentProfileSource::BuiltIn);
        assert_eq!(typed.permission_mode, Some(AgentPermissionMode::DontAsk));
        let mut restrict = profile;
        restrict["permissionModeRestrictOnly"] = json!(true);
        assert!(agent_profile_schema().parse(&restrict).is_err());
        assert!(
            agent_profile_schema()
                .parse(
                    &json!({"name": "", "description": "", "source": "user", "systemPrompt": ""})
                )
                .is_err()
        );
    }
}
