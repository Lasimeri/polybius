//! Port of `apps/zcode-cli/packages/core/src/memory/memory-file-path.ts` (84 lines): whether a
//! path a tool names lies inside the memory directory, and whether it avoids the segments that
//! must never be written as memory (VCS internals, editor and agent configuration).
//!
//! Differences from the original:
//! - The anonymous input object is [`ResolveContainedMemoryFilePathInput`] (also
//!   `ResolveSafeMemoryFilePathInput`); `resolveWorkspacePath` can throw, so both resolvers
//!   return `Result<Option<String>, ToolError>`.
//! - `relative` and `isAbsolute` of `node:path` are the POSIX ones of
//!   `tool::path_normalization`.
//! - `split(/[\\/]+/u)` splits on every single separator: the empty segments a run of
//!   separators leaves can never be sensitive, so the answer is the same.
//!
//! Every expected value in the tests is pinned by `lanes/t8/step6_probe.ts`.

use crate::tool::path_normalization::{posix_is_absolute, posix_relative};
use crate::tool::path_policy::{
    ToolPathOperation, ToolWorkspacePathOptions, resolve_workspace_path,
};
use crate::tool::types::ToolError;

/// `SENSITIVE_MEMORY_PATH_SEGMENTS`, with this program's project directory name beside the
/// original's (ruling R-ROOT-1).
const SENSITIVE_MEMORY_PATH_SEGMENTS: [&str; 21] = [
    ".git",
    "hooks",
    ".husky",
    ".githooks",
    "node_modules",
    ".vscode",
    ".idea",
    "head",
    "config",
    "objects",
    "refs",
    ".claude",
    zc_shared::project_names::ORIGINAL_PROJECT_DIR_NAME,
    zc_shared::project_names::PROJECT_DIR_NAME,
    "skills",
    "commands",
    "agents",
    ".cargo",
    ".devcontainer",
    ".yarn",
    ".mvn",
];

/// The input of [`resolve_contained_memory_file_path`] and [`resolve_safe_memory_file_path`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ResolveContainedMemoryFilePathInput<'a> {
    /// `filePath`
    pub file_path: &'a str,
    /// `rootDir`
    pub root_dir: &'a str,
    /// `workingDirectory`
    pub working_directory: &'a str,
    /// `workspaceRoot`
    pub workspace_root: &'a str,
}

/// The input of [`resolve_safe_memory_file_path`].
pub type ResolveSafeMemoryFilePathInput<'a> = ResolveContainedMemoryFilePathInput<'a>;

/// `resolveContainedMemoryFilePath`: the resolved path when it lies inside `root_dir`.
pub fn resolve_contained_memory_file_path(
    input: ResolveContainedMemoryFilePathInput<'_>,
) -> Result<Option<String>, ToolError> {
    let resolved_path = resolve_workspace_path(ToolWorkspacePathOptions {
        input_path: input.file_path,
        operation: ToolPathOperation::Write,
        working_directory: input.working_directory,
        workspace_root: input.workspace_root,
    })?;
    let relative_path = posix_relative(input.root_dir, &resolved_path);
    Ok(is_contained_relative_path(&relative_path).then_some(resolved_path))
}

/// `resolveSafeMemoryFilePath`: the contained path when none of its segments is sensitive.
pub fn resolve_safe_memory_file_path(
    input: ResolveSafeMemoryFilePathInput<'_>,
) -> Result<Option<String>, ToolError> {
    let Some(resolved_path) = resolve_contained_memory_file_path(input)? else {
        return Ok(None);
    };
    let relative_path = memory_file_relative_path(input.root_dir, &resolved_path);
    Ok(match relative_path {
        Some(relative_path) if !contains_sensitive_memory_path_segment(&relative_path) => {
            Some(resolved_path)
        }
        _ => None,
    })
}

/// `memoryFileRelativePath`: `file_path` relative to `root_dir` when it lies inside it.
pub fn memory_file_relative_path(root_dir: &str, file_path: &str) -> Option<String> {
    let relative_path = posix_relative(root_dir, file_path);
    is_contained_relative_path(&relative_path).then_some(relative_path)
}

/// `containsSensitiveMemoryPathSegment`.
pub fn contains_sensitive_memory_path_segment(relative_path: &str) -> bool {
    relative_path.split(['/', '\\']).any(|segment| {
        SENSITIVE_MEMORY_PATH_SEGMENTS.contains(&normalize_sensitive_segment(segment).as_str())
    })
}

fn is_contained_relative_path(relative_path: &str) -> bool {
    !relative_path.is_empty()
        && relative_path != ".."
        && !relative_path.starts_with("../")
        && !relative_path.starts_with("..\\")
        && !posix_is_absolute(relative_path)
}

fn normalize_sensitive_segment(segment: &str) -> String {
    let without_controls: String = segment
        .to_lowercase()
        .chars()
        .filter(|character| {
            !matches!(
                character,
                '\u{200c}'..='\u{200f}'
                    | '\u{202a}'..='\u{202e}'
                    | '\u{206a}'..='\u{206f}'
                    | '\u{feff}'
            )
        })
        .collect();
    without_controls
        .split(':')
        .next()
        .unwrap_or_default()
        .trim_end_matches(['.', ' '])
        .to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn input(file_path: &str) -> ResolveContainedMemoryFilePathInput<'_> {
        ResolveContainedMemoryFilePathInput {
            file_path,
            root_dir: "/w/.mem",
            working_directory: "/w",
            workspace_root: "/w",
        }
    }

    // Each row: what the original returned (lanes/t8/step6_probe.ts): the file path, then the
    // contained and the safe answer.
    #[test]
    fn contained_and_safe_paths_equal_the_original() {
        let cases = [
            ("/w/.mem/a.md", Some("/w/.mem/a.md"), Some("/w/.mem/a.md")),
            (
                ".mem/b/c.md",
                Some("/w/.mem/b/c.md"),
                Some("/w/.mem/b/c.md"),
            ),
            ("/w/.mem", None, None),
            ("/w/other/x.md", None, None),
            ("/w/.mem/../x.md", None, None),
            ("/w/.mem/.git/x.md", Some("/w/.mem/.git/x.md"), None),
            ("/w/.mem/skills/s.md", Some("/w/.mem/skills/s.md"), None),
            ("/w/.mem/Config. /x.md", Some("/w/.mem/Config. /x.md"), None),
            ("/w/.mem/x/HEAD", Some("/w/.mem/x/HEAD"), None),
            ("/elsewhere/.mem/a.md", None, None),
        ];
        for (file_path, contained, safe) in cases {
            let actual_contained = resolve_contained_memory_file_path(input(file_path))
                .expect("the probe's paths resolve");
            assert_eq!(
                actual_contained.as_deref(),
                contained,
                "contained {file_path}"
            );
            let actual_safe =
                resolve_safe_memory_file_path(input(file_path)).expect("the probe's paths resolve");
            assert_eq!(actual_safe.as_deref(), safe, "safe {file_path}");
        }
    }

    #[test]
    fn relative_paths_and_sensitive_segments_equal_the_original() {
        let relative_cases = [
            ("/m", "/m/a.md", Some("a.md")),
            ("/m", "/m", None),
            ("/m", "/n/a.md", None),
            ("/m", "/m/../m/a", Some("a")),
            ("/m/", "/m/x/y", Some("x/y")),
        ];
        for (root_dir, file_path, expected) in relative_cases {
            assert_eq!(
                memory_file_relative_path(root_dir, file_path).as_deref(),
                expected,
                "{root_dir} {file_path}"
            );
        }

        let sensitive_cases = [
            ("a/.git/x", true),
            ("a/HEAD", true),
            ("notes/config.md", false),
            ("Config. /x", true),
            ("skills:stream/x", true),
            ("a\\b\\.Git", true),
            ("ob\u{200c}jects/x", true),
            ("x/\u{feff}.vscode", true),
            ("agents..", true),
            ("plain/notes.md", false),
            ("a//b", false),
            ("", false),
        ];
        for (relative_path, expected) in sensitive_cases {
            assert_eq!(
                contains_sensitive_memory_path_segment(relative_path),
                expected,
                "{relative_path:?}"
            );
        }
    }
}
