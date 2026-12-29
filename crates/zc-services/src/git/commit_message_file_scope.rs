//! Port of `packages/services/src/git/commitMessageFileScope.ts` (97 lines): which changed files a
//! commit message speaks of, when the paths that the current session touched are known.
//!
//! It reads text alone: it starts no git and asks no file system.
//!
//! NO DEBUG: [`CommitMessageFileFilter`] holds the paths of a user's session.
//!
//! Difference: node's `relative` asks the process for its working directory where the repository or
//! the workspace is no absolute path; here it is [`CommitMessageFileFilter::cwd`].
//!
//! Kept from the original: a path is compared as it was given and, when it is absolute, also
//! relative to the repository and to the workspace; a path that names a directory keeps no file
//! below it.
//!
//! Proven by the 228 `scope` rows of lanes/t26/group_n_probe.out, 38 lists of paths in 6 places
//! over the 23 files of its `files` row (node 26.15.0; 24.14.0, which the original pins, is not
//! measured).

use std::collections::HashSet;

use zc_json::number::is_js_whitespace;
use zc_libs::posix_path::{is_absolute, relative};
use zc_shared::git::GitFileChange;

use super::config::{normalize_git_path, normalize_workspace_in_repo_path, without_leading_root};

/// What the files are chosen by.
pub struct CommitMessageFileFilter<'a> {
    /// The changed files.
    pub files: &'a [GitFileChange],
    /// The workspace's directory.
    pub workspace_path: &'a str,
    /// The repository's directory.
    pub repo_root: &'a str,
    /// The workspace's place in the repository.
    pub workspace_in_repo_path: &'a str,
    /// The paths that the current session touched.
    pub current_session_file_paths: Option<&'a [String]>,
    /// The working directory of the process, absolute.
    pub cwd: &'a str,
}

/// The form in which two paths are compared.
fn normalize_scope_path(path: &str) -> String {
    let path = normalize_git_path(path.trim_matches(is_js_whitespace));
    without_leading_root(&path).trim_end_matches('/').to_owned()
}

/// Whether a relative path stays inside the directory that it starts from, and is not that
/// directory itself.
fn is_relative_path_inside_scope(path: &str) -> bool {
    let path = normalize_git_path(path);
    !path.is_empty() && path != ".." && !path.starts_with("../") && !is_absolute(&path)
}

fn add_candidate(scope: &mut HashSet<String>, path: &str) {
    let path = normalize_scope_path(path);
    if !path.is_empty() {
        scope.insert(path);
    }
}

/// The paths that keep a file; None where the session names no path, and every file is kept.
fn build_scope(params: &CommitMessageFileFilter<'_>) -> Option<HashSet<String>> {
    let workspace = normalize_workspace_in_repo_path(params.workspace_in_repo_path);
    let mut scope = HashSet::new();
    for path in params.current_session_file_paths? {
        let path = path.trim_matches(is_js_whitespace);
        if path.is_empty() {
            continue;
        }
        add_candidate(&mut scope, path);
        if is_absolute(path) {
            for directory in [params.repo_root, params.workspace_path] {
                let inside = relative(params.cwd, directory, path);
                if is_relative_path_inside_scope(&inside) {
                    add_candidate(&mut scope, &inside);
                }
            }
            continue;
        }
        let path = normalize_scope_path(path);
        if workspace != "." && !path.starts_with(&format!("{workspace}/")) {
            add_candidate(&mut scope, &format!("{workspace}/{path}"));
        }
    }
    (!scope.is_empty()).then_some(scope)
}

/// The files that the current session touched; all of them where it names none.
pub fn filter_commit_message_files_by_current_session(
    params: &CommitMessageFileFilter<'_>,
) -> Vec<GitFileChange> {
    let Some(scope) = build_scope(params) else {
        return params.files.to_vec();
    };
    let is_in_scope = |file: &&GitFileChange| {
        [
            &file.path,
            &file.repo_relative_path,
            &file.workspace_relative_path,
        ]
        .into_iter()
        .any(|path| scope.contains(&normalize_scope_path(path)))
    };
    params.files.iter().filter(is_in_scope).cloned().collect()
}

#[cfg(test)]
mod tests {
    use serde_json::{Value, json};

    use super::*;

    const RECORD: &str = include_str!("../../../../lanes/t26/group_n_probe.out");

    /// The files of the record; `added` carries the number of each.
    fn files(row: &Value) -> Vec<GitFileChange> {
        let files = row["files"].as_array().expect("a list of files");
        let change = |(at, paths): (usize, &Value)| {
            serde_json::from_value(json!({
                "path": paths[0], "repoRelativePath": paths[1], "workspaceRelativePath": paths[2],
                "kind": "modified", "section": "unstaged", "added": at, "removed": 0,
                "isStaged": false, "isUntracked": false, "isConflicted": false,
            }))
            .expect("a changed file")
        };
        files.iter().enumerate().map(change).collect()
    }

    #[test]
    fn the_files_of_a_session_are_the_originals() {
        let rows: Vec<Value> = RECORD
            .lines()
            .map(|line| serde_json::from_str(line).expect("a row is JSON"))
            .collect();
        let shared = rows
            .iter()
            .find(|row| row["kind"] == "files")
            .expect("a row of files");
        let files = files(shared);
        let mut count = 0;
        let mut wrong = Vec::new();
        for (number, row) in rows.iter().enumerate() {
            if row["kind"] != "scope" {
                continue;
            }
            count += 1;
            let place = &shared["places"][row["place"].as_str().expect("a place")];
            let text = |key: &str| place[key].as_str().expect("a path");
            let paths: Option<Vec<String>> = row
                .get("paths")
                .map(|paths| serde_json::from_value(paths.clone()).expect("a list of paths"));
            let kept: Vec<u64> =
                filter_commit_message_files_by_current_session(&CommitMessageFileFilter {
                    files: &files,
                    workspace_path: text("workspacePath"),
                    repo_root: text("repoRoot"),
                    workspace_in_repo_path: text("workspaceInRepoPath"),
                    current_session_file_paths: paths.as_deref(),
                    cwd: "/cwd",
                })
                .iter()
                .map(|file| file.added)
                .collect();
            if json!(kept) != row["kept"] {
                wrong.push(number + 1);
            }
        }
        assert_eq!(count, 228);
        assert!(wrong.is_empty(), "rows of the record: {wrong:?}");
    }
}
