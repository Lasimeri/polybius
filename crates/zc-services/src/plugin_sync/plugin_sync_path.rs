//! Port of `packages/services/src/plugin-sync/pluginSyncPath.ts` (43 lines): which paths a plugin's
//! sync may write, always relative and always below its target.
//!
//! The error quotes the path, as the original's does: it is a path inside a plugin and no secret.
//!
//! Difference: [`resolve_plugin_sync_path_within`] takes the working directory as an argument, as
//! `zc_libs::posix_path` does; the original asks the process.
//!
//! Proven by the 35 `sync-normalize` and 199 `sync-within` rows of lanes/t26/group_d_probe.out
//! (node 26.15.0; 24.14.0, which the original pins, is not measured).

use std::fmt;

use zc_libs::posix_path;

/// A path that a plugin's sync must not write.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UnsafePluginSyncPathError {
    /// What the caller calls such a path.
    pub label: String,
    /// The path as it was handed in.
    pub path: String,
}

impl fmt::Display for UnsafePluginSyncPathError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}: {}", self.label, self.path)
    }
}

impl std::error::Error for UnsafePluginSyncPathError {}

fn unsafe_path(path: &str, label: Option<&str>) -> UnsafePluginSyncPathError {
    UnsafePluginSyncPathError {
        label: label.unwrap_or("unsafe plugin sync path").to_owned(),
        path: path.to_owned(),
    }
}

/// The path without slashes at its end; an error for a path that is absolute, holds a backslash, a
/// drive letter or an empty, `.` or `..` part.
pub fn normalize_plugin_sync_relative_path(
    path: &str,
    unsafe_path_label: Option<&str>,
) -> Result<String, UnsafePluginSyncPathError> {
    let slashed = path.replace('\\', "/");
    let normalized = slashed.trim_matches('/');
    let mut chars = path.chars();
    let has_drive =
        chars.next().is_some_and(|ch| ch.is_ascii_alphabetic()) && chars.next() == Some(':');
    if normalized.is_empty()
        || posix_path::is_absolute(path)
        || path.contains('\\')
        || has_drive
        || normalized
            .split('/')
            .any(|part| matches!(part, "" | "." | ".."))
    {
        return Err(unsafe_path(path, unsafe_path_label));
    }
    Ok(normalized.to_owned())
}

/// The absolute place of `path` below `target_root`.
pub fn resolve_plugin_sync_path_within(
    cwd: &str,
    target_root: &str,
    path: &str,
    unsafe_path_label: Option<&str>,
) -> Result<String, UnsafePluginSyncPathError> {
    let root = posix_path::resolve(cwd, &[target_root]);
    let normalized = normalize_plugin_sync_relative_path(path, unsafe_path_label)?;
    let mut parts = vec![root.as_str()];
    parts.extend(normalized.split('/'));
    let target = posix_path::resolve(cwd, &parts);
    let relative = posix_path::relative(cwd, &root, &target);
    if relative.is_empty()
        || relative == ".."
        || relative.starts_with("../")
        || posix_path::is_absolute(&relative)
    {
        return Err(unsafe_path(path, unsafe_path_label));
    }
    Ok(target)
}

#[cfg(test)]
mod tests {
    use serde_json::Value;

    use super::*;

    fn rows(kind: &str) -> Vec<Value> {
        include_str!("../../../../lanes/t26/group_d_probe.out")
            .lines()
            .map(|line| serde_json::from_str::<Value>(line).expect("a row"))
            .filter(|row| row["kind"] == kind)
            .collect()
    }

    fn check(row: &Value, answer: Result<String, UnsafePluginSyncPathError>) {
        match answer {
            Ok(answer) => assert_eq!(row["answer"], answer.as_str(), "{row}"),
            Err(error) => assert_eq!(row["error"], error.to_string().as_str(), "{row}"),
        }
    }

    #[test]
    fn a_path_is_normalized_as_the_rows_say() {
        let rows = rows("sync-normalize");
        assert_eq!(rows.len(), 35);
        for row in &rows {
            let path = row["path"].as_str().expect("a path");
            check(
                row,
                normalize_plugin_sync_relative_path(path, row["label"].as_str()),
            );
        }
    }

    #[test]
    fn a_path_is_resolved_below_its_root_as_the_rows_say() {
        let rows = rows("sync-within");
        assert_eq!(rows.len(), 199);
        for row in &rows {
            let root = row["root"].as_str().expect("a root");
            let path = row["path"].as_str().expect("a path");
            let label = row["label"].as_str();
            check(
                row,
                resolve_plugin_sync_path_within("/cwd", root, path, label),
            );
        }
    }
}
