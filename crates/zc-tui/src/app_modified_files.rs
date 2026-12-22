//! Port of `apps/zcode-cli/packages/tui/src/app-modified-files.ts`: the session's modified files
//! (path with added and removed line counts) read from file diff tool results.

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use crate::app_tool_path_display::format_tool_file_path;
use crate::state::{as_record, number_field, record_field, string_field};

const FILE_DIFF_DISPLAY_KIND: &str = "file_diff";
const FILE_DIFFS_DISPLAY_KIND: &str = "file_diffs";
const MAX_SESSION_MODIFIED_FILES: usize = 100;

/// One modified file.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ModifiedFileStat {
    /// Lines added.
    pub additions: i64,
    /// Lines removed.
    pub deletions: i64,
    /// The display path.
    pub file_path: String,
}

/// The files a tool result's `file_diff` or `file_diffs` display changed (none for any other
/// result).
pub fn modified_file_stats_from_tool_result_payload(
    payload: &Map<String, Value>,
    workspace_directory: Option<&str>,
) -> Vec<ModifiedFileStat> {
    let result = record_field(payload, "result");
    let display = record_field(result, "display");
    let kind = string_field(display, "kind");

    if kind == Some(FILE_DIFF_DISPLAY_KIND) {
        return compact_stats(vec![modified_file_stat_from_display(
            display,
            workspace_directory,
        )]);
    }

    if kind == Some(FILE_DIFFS_DISPLAY_KIND) {
        let files = display
            .get("files")
            .and_then(Value::as_array)
            .map(Vec::as_slice)
            .unwrap_or_default();
        return compact_stats(
            files
                .iter()
                .map(|file| modified_file_stat_from_display(as_record(file), workspace_directory))
                .collect(),
        );
    }

    Vec::new()
}

/// `current` with each of `incoming` added to its file's counts and moved to the front, at most
/// 100 files.
pub fn apply_modified_file_stats(
    current: &[ModifiedFileStat],
    incoming: &[ModifiedFileStat],
) -> Vec<ModifiedFileStat> {
    let mut next = current.to_vec();
    for stat in incoming {
        next = upsert_modified_file_stat(&next, stat);
    }
    next.truncate(MAX_SESSION_MODIFIED_FILES);
    next
}

fn upsert_modified_file_stat(
    current: &[ModifiedFileStat],
    incoming: &ModifiedFileStat,
) -> Vec<ModifiedFileStat> {
    let existing = current
        .iter()
        .find(|stat| stat.file_path == incoming.file_path);
    let updated = ModifiedFileStat {
        additions: existing.map_or(0, |stat| stat.additions) + incoming.additions,
        deletions: existing.map_or(0, |stat| stat.deletions) + incoming.deletions,
        file_path: incoming.file_path.clone(),
    };
    let mut next = vec![updated];
    next.extend(
        current
            .iter()
            .filter(|stat| stat.file_path != incoming.file_path)
            .cloned(),
    );
    next
}

fn modified_file_stat_from_display(
    display: &Map<String, Value>,
    workspace_directory: Option<&str>,
) -> Option<ModifiedFileStat> {
    let raw_path = string_field(display, "filePath");
    let file_path = format_tool_file_path(raw_path, workspace_directory)?;
    Some(ModifiedFileStat {
        additions: non_negative_count(number_field(display, "additions")),
        deletions: non_negative_count(number_field(display, "deletions")),
        file_path,
    })
}

/// `Math.floor` of a count; absent or negative is 0.
fn non_negative_count(value: Option<f64>) -> i64 {
    match value {
        Some(value) if value >= 0.0 => value.floor() as i64,
        _ => 0,
    }
}

fn compact_stats(stats: Vec<Option<ModifiedFileStat>>) -> Vec<ModifiedFileStat> {
    stats.into_iter().flatten().collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn diffs_are_counted_per_file_newest_first() {
        let payload = json!({"result": {"display": {"kind": "file_diffs", "files": [
            {"filePath": "/w/a.rs", "additions": 2, "deletions": 1.7},
            {"filePath": "", "additions": 9},
            {"filePath": "/w/b.rs", "additions": -1}
        ]}}});
        let stats = modified_file_stats_from_tool_result_payload(as_record(&payload), Some("/w"));
        assert_eq!(stats.len(), 2);
        assert_eq!((stats[0].additions, stats[0].deletions), (2, 1));
        let merged = apply_modified_file_stats(&stats, &stats[..1]);
        assert_eq!(merged[0].file_path, "a.rs");
        assert_eq!(merged[0].additions, 4);
        assert_eq!(merged[1].file_path, "b.rs");
    }
}
