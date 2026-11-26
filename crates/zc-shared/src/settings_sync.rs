//! Port of `packages/shared/src/settings-sync.ts`: the shapes of importing settings from other
//! coding agents.
//!
//! The TypeScript names several string unions with the same members (skip reasons, import
//! statuses); each keeps its name here, the identical ones as type aliases of the first.

use serde::{Deserialize, Serialize};

/// An agent settings can be imported from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum SettingsSyncAgent {
    /// `"zcode"`
    Zcode,
    /// `"claudeCode"`
    ClaudeCode,
    /// `"codexCli"`
    CodexCli,
    /// `"openCode"`
    OpenCode,
    /// `"openClaw"`
    OpenClaw,
    /// `"augment"`
    Augment,
    /// `"continue"`
    Continue,
    /// `"goose"`
    Goose,
    /// `"qwenCode"`
    QwenCode,
    /// `"qode"`
    Qode,
    /// `"qodeCn"`
    QodeCn,
    /// `"windsurf"`
    Windsurf,
    /// `"trae"`
    Trae,
    /// `"traeCn"`
    TraeCn,
    /// `"kiroCli"`
    KiroCli,
    /// `"roo"`
    Roo,
    /// `"codeBuddy"`
    CodeBuddy,
    /// `"agents"`
    Agents,
}

/// What can be imported.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum SettingsSyncCategory {
    /// `"providers"`
    Providers,
    /// `"skills"`
    Skills,
    /// `"commands"`
    Commands,
    /// `"plugins"`
    Plugins,
    /// `"mcpServers"`
    McpServers,
}

/// Global or project settings.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum SettingsSyncSourceScope {
    /// `"global"`
    Global,
    /// `"project"`
    Project,
}

/// How files are imported.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum SettingsSyncImportMode {
    /// `"copy"`
    Copy,
    /// `"symlink"`
    Symlink,
}

/// Why the Claude agents file migration is unavailable.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum SettingsSyncClaudeAgentsFileUnavailableReason {
    /// `"missingSource"`
    MissingSource,
}

/// Whether the Claude agents file can be migrated.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SettingsSyncClaudeAgentsFileMigrationStatus {
    /// The source file.
    pub source_path: String,
    /// The target file.
    pub target_path: String,
    /// Whether the source exists.
    pub source_exists: bool,
    /// Whether the target exists.
    pub target_exists: bool,
    /// Whether the migration is supported.
    pub supported: bool,
    /// Why not.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub unavailable_reason: Option<SettingsSyncClaudeAgentsFileUnavailableReason>,
}

/// The outcome of copying the Claude agents file.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum SettingsSyncClaudeAgentsFileCopyStatus {
    /// `"copied"`
    Copied,
    /// `"skipped"`
    Skipped,
}

/// Why the copy was skipped.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum SettingsSyncClaudeAgentsFileSkippedReason {
    /// `"missingSource"`
    MissingSource,
    /// `"targetExists"`
    TargetExists,
}

/// The result of copying the Claude agents file.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SettingsSyncClaudeAgentsFileCopyResult {
    /// The source file.
    pub source_path: String,
    /// The target file.
    pub target_path: String,
    /// The outcome.
    pub status: SettingsSyncClaudeAgentsFileCopyStatus,
    /// Whether an existing target was overwritten.
    pub overwritten: bool,
    /// Why it was skipped.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub skipped_reason: Option<SettingsSyncClaudeAgentsFileSkippedReason>,
}

/// Why a skill is not importable.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum SettingsSyncSkillSkipReason {
    /// `"targetExists"`
    TargetExists,
    /// `"sameNameExists"`
    SameNameExists,
}

/// A skill found at a source.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SettingsSyncSourceSkillSummary {
    /// The name.
    pub name: String,
    /// The path.
    pub path: String,
    /// Whether it can be imported.
    pub importable: bool,
    /// Why not.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub skip_reason: Option<SettingsSyncSkillSkipReason>,
    /// The version.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub version: Option<String>,
}

/// Why a command is not importable (the same members as [`SettingsSyncSkillSkipReason`]).
pub type SettingsSyncCommandSkipReason = SettingsSyncSkillSkipReason;

/// A command found at a source.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SettingsSyncSourceCommandSummary {
    /// The name.
    pub name: String,
    /// The path.
    pub path: String,
    /// Whether it can be imported.
    pub importable: bool,
    /// Why not.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub skip_reason: Option<SettingsSyncCommandSkipReason>,
    /// The description.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    /// The argument hint.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub argument_hint: Option<String>,
}

/// Why a plugin is not importable (the same members as [`SettingsSyncSkillSkipReason`]).
pub type SettingsSyncPluginSkipReason = SettingsSyncSkillSkipReason;

/// A plugin found at a source.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SettingsSyncSourcePluginSummary {
    /// The name.
    pub name: String,
    /// The path.
    pub path: String,
    /// Whether it can be imported.
    pub importable: bool,
    /// Why not.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub skip_reason: Option<SettingsSyncPluginSkipReason>,
    /// The version.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub version: Option<String>,
}

/// Why an MCP server is not importable.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum SettingsSyncMcpServerSkipReason {
    /// `"sameNameExists"`
    SameNameExists,
}

/// An MCP server found at a source.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SettingsSyncSourceMcpServerSummary {
    /// The name.
    pub name: String,
    /// The path.
    pub path: String,
    /// Whether it can be imported.
    pub importable: bool,
    /// Why not.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub skip_reason: Option<SettingsSyncMcpServerSkipReason>,
}

/// One source root of a category.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SettingsSyncSourceRootSummary {
    /// Global or project.
    pub scope: SettingsSyncSourceScope,
    /// The root path.
    pub path: String,
    /// How many items were found.
    pub discovered_count: u64,
    /// How many can be imported.
    pub importable_count: u64,
    /// How many are skipped.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub skipped_count: Option<u64>,
    /// The skills.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub skills: Option<Vec<SettingsSyncSourceSkillSummary>>,
    /// The commands.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub commands: Option<Vec<SettingsSyncSourceCommandSummary>>,
    /// The plugins.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub plugins: Option<Vec<SettingsSyncSourcePluginSummary>>,
    /// The MCP servers.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mcp_servers: Option<Vec<SettingsSyncSourceMcpServerSummary>>,
}

/// One category of an agent.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SettingsSyncCategorySummary {
    /// The category.
    pub category: SettingsSyncCategory,
    /// How many items were found.
    pub discovered_count: u64,
    /// How many can be imported.
    pub importable_count: u64,
    /// How many are skipped.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub skipped_count: Option<u64>,
    /// The source paths.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source_paths: Option<Vec<String>>,
    /// The source roots.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source_roots: Option<Vec<SettingsSyncSourceRootSummary>>,
    /// Whether it is selected by default.
    pub selected_by_default: bool,
}

/// The outcome of importing a skill.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum SettingsSyncSkillImportStatus {
    /// `"imported"`
    Imported,
    /// `"skipped"`
    Skipped,
    /// `"failed"`
    Failed,
}

/// The result of importing a skill.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SettingsSyncSkillImportResult {
    /// The name.
    pub name: String,
    /// The path.
    pub path: String,
    /// The source scope.
    pub source_scope: SettingsSyncSourceScope,
    /// The outcome.
    pub status: SettingsSyncSkillImportStatus,
    /// Why it was skipped.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub skip_reason: Option<SettingsSyncSkillSkipReason>,
    /// The version.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub version: Option<String>,
}

/// The outcome of importing a command (the same members as
/// [`SettingsSyncSkillImportStatus`]).
pub type SettingsSyncCommandImportStatus = SettingsSyncSkillImportStatus;

/// The result of importing a command.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SettingsSyncCommandImportResult {
    /// The name.
    pub name: String,
    /// The path.
    pub path: String,
    /// The source scope.
    pub source_scope: SettingsSyncSourceScope,
    /// The outcome.
    pub status: SettingsSyncCommandImportStatus,
    /// Why it was skipped.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub skip_reason: Option<SettingsSyncCommandSkipReason>,
}

/// The outcome of importing a plugin (the same members as [`SettingsSyncSkillImportStatus`]).
pub type SettingsSyncPluginImportStatus = SettingsSyncSkillImportStatus;

/// The result of importing a plugin.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SettingsSyncPluginImportResult {
    /// The name.
    pub name: String,
    /// The path.
    pub path: String,
    /// The source scope.
    pub source_scope: SettingsSyncSourceScope,
    /// The outcome.
    pub status: SettingsSyncPluginImportStatus,
    /// Why it was skipped.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub skip_reason: Option<SettingsSyncPluginSkipReason>,
    /// The version.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub version: Option<String>,
}

/// The outcome of importing an MCP server (the same members as
/// [`SettingsSyncSkillImportStatus`]).
pub type SettingsSyncMcpServerImportStatus = SettingsSyncSkillImportStatus;

/// The result of importing an MCP server.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SettingsSyncMcpServerImportResult {
    /// The name.
    pub name: String,
    /// The path.
    pub path: String,
    /// The source scope.
    pub source_scope: SettingsSyncSourceScope,
    /// The outcome.
    pub status: SettingsSyncMcpServerImportStatus,
    /// Why it was skipped.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub skip_reason: Option<SettingsSyncMcpServerSkipReason>,
}

/// What was found for one agent.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SettingsSyncAgentSummary {
    /// The agent.
    pub agent: SettingsSyncAgent,
    /// Whether it was found.
    pub discovered: bool,
    /// Its categories.
    pub categories: Vec<SettingsSyncCategorySummary>,
}

/// The discovery result.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SettingsSyncDiscoveryResult {
    /// One summary per agent.
    pub agents: Vec<SettingsSyncAgentSummary>,
}

/// One selected import.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SettingsSyncSelection {
    /// The agent.
    pub agent: SettingsSyncAgent,
    /// The category.
    pub category: SettingsSyncCategory,
    /// The source scope.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source_scope: Option<SettingsSyncSourceScope>,
    /// The target scope.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub target_scope: Option<SettingsSyncSourceScope>,
    /// How files are imported.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub import_mode: Option<SettingsSyncImportMode>,
    /// The selected skills.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub skill_paths: Option<Vec<String>>,
    /// The selected commands.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub command_paths: Option<Vec<String>>,
    /// The selected plugins.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub plugin_paths: Option<Vec<String>>,
    /// The selected MCP servers.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mcp_server_paths: Option<Vec<String>>,
}

/// Import progress.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SettingsSyncProgressEvent {
    /// The number of tasks.
    pub total: u64,
    /// The finished tasks.
    pub completed: u64,
    /// The agent being imported.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub current_agent: Option<SettingsSyncAgent>,
    /// The category being imported.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub current_category: Option<SettingsSyncCategory>,
    /// Successes so far.
    pub success_count: u64,
    /// Skips so far.
    pub skipped_count: u64,
    /// Failures so far.
    pub failed_count: u64,
}

/// The outcome of one import task.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum SettingsSyncTaskImportStatus {
    /// `"success"`
    Success,
    /// `"skipped"`
    Skipped,
    /// `"failed"`
    Failed,
}

/// The result of one import task.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SettingsSyncTaskImportResult {
    /// The agent.
    pub agent: SettingsSyncAgent,
    /// The category.
    pub category: SettingsSyncCategory,
    /// The outcome.
    pub status: SettingsSyncTaskImportStatus,
    /// Imported items.
    pub imported_count: u64,
    /// Skipped items.
    pub skipped_count: u64,
    /// Failed items.
    pub failed_count: u64,
    /// The skill results.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub skill_results: Option<Vec<SettingsSyncSkillImportResult>>,
    /// The command results.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub command_results: Option<Vec<SettingsSyncCommandImportResult>>,
    /// The plugin results.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub plugin_results: Option<Vec<SettingsSyncPluginImportResult>>,
    /// The MCP server results.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mcp_server_results: Option<Vec<SettingsSyncMcpServerImportResult>>,
}

/// The result of an import.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SettingsSyncImportResult {
    /// Successful tasks.
    pub success_count: u64,
    /// Skipped tasks.
    pub skipped_count: u64,
    /// Failed tasks.
    pub failed_count: u64,
    /// One result per task.
    pub task_results: Vec<SettingsSyncTaskImportResult>,
}

/// Whether the first-run import prompt was handled.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct SettingsSyncFirstRunPromptState {
    /// Whether it was handled.
    pub handled: bool,
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn discovery_round_trips() {
        let value = json!({"agents": [{"agent": "codexCli", "discovered": true, "categories": [
            {"category": "mcpServers", "discoveredCount": 2, "importableCount": 1,
             "sourceRoots": [{"scope": "project", "path": "/p", "discoveredCount": 2,
                "importableCount": 1, "mcpServers": [{"name": "fs", "path": "/p/.mcp.json",
                "importable": false, "skipReason": "sameNameExists"}]}],
             "selectedByDefault": false}]}]});
        let typed: SettingsSyncDiscoveryResult =
            serde_json::from_value(value.clone()).expect("typed");
        assert_eq!(serde_json::to_value(&typed).expect("serializes"), value);
        assert_eq!(
            serde_json::to_value(SettingsSyncAgent::QodeCn).expect("serializes"),
            json!("qodeCn")
        );
    }
}
