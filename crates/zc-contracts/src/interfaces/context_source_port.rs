//! Port of `apps/zcode-cli/packages/contracts/src/interfaces/context-source.port.ts`: the
//! host and workspace context boundary.
//!
//! `ContextSourceResolveOptions.signal` is the `cancel` parameter of
//! [`ContextSourcePort::resolve_context_sources`]; the options keep `context`. String records
//! (`scripts`) are JSON maps whose values are strings, in insertion order.

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use zc_rt::CancelToken;

use super::session_port::PortError;
use crate::tracing::tracer::{ExecutionContext, TraceContext};

/// `"clean" | "dirty" | "not_repo"`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum GitStatus {
    /// `"clean"`
    #[serde(rename = "clean")]
    Clean,
    /// `"dirty"`
    #[serde(rename = "dirty")]
    Dirty,
    /// `"not_repo"`
    #[serde(rename = "not_repo")]
    NotRepo,
}

/// Facts about the environment the agent runs in.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct EnvInfo {
    pub cwd: String,
    pub platform: String,
    pub shell: String,
    pub os_version: String,
    pub node_version: String,
    // The execution model is not an environment fact; only the Model of the current model step
    // can provide it, when the prompt is rendered.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub is_git_repository: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub git_branch: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub git_main_branch: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub git_user: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub git_status: Option<GitStatus>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub git_status_lines: Option<Vec<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub recent_commits: Option<Vec<String>>,
}

/// Where and how much of the user's instruction files to read.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UserInstructionsOptions {
    pub working_directory: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub project_root: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub priority_files: Option<Vec<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_bytes: Option<i64>,
}

/// `"user" | "workspace"`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum UserInstructionSourceScope {
    /// `"user"`
    #[serde(rename = "user")]
    User,
    /// `"workspace"`
    #[serde(rename = "workspace")]
    Workspace,
}

/// One instruction file that was read.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ResolvedUserInstructionSource {
    pub scope: UserInstructionSourceScope,
    pub file_path: String,
    pub file_name: String,
    pub content: String,
    pub bytes_read: i64,
    pub size_bytes: i64,
    pub truncated: bool,
}

/// The user's instructions, merged from their sources.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ResolvedUserInstructions {
    pub file_path: String,
    pub file_name: String,
    pub content: String,
    pub bytes_read: i64,
    pub size_bytes: i64,
    pub truncated: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sources: Option<Vec<ResolvedUserInstructionSource>>,
}

/// `"node" | "python" | "rust" | "go" | "java" | "unknown"`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum ProjectType {
    /// `"node"`
    #[serde(rename = "node")]
    Node,
    /// `"python"`
    #[serde(rename = "python")]
    Python,
    /// `"rust"`
    #[serde(rename = "rust")]
    Rust,
    /// `"go"`
    #[serde(rename = "go")]
    Go,
    /// `"java"`
    #[serde(rename = "java")]
    Java,
    /// `"unknown"`
    #[serde(rename = "unknown")]
    Unknown,
}

/// `"npm" | "yarn" | "pnpm" | "bun"`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum PackageManager {
    /// `"npm"`
    #[serde(rename = "npm")]
    Npm,
    /// `"yarn"`
    #[serde(rename = "yarn")]
    Yarn,
    /// `"pnpm"`
    #[serde(rename = "pnpm")]
    Pnpm,
    /// `"bun"`
    #[serde(rename = "bun")]
    Bun,
}

/// What kind of project the working directory is.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProjectContext {
    #[serde(rename = "type")]
    pub type_: ProjectType,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub package_manager: Option<PackageManager>,
    /// Script name -> command.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub scripts: Option<Map<String, Value>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub build_files: Option<Vec<String>>,
}

/// What [`ContextSourcePort::resolve_context_sources`] resolves.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ContextSourceRequest {
    pub working_directory: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub current_date: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub effective_shell_display_name: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub env_info: Option<EnvInfo>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub user_instructions: Option<UserInstructionsOptions>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub project_context: Option<ProjectContext>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub trace: Option<TraceContext>,
}

/// A problem met while resolving the context.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ContextSourceDiagnostic {
    pub code: String,
    pub message: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub path: Option<String>,
}

/// The resolved context.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ContextSourceSnapshot {
    pub working_directory: String,
    pub env_info: EnvInfo,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub current_date: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub user_instructions: Option<ResolvedUserInstructions>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub project_context: Option<ProjectContext>,
    pub diagnostics: Vec<ContextSourceDiagnostic>,
}

/// The `options` of [`ContextSourcePort::resolve_context_sources`].
#[derive(Clone, Default)]
pub struct ContextSourceResolveOptions {
    pub context: Option<ExecutionContext>,
}

/// The host and workspace context boundary.
pub trait ContextSourcePort: Send + Sync {
    fn resolve_context_sources(
        &self,
        request: &ContextSourceRequest,
        options: &ContextSourceResolveOptions,
        cancel: &CancelToken,
    ) -> Result<ContextSourceSnapshot, PortError>;
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn project_context_crosses_json_with_type_and_scripts_in_order() {
        let value = json!({
            "type": "node",
            "packageManager": "pnpm",
            "scripts": { "test": "vitest", "build": "tsc" },
            "buildFiles": ["package.json"]
        });
        let context: ProjectContext = serde_json::from_value(value.clone()).expect("reads");
        assert_eq!(context.type_, ProjectType::Node);
        assert_eq!(
            serde_json::to_string(&context).expect("writes"),
            serde_json::to_string(&value).expect("writes")
        );
    }
}
