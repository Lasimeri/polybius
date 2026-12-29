//! Port of `packages/services/src/git/config.ts` (132 lines): the limits of the Git service, the
//! environment of its commands, and the forms of a path inside a repository.
//!
//! Differences:
//! - The Windows part is not written, as in all of the port: the four places of `git.exe` (lines
//!   18 to 33) and the null device `NUL` (line 86).
//! - The environment is read through `zc_shared::port_env`, so `POLYBIUS_GIT_BINARY` is read where
//!   the original reads `ZCODE_GIT_BINARY`.
//!
//! Proven by the `git-*` rows and the row `constants` of lanes/t26/group_two_probe.out (node
//! 26.15.0; 24.14.0, which the original pins, is not measured).

use std::collections::BTreeMap;

use zc_json::number::is_js_whitespace;
use zc_shared::port_env;

pub const DEFAULT_GIT_DISCOVERY_TIMEOUT_MS: u64 = 3_000;
pub const DEFAULT_GIT_COMMAND_TIMEOUT_MS: u64 = 15_000;
/// A pre-push hook of the repository can hold `git push` for long (it may run the whole test
/// suite). The 15 s of the other commands would take an explicit push for a failure.
pub const DEFAULT_GIT_PUSH_TIMEOUT_MS: u64 = 10 * 60_000;
pub const DEFAULT_GIT_DIFF_TIMEOUT_MS: u64 = 20_000;
pub const DEFAULT_GIT_OUTPUT_BYTES: usize = 512 * 1024;
/// A pre-push hook can print a complete test log. The 512 KB of the other commands would end the
/// push before it is done, so the push alone has a wider limit.
pub const DEFAULT_GIT_PUSH_OUTPUT_BYTES: usize = 8 * 1024 * 1024;
pub const DEFAULT_GIT_DIFF_BYTES: usize = 1024 * 1024;
pub const GIT_UNTRACKED_STAT_MAX_BYTES: usize = 1024 * 1024;
pub const GIT_UNTRACKED_STAT_CHUNK_BYTES: usize = 64 * 1024;
pub const GIT_UNTRACKED_STAT_CONCURRENCY: usize = 4;

const GIT_LOCAL_ENV_VARS: [&str; 16] = [
    "GIT_ALTERNATE_OBJECT_DIRECTORIES",
    "GIT_COMMON_DIR",
    "GIT_CONFIG",
    "GIT_CONFIG_COUNT",
    "GIT_CONFIG_PARAMETERS",
    "GIT_DIR",
    "GIT_GRAFT_FILE",
    "GIT_IMPLICIT_WORK_TREE",
    "GIT_INDEX_FILE",
    "GIT_INTERNAL_SUPER_PREFIX",
    "GIT_NAMESPACE",
    "GIT_OBJECT_DIRECTORY",
    "GIT_PREFIX",
    "GIT_REPLACE_REF_BASE",
    "GIT_SHALLOW_FILE",
    "GIT_WORK_TREE",
];

/// What every command of the Git service is given, whatever the program's own environment says.
const GIT_COMMAND_ENV: [(&str, &str); 6] = [
    ("GIT_OPTIONAL_LOCKS", "0"),
    ("GIT_PAGER", "cat"),
    ("PAGER", "cat"),
    ("TERM", "dumb"),
    ("LC_ALL", "C"),
    ("LANG", "C"),
];

/// The programs to try as `git`, the configured one first.
pub fn get_git_binary_candidates() -> Vec<String> {
    git_binary_candidates(port_env::process_var("ZCODE_GIT_BINARY").as_deref())
}

fn git_binary_candidates(configured: Option<&str>) -> Vec<String> {
    configured
        .map(|binary| binary.trim_matches(is_js_whitespace))
        .filter(|binary| !binary.is_empty())
        .into_iter()
        .chain(["git"])
        .map(str::to_string)
        .collect()
}

/// The environment of a Git command.
pub fn get_git_command_env() -> BTreeMap<String, String> {
    git_command_env(port_env::process_env())
}

/// A pre-push hook hands its children the `GIT_DIR`, `GIT_WORK_TREE` and so on of its own
/// repository. Passed on, they would turn a command of the Git service to that repository. So the
/// local variables are removed first and the fixed ones laid over the rest: a command depends on
/// its explicit working directory alone.
fn git_command_env(mut env: BTreeMap<String, String>) -> BTreeMap<String, String> {
    for name in GIT_LOCAL_ENV_VARS {
        env.remove(name);
    }
    env.extend(GIT_COMMAND_ENV.map(|(name, value)| (name.to_string(), value.to_string())));
    env
}

/// The file that is always empty, as Git takes it for a missing side of a diff.
pub fn get_git_null_device_path() -> &'static str {
    "/dev/null"
}

/// `path` with `/` as its only separator.
pub fn normalize_git_path(path: &str) -> String {
    path.replace('\\', "/")
}

/// `/^\.?\//` removed: one leading `/` or `./`.
pub(crate) fn without_leading_root(path: &str) -> &str {
    path.strip_prefix("./")
        .or_else(|| path.strip_prefix('/'))
        .unwrap_or(path)
}

/// The place of a workspace inside its repository, `.` for the repository's root.
pub fn normalize_workspace_in_repo_path(path: &str) -> String {
    let path = normalize_git_path(path);
    let normalized = without_leading_root(&path).trim_end_matches('/');
    if normalized.is_empty() {
        ".".to_string()
    } else {
        normalized.to_string()
    }
}

/// Whether a path of the repository lies in the workspace.
pub fn is_path_in_workspace_scope(repo_relative_path: &str, workspace_in_repo_path: &str) -> bool {
    let path = normalize_git_path(repo_relative_path);
    let path = without_leading_root(&path);
    let workspace = normalize_workspace_in_repo_path(workspace_in_repo_path);
    workspace == "." || path == workspace || below(path, &workspace).is_some()
}

/// A path of the repository as seen from the workspace; one outside the workspace stays as it is.
pub fn to_workspace_relative_git_path(
    repo_relative_path: &str,
    workspace_in_repo_path: &str,
) -> String {
    let path = normalize_git_path(repo_relative_path);
    let path = without_leading_root(&path);
    let workspace = normalize_workspace_in_repo_path(workspace_in_repo_path);
    if workspace == "." {
        return path.to_string();
    }
    if path == workspace {
        return ".".to_string();
    }
    below(path, &workspace).unwrap_or(path).to_string()
}

/// The rest of `path` below the directory `parent`.
fn below<'a>(path: &'a str, parent: &str) -> Option<&'a str> {
    path.strip_prefix(parent)?.strip_prefix('/')
}

#[cfg(test)]
mod tests {
    use serde_json::{Value, json};

    use super::*;

    const RECORD: &str = include_str!("../../../../lanes/t26/group_two_probe.out");

    fn rows(kind: &str) -> Vec<Value> {
        let rows: Vec<Value> = RECORD
            .lines()
            .map(|line| serde_json::from_str::<Value>(line).expect("a row is JSON"))
            .filter(|row| row["kind"] == kind)
            .collect();
        assert!(!rows.is_empty(), "no row of kind {kind}");
        rows
    }

    fn text<'a>(row: &'a Value, field: &str) -> &'a str {
        row[field].as_str().expect("a text")
    }

    #[test]
    fn the_constants_are_those_of_the_original() {
        let rows = rows("constants");
        let row = rows.iter().find(|row| row["file"] == "git/config.ts");
        assert_eq!(
            row.expect("the row of this file")["values"],
            json!({
                "DEFAULT_GIT_DISCOVERY_TIMEOUT_MS": DEFAULT_GIT_DISCOVERY_TIMEOUT_MS,
                "DEFAULT_GIT_COMMAND_TIMEOUT_MS": DEFAULT_GIT_COMMAND_TIMEOUT_MS,
                "DEFAULT_GIT_PUSH_TIMEOUT_MS": DEFAULT_GIT_PUSH_TIMEOUT_MS,
                "DEFAULT_GIT_DIFF_TIMEOUT_MS": DEFAULT_GIT_DIFF_TIMEOUT_MS,
                "DEFAULT_GIT_OUTPUT_BYTES": DEFAULT_GIT_OUTPUT_BYTES,
                "DEFAULT_GIT_PUSH_OUTPUT_BYTES": DEFAULT_GIT_PUSH_OUTPUT_BYTES,
                "DEFAULT_GIT_DIFF_BYTES": DEFAULT_GIT_DIFF_BYTES,
                "GIT_UNTRACKED_STAT_MAX_BYTES": GIT_UNTRACKED_STAT_MAX_BYTES,
                "GIT_UNTRACKED_STAT_CHUNK_BYTES": GIT_UNTRACKED_STAT_CHUNK_BYTES,
                "GIT_UNTRACKED_STAT_CONCURRENCY": GIT_UNTRACKED_STAT_CONCURRENCY,
            })
        );
        assert_eq!(rows_null_device(), get_git_null_device_path());
    }

    fn rows_null_device() -> String {
        text(&rows("git-null-device")[0], "value").to_string()
    }

    #[test]
    fn paths_and_scopes_are_those_of_the_original() {
        let mut wrong = Vec::new();
        let mut check = |row: &Value, got: Value, expected: Value| {
            if got != expected {
                wrong.push(format!("{row}: {got}"));
            }
        };
        for row in rows("git-path") {
            let path = text(&row, "path");
            check(
                &row,
                json!([
                    normalize_git_path(path),
                    normalize_workspace_in_repo_path(path)
                ]),
                json!([row["git"], row["workspace"]]),
            );
        }
        for row in rows("git-scope") {
            let (path, workspace) = (text(&row, "path"), text(&row, "workspace"));
            check(
                &row,
                json!([
                    is_path_in_workspace_scope(path, workspace),
                    to_workspace_relative_git_path(path, workspace)
                ]),
                json!([row["inside"], row["relative"]]),
            );
        }
        let first = wrong.first();
        assert!(
            wrong.is_empty(),
            "{} wrong, the first: {first:?}",
            wrong.len()
        );
    }

    #[test]
    fn a_command_gets_the_environment_of_the_original() {
        for row in rows("git-env") {
            let env: BTreeMap<String, String> =
                serde_json::from_value(row["env"].clone()).expect("an environment");
            assert_eq!(json!(git_command_env(env)), row["result"]);
        }
    }

    #[test]
    fn the_configured_program_comes_first() {
        for row in rows("git-binary") {
            assert_eq!(
                json!(git_binary_candidates(row["binary"].as_str())),
                row["candidates"]
            );
        }
    }
}
