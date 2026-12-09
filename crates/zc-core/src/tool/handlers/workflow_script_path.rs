//! Port of `apps/zcode-cli/packages/core/src/tool/handlers/workflow-script-path.ts` (32 lines):
//! `describeWorkflowScriptPath`, the model-facing form of a script file's absolute path: the
//! workspace-relative path under the session working directory, the absolute path otherwise.
//!
//! Differences: `path.relative` / `path.isAbsolute` are the POSIX ports of
//! `crate::tool::path_normalization`.

use crate::tool::path_normalization::{posix_is_absolute, posix_relative};

/// `describeWorkflowScriptPath(absolutePath, cwd)`.
pub fn describe_workflow_script_path(absolute_path: &str, cwd: Option<&str>) -> String {
    let cwd = match cwd {
        None | Some("") => return absolute_path.to_string(),
        Some(cwd) => cwd,
    };
    let relative = posix_relative(cwd, absolute_path);
    if relative.is_empty() || relative.starts_with("..") || posix_is_absolute(&relative) {
        return absolute_path.to_string();
    }
    relative
}

#[cfg(test)]
mod tests {
    use super::*;

    /// lanes/t14/shared_probe.ts (script path block).
    #[test]
    fn describes_as_the_original() {
        assert_eq!(
            describe_workflow_script_path("/w/a/b.dwf.ts", Some("/w")),
            "a/b.dwf.ts"
        );
        assert_eq!(
            describe_workflow_script_path("/x/b.dwf.ts", Some("/w")),
            "/x/b.dwf.ts"
        );
        assert_eq!(describe_workflow_script_path("/w", Some("/w")), "/w");
        assert_eq!(describe_workflow_script_path("/w/a", None), "/w/a");
    }
}
