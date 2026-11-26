//! Port of `apps/zcode-cli/packages/core/src/tool/path-policy.ts`: how a tool path resolves
//! against the working directory.

use serde_json::{Map, Value};
use zc_contracts::errors::index::{CoreErrorType, CreateCoreErrorOptions, create_core_error};

use crate::tool::path_normalization::{posix_is_absolute, posix_normalize, posix_resolve};
use crate::tool::types::ToolError;

/// What a path is resolved for.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ToolPathOperation {
    /// Reading.
    Read,
    /// Writing.
    Write,
    /// Executing.
    Execute,
}

impl ToolPathOperation {
    fn as_str(self) -> &'static str {
        match self {
            ToolPathOperation::Read => "read",
            ToolPathOperation::Write => "write",
            ToolPathOperation::Execute => "execute",
        }
    }
}

/// The inputs of a path resolution.
#[derive(Debug, Clone, Copy)]
pub struct ToolWorkspacePathOptions<'a> {
    /// The path the model gave.
    pub input_path: &'a str,
    /// The working directory (absolute).
    pub working_directory: &'a str,
    /// The workspace root (absolute).
    pub workspace_root: &'a str,
    /// What the path is for.
    pub operation: ToolPathOperation,
}

/// The absolute path of `input_path`. The current release intentionally does not block paths
/// outside the workspace root: subagents may need to inspect sibling repositories or external
/// files the user asked about.
pub fn resolve_workspace_path(options: ToolWorkspacePathOptions<'_>) -> Result<String, ToolError> {
    let working_directory =
        normalize_absolute_directory(options.working_directory, "workingDirectory")?;
    normalize_absolute_directory(options.workspace_root, "workspaceRoot")?;
    let requested = options.input_path;
    if requested.is_empty() {
        let mut context = Map::new();
        context.insert(
            "operation".to_string(),
            Value::from(options.operation.as_str()),
        );
        return Err(Box::new(create_core_error(
            CoreErrorType::ToolExecutionFailed,
            "Tool path must not be empty",
            Some(CreateCoreErrorOptions {
                context: Some(context),
                recoverable: Some(true),
                ..CreateCoreErrorOptions::default()
            }),
        )));
    }
    Ok(if posix_is_absolute(requested) {
        posix_normalize(requested)
    } else {
        posix_resolve(&working_directory, requested)
    })
}

/// The working directory of a call: the given `cwd` resolved like a path, else the context's
/// working directory.
pub fn resolve_tool_working_directory(
    input_cwd: Option<&str>,
    working_directory: &str,
    workspace_root: &str,
    operation: ToolPathOperation,
) -> Result<String, ToolError> {
    match input_cwd.filter(|cwd| !cwd.is_empty()) {
        None => {
            let normalized = normalize_absolute_directory(working_directory, "workingDirectory")?;
            normalize_absolute_directory(workspace_root, "workspaceRoot")?;
            Ok(normalized)
        }
        Some(cwd) => resolve_workspace_path(ToolWorkspacePathOptions {
            input_path: cwd,
            working_directory,
            workspace_root,
            operation,
        }),
    }
}

fn normalize_absolute_directory(value: &str, label: &str) -> Result<String, ToolError> {
    let normalized = posix_normalize(value);
    if !posix_is_absolute(&normalized) {
        let mut context = Map::new();
        context.insert(label.to_string(), Value::from(value));
        return Err(Box::new(create_core_error(
            CoreErrorType::ConfigurationError,
            &format!("{label} must be an absolute path for tool execution"),
            Some(CreateCoreErrorOptions {
                context: Some(context),
                recoverable: Some(false),
                ..CreateCoreErrorOptions::default()
            }),
        )));
    }
    Ok(normalized)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn resolve(input: &str) -> Result<String, ToolError> {
        resolve_workspace_path(ToolWorkspacePathOptions {
            input_path: input,
            working_directory: "/w/sub",
            workspace_root: "/w",
            operation: ToolPathOperation::Read,
        })
    }

    #[test]
    fn relative_paths_resolve_against_the_working_directory() {
        assert_eq!(resolve("a.txt").unwrap(), "/w/sub/a.txt");
        assert_eq!(resolve("../b").unwrap(), "/w/b");
        assert_eq!(resolve("/etc//hosts").unwrap(), "/etc/hosts");
        // Outside the workspace root is not blocked.
        assert_eq!(resolve("/outside/x").unwrap(), "/outside/x");
        assert_eq!(
            resolve("").unwrap_err().message,
            "Tool path must not be empty"
        );
    }

    #[test]
    fn the_directories_must_be_absolute() {
        let error = resolve_workspace_path(ToolWorkspacePathOptions {
            input_path: "a",
            working_directory: "rel",
            workspace_root: "/w",
            operation: ToolPathOperation::Write,
        })
        .unwrap_err();
        assert_eq!(error.type_, CoreErrorType::ConfigurationError);
        assert_eq!(
            error.message,
            "workingDirectory must be an absolute path for tool execution"
        );
        assert_eq!(
            resolve_tool_working_directory(None, "/w/sub/", "/w", ToolPathOperation::Execute)
                .unwrap(),
            "/w/sub/"
        );
        assert_eq!(
            resolve_tool_working_directory(Some("x"), "/w", "/w", ToolPathOperation::Execute)
                .unwrap(),
            "/w/x"
        );
    }
}
