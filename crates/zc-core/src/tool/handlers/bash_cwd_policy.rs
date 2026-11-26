//! Port of `apps/zcode-cli/packages/core/src/tool/handlers/bash-cwd-policy.ts`: where the next
//! command starts after a Bash command changed directory. Inside the workspace the new
//! directory is kept; outside it the shell is put back and the model is told so.
//!
//! POSIX paths only, like the ported path helpers.

use zc_contracts::interfaces::execution_port::ExecutionStatus;

use crate::tool::path_normalization::{
    ToolPathPlatform, normalize_tool_path_for_comparison, posix_is_absolute, posix_relative,
};
use crate::tool::types::ToolRuntimeScope;

/// What the policy looks at.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BashCwdPolicyInput<'a> {
    /// The directory the shell ended in.
    pub resolved_cwd: Option<&'a str>,
    /// How the command ended.
    pub status: ExecutionStatus,
    /// Its exit code.
    pub exit_code: Option<i64>,
    /// The workspace root.
    pub workspace_root: &'a str,
    /// Main agent or subagent.
    pub runtime_scope: Option<ToolRuntimeScope>,
}

/// What the policy decides.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct BashCwdPolicyDecision {
    /// The working directory of the next call.
    pub next_working_directory: Option<String>,
    /// A line for the command's standard error.
    pub stderr_suffix: Option<String>,
}

/// Decides the next working directory. Only a successful command of the main agent moves it.
pub fn decide_bash_cwd_policy(input: BashCwdPolicyInput<'_>) -> BashCwdPolicyDecision {
    if input.status != ExecutionStatus::Completed || input.exit_code != Some(0) {
        return BashCwdPolicyDecision::default();
    }
    let Some(raw_cwd) = input.resolved_cwd.filter(|cwd| !cwd.is_empty()) else {
        return BashCwdPolicyDecision::default();
    };
    if input.runtime_scope.unwrap_or(ToolRuntimeScope::Main) != ToolRuntimeScope::Main {
        return BashCwdPolicyDecision::default();
    }

    let resolved_cwd = normalize_cwd_boundary(raw_cwd);
    let workspace_root = normalize_cwd_boundary(input.workspace_root);
    let mut equivalent_pairs = vec![(resolved_cwd.clone(), workspace_root.clone())];
    // The captured directory is a physical path (`pwd -P`); the session root may be a symlink.
    // Both forms are compared, so that a physical path inside the project is not taken for
    // having left it.
    if let (Some(real_cwd), Some(real_root)) = (
        realpath_cwd_boundary(raw_cwd),
        realpath_cwd_boundary(input.workspace_root),
    ) {
        equivalent_pairs.push((real_cwd, real_root));
    }

    if equivalent_pairs
        .iter()
        .any(|(child, parent)| is_inside_or_same_path(child, parent))
    {
        return BashCwdPolicyDecision {
            next_working_directory: Some(resolved_cwd),
            stderr_suffix: None,
        };
    }
    BashCwdPolicyDecision {
        stderr_suffix: Some(format!("Shell cwd was reset to {workspace_root}")),
        next_working_directory: Some(workspace_root),
    }
}

/// Puts the policy's line under what the command wrote to standard error.
pub fn append_bash_cwd_stderr_suffix(stderr: &str, suffix: Option<&str>) -> String {
    let Some(suffix) = suffix.filter(|suffix| !suffix.is_empty()) else {
        return stderr.to_string();
    };
    let without_trailing_newlines = stderr.trim_end_matches(['\r', '\n']);
    if without_trailing_newlines.is_empty() {
        return suffix.to_string();
    }
    format!("{without_trailing_newlines}\n{suffix}")
}

fn is_inside_or_same_path(child: &str, parent: &str) -> bool {
    let relative = posix_relative(parent, child);
    relative.is_empty()
        || !(relative == ".." || relative.starts_with("../") || posix_is_absolute(&relative))
}

fn normalize_cwd_boundary(value: &str) -> String {
    let normalized = normalize_tool_path_for_comparison(value, ToolPathPlatform::Posix);
    if let Some(rest) = normalized.strip_prefix("/private/var/") {
        return format!("/var/{rest}");
    }
    match normalized.strip_prefix("/private/tmp") {
        Some(rest) if rest.is_empty() || rest.starts_with('/') => format!("/tmp{rest}"),
        _ => normalized,
    }
}

fn realpath_cwd_boundary(value: &str) -> Option<String> {
    let real = std::fs::canonicalize(value).ok()?;
    Some(normalize_cwd_boundary(real.to_str()?))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn decide(
        status: ExecutionStatus,
        exit_code: Option<i64>,
        resolved_cwd: Option<&str>,
        workspace_root: &str,
        runtime_scope: Option<ToolRuntimeScope>,
    ) -> (Option<String>, Option<String>) {
        let decision = decide_bash_cwd_policy(BashCwdPolicyInput {
            resolved_cwd,
            status,
            exit_code,
            workspace_root,
            runtime_scope,
        });
        (decision.next_working_directory, decision.stderr_suffix)
    }

    fn some(text: &str) -> Option<String> {
        Some(text.to_string())
    }

    /// The original's answers (lanes/coord/bash_core_probe.ts).
    #[test]
    fn a_directory_inside_the_workspace_is_kept_and_one_outside_is_reset() {
        use ExecutionStatus::{Completed, Failed};
        assert_eq!(
            decide(Completed, Some(0), Some("/w/sub"), "/w", None),
            (some("/w/sub"), None)
        );
        assert_eq!(
            decide(Completed, Some(0), Some("/w"), "/w", None),
            (some("/w"), None)
        );
        assert_eq!(
            decide(Completed, Some(0), Some("/w/../x"), "/w", None),
            (some("/w"), some("Shell cwd was reset to /w"))
        );
        assert_eq!(
            decide(Completed, Some(0), Some("/other"), "/w/", None),
            (some("/w/"), some("Shell cwd was reset to /w/"))
        );
        assert_eq!(
            decide(Completed, Some(0), Some("/wx"), "/w", None),
            (some("/w"), some("Shell cwd was reset to /w"))
        );
        assert_eq!(
            decide(Completed, Some(1), Some("/other"), "/w", None),
            (None, None)
        );
        assert_eq!(
            decide(Failed, Some(0), Some("/other"), "/w", None),
            (None, None)
        );
        assert_eq!(decide(Completed, Some(0), None, "/w", None), (None, None));
        assert_eq!(
            decide(
                Completed,
                Some(0),
                Some("/other"),
                "/w",
                Some(ToolRuntimeScope::Subagent)
            ),
            (None, None)
        );
        assert_eq!(
            decide(Completed, Some(0), Some("/w/a//b/"), "/w", None),
            (some("/w/a/b/"), None)
        );
    }

    #[test]
    fn the_policy_line_goes_under_the_command_s_own_errors() {
        let rows = [
            ("", None, ""),
            ("err\n", None, "err\n"),
            ("", Some("S"), "S"),
            ("err\r\n\n", Some("S"), "err\nS"),
            ("err", Some("S"), "err\nS"),
            ("\n\n", Some("S"), "S"),
            ("a\nb\n", Some(""), "a\nb\n"),
        ];
        for (stderr, suffix, expected) in rows {
            assert_eq!(
                append_bash_cwd_stderr_suffix(stderr, suffix),
                expected,
                "{stderr:?}"
            );
        }
    }
}
