//! Port of `packages/services/src/skill-sync/skillSyncPath.ts` (43 lines): which paths a skill's
//! sync may write, always relative and always below its target.
//!
//! The original writes the rules of its plugin-sync/pluginSyncPath.ts here a second time, with a
//! label of its own; so does the port. The error quotes the path, as the original's does: it is a
//! path inside a skill and no secret.
//!
//! Difference: [`resolve_skill_sync_path_within`] takes the working directory as an argument, as
//! `zc_libs::posix_path` does; the original asks the process.
//!
//! Proven by the 34 `sync-normalize` and 194 `sync-within` rows of lanes/t26/group_e_probe.out
//! (node 26.15.0; 24.14.0, which the original pins, is not measured).

use std::fmt;

/// A path that a skill's sync must not write.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UnsafeSkillSyncPathError {
    /// What the caller calls such a path.
    pub label: String,
    /// The path as it was handed in.
    pub path: String,
}

impl fmt::Display for UnsafeSkillSyncPathError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}: {}", self.label, self.path)
    }
}

impl std::error::Error for UnsafeSkillSyncPathError {}

fn unsafe_path(path: &str, label: Option<&str>) -> UnsafeSkillSyncPathError {
    UnsafeSkillSyncPathError {
        label: label.unwrap_or("unsafe skill sync path").to_owned(),
        path: path.to_owned(),
    }
}

/// The path without slashes at its end; an error for a path that is absolute, holds a backslash, a
/// drive letter or an empty, `.` or `..` part.
pub fn normalize_skill_sync_relative_path(
    path: &str,
    unsafe_path_label: Option<&str>,
) -> Result<String, UnsafeSkillSyncPathError> {
    let slashed = path.replace('\\', "/");
    let normalized = slashed.trim_matches('/');
    let mut chars = path.chars();
    let has_drive =
        chars.next().is_some_and(|ch| ch.is_ascii_alphabetic()) && chars.next() == Some(':');
    if normalized.is_empty()
        || zc_libs::posix_path::is_absolute(path)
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
pub fn resolve_skill_sync_path_within(
    cwd: &str,
    target_root: &str,
    path: &str,
    unsafe_path_label: Option<&str>,
) -> Result<String, UnsafeSkillSyncPathError> {
    use zc_libs::posix_path::{is_absolute, relative, resolve};

    let root = resolve(cwd, &[target_root]);
    let normalized = normalize_skill_sync_relative_path(path, unsafe_path_label)?;
    let mut parts = vec![root.as_str()];
    parts.extend(normalized.split('/'));
    let target = resolve(cwd, &parts);
    let from_root = relative(cwd, &root, &target);
    if from_root.is_empty()
        || from_root == ".."
        || from_root.starts_with("../")
        || is_absolute(&from_root)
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
        include_str!("../../../../lanes/t26/group_e_probe.out")
            .lines()
            .map(|line| serde_json::from_str::<Value>(line).expect("a row"))
            .filter(|row| row["kind"] == kind)
            .collect()
    }

    fn check(row: &Value, answer: Result<String, UnsafeSkillSyncPathError>) {
        match answer {
            Ok(answer) => assert_eq!(row["answer"], answer.as_str(), "{row}"),
            Err(error) => assert_eq!(row["error"], error.to_string().as_str(), "{row}"),
        }
    }

    #[test]
    fn a_path_is_normalized_as_the_rows_say() {
        let rows = rows("sync-normalize");
        assert_eq!(rows.len(), 34);
        for row in &rows {
            let path = row["path"].as_str().expect("a path");
            let label = row["label"].as_str();
            check(row, normalize_skill_sync_relative_path(path, label));
        }
    }

    #[test]
    fn a_path_is_resolved_below_its_root_as_the_rows_say() {
        let rows = rows("sync-within");
        assert_eq!(rows.len(), 194);
        for row in &rows {
            let root = row["root"].as_str().expect("a root");
            let path = row["path"].as_str().expect("a path");
            let label = row["label"].as_str();
            check(
                row,
                resolve_skill_sync_path_within("/cwd", root, path, label),
            );
        }
    }
}
