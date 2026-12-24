//! Port of `apps/zcode-cli/packages/core/src/runtime/helpers/turn-file-changes.ts`: the files a
//! turn wrote and their added and removed lines.
//!
//! The change map is the insertion-ordered list of types.rs; `toolNames` (a `Set`) keeps the
//! first insertion of each name. jsdiff's five-second `timeout` is a deadline token on the
//! system clock (as `tool/diff.rs` does).

use std::time::Duration;

use zc_contracts::events::session_events::{TurnFileChangeSummary, TurnFileChangeSummaryItem};
use zc_contracts::tools::write::DiffHunk;
use zc_libs::diff::{DiffOptions, PatchOptions, structured_patch_with};
use zc_libs::locale_compare::{CompareOptions, locale_compare};
use zc_rt::{CancelToken, SystemClock};

use crate::runtime::types::{RuntimeTurnFileChangeEntry, RuntimeTurnFileChangeMap};

/// `DIFF_TIMEOUT_MS`.
const DIFF_TIMEOUT_MS: u64 = 5_000;

/// The `input` of [`record_turn_file_change`].
#[derive(Debug, Clone, Copy)]
pub struct RecordTurnFileChangeInput<'a> {
    /// The content after the write, when known.
    pub after_content: Option<&'a str>,
    /// The content before the write (`null` for a new file).
    pub before_content: Option<&'a str>,
    /// The file.
    pub path: &'a str,
    /// The hunks of the write.
    pub structured_patch: &'a [DiffHunk],
    /// The tool that wrote.
    pub tool_name: &'a str,
}

/// `recordTurnFileChange`: adds one write of a file to the turn's changes.
pub fn record_turn_file_change(
    changes: &mut RuntimeTurnFileChangeMap,
    input: RecordTurnFileChangeInput<'_>,
) {
    let (additions, deletions) = count_patch_lines(input.structured_patch);
    let Some((_, existing)) = changes.iter_mut().find(|(path, _)| path == input.path) else {
        changes.push((
            input.path.to_string(),
            RuntimeTurnFileChangeEntry {
                after_content: input.after_content.map(str::to_string),
                before_content: input.before_content.map(str::to_string),
                fallback_additions: additions,
                fallback_deletions: deletions,
                path: input.path.to_string(),
                tool_names: vec![input.tool_name.to_string()],
                write_count: 1,
            },
        ));
        return;
    };

    if let Some(after_content) = input.after_content {
        existing.after_content = Some(after_content.to_string());
    }
    existing.fallback_additions += additions;
    existing.fallback_deletions += deletions;
    if !existing
        .tool_names
        .iter()
        .any(|name| name == input.tool_name)
    {
        existing.tool_names.push(input.tool_name.to_string());
    }
    existing.write_count += 1;
}

/// `buildTurnFileChangeSummary`: one item per file (sorted by path) with its line counts, from
/// a diff of the first and last content when the last is known, else from the hunks.
pub fn build_turn_file_change_summary(
    changes: &RuntimeTurnFileChangeMap,
) -> Option<TurnFileChangeSummary> {
    if changes.is_empty() {
        return None;
    }

    let mut items: Vec<TurnFileChangeSummaryItem> = changes
        .iter()
        .map(|(_, entry)| {
            let (additions, deletions) = match &entry.after_content {
                None => (entry.fallback_additions, entry.fallback_deletions),
                Some(after_content) => diff_line_stat(
                    entry.before_content.as_deref().unwrap_or_default(),
                    after_content,
                    &entry.path,
                ),
            };
            let mut tool_names = entry.tool_names.clone();
            tool_names.sort_by(|left, right| left.encode_utf16().cmp(right.encode_utf16()));
            TurnFileChangeSummaryItem {
                additions: to_i64(additions),
                deletions: to_i64(deletions),
                path: entry.path.clone(),
                tool_names: Some(tool_names),
                write_count: to_i64(entry.write_count),
            }
        })
        .collect();
    items.sort_by(|left, right| locale_compare(&left.path, &right.path, CompareOptions::default()));

    Some(TurnFileChangeSummary {
        additions: items.iter().map(|item| item.additions).sum(),
        deletions: items.iter().map(|item| item.deletions).sum(),
        files: to_i64(items.len() as u64),
        items,
    })
}

/// `diffLineStat`: the added and removed lines between two contents.
fn diff_line_stat(before_content: &str, after_content: &str, file_path: &str) -> (u64, u64) {
    let (deadline, _timer) = CancelToken::new()
        .with_deadline(&SystemClock::new(), Duration::from_millis(DIFF_TIMEOUT_MS));
    let options = PatchOptions {
        diff: DiffOptions {
            cancel: Some(deadline),
            ..DiffOptions::default()
        },
        ..PatchOptions::default()
    };
    let hunks: Vec<DiffHunk> = structured_patch_with(
        file_path,
        file_path,
        before_content,
        after_content,
        &options,
    )
    .map(|patch| {
        patch
            .hunks
            .into_iter()
            .map(|hunk| DiffHunk {
                old_start: to_i64(hunk.old_start as u64),
                old_lines: to_i64(hunk.old_lines as u64),
                new_start: to_i64(hunk.new_start as u64),
                new_lines: to_i64(hunk.new_lines as u64),
                lines: hunk.lines,
            })
            .collect()
    })
    .unwrap_or_default();
    count_patch_lines(&hunks)
}

/// `countPatchLines`: the `+` and `-` lines of the hunks.
fn count_patch_lines(hunks: &[DiffHunk]) -> (u64, u64) {
    let mut additions = 0;
    let mut deletions = 0;

    for hunk in hunks {
        for line in &hunk.lines {
            if line.starts_with('+') {
                additions += 1;
            }
            if line.starts_with('-') {
                deletions += 1;
            }
        }
    }

    (additions, deletions)
}

/// A count as a JSON integer.
fn to_i64(value: u64) -> i64 {
    i64::try_from(value).unwrap_or(i64::MAX)
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    /// A path can hold every character but U+0000.
    #[test]
    fn paths_stand_in_the_order_of_node() {
        use crate::tool::search::exposure::node_rows;
        use std::cmp::Ordering;
        let swaps = |left: &str, right: &str| {
            let mut changes = RuntimeTurnFileChangeMap::new();
            for path in [left, right] {
                record_turn_file_change(
                    &mut changes,
                    RecordTurnFileChangeInput {
                        after_content: None,
                        before_content: None,
                        path,
                        structured_patch: &[],
                        tool_name: "Write",
                    },
                );
            }
            let summary = build_turn_file_change_summary(&changes).expect("a summary");
            summary.items[0].path != left
        };
        let compare = |left: &str, right: &str| match (swaps(left, right), swaps(right, left)) {
            (true, _) => Ordering::Greater,
            (_, true) => Ordering::Less,
            _ => Ordering::Equal,
        };
        let asked = node_rows::judge(|path| !path.contains('\0'), compare);
        assert_eq!(asked, 2101);
    }

    fn hunk(
        old_start: i64,
        old_lines: i64,
        new_start: i64,
        new_lines: i64,
        lines: &[&str],
    ) -> DiffHunk {
        DiffHunk {
            old_start,
            old_lines,
            new_start,
            new_lines,
            lines: lines.iter().map(|line| line.to_string()).collect(),
        }
    }

    // Every expected value below is printed by the original: lanes/t6/batch2_probe.ts.

    #[test]
    fn records_and_summarizes_the_writes_of_a_turn() {
        let mut changes = RuntimeTurnFileChangeMap::new();
        let writes = [
            (
                Some("a\nb\n"),
                Some("a\nc\nd\n"),
                "src/b.ts",
                vec![hunk(1, 2, 1, 3, &[" a", "-b", "+c", "+d"])],
                "Write",
            ),
            (
                None,
                None,
                "A.md",
                vec![hunk(0, 0, 1, 2, &["+x", "+y"])],
                "Edit",
            ),
            (
                None,
                None,
                "A.md",
                vec![hunk(1, 1, 1, 1, &["-x", "+z"])],
                "Bash",
            ),
            (None, Some("new\n"), "_c.txt", Vec::new(), "Write"),
            (Some("x"), None, "src/b.ts", Vec::new(), "Edit"),
        ];
        for (before_content, after_content, path, patch, tool_name) in &writes {
            record_turn_file_change(
                &mut changes,
                RecordTurnFileChangeInput {
                    after_content: *after_content,
                    before_content: *before_content,
                    path,
                    structured_patch: patch,
                    tool_name,
                },
            );
        }
        let recorded: Vec<_> = changes
            .iter()
            .map(|(_, entry)| {
                json!({
                    "afterContent": entry.after_content,
                    "beforeContent": entry.before_content,
                    "fallbackAdditions": entry.fallback_additions,
                    "fallbackDeletions": entry.fallback_deletions,
                    "path": entry.path,
                    "toolNames": entry.tool_names,
                    "writeCount": entry.write_count,
                })
            })
            .collect();
        assert_eq!(
            serde_json::Value::Array(recorded),
            json!([
                {"afterContent": "a\nc\nd\n", "beforeContent": "a\nb\n", "fallbackAdditions": 2, "fallbackDeletions": 1, "path": "src/b.ts", "toolNames": ["Write", "Edit"], "writeCount": 2},
                {"afterContent": null, "beforeContent": null, "fallbackAdditions": 3, "fallbackDeletions": 1, "path": "A.md", "toolNames": ["Edit", "Bash"], "writeCount": 2},
                {"afterContent": "new\n", "beforeContent": null, "fallbackAdditions": 0, "fallbackDeletions": 0, "path": "_c.txt", "toolNames": ["Write"], "writeCount": 1},
            ])
        );
        let summary = build_turn_file_change_summary(&changes).expect("a summary");
        assert_eq!(
            serde_json::to_value(&summary).expect("serializes"),
            json!({"additions": 6, "deletions": 2, "files": 3, "items": [
                {"additions": 1, "deletions": 0, "path": "_c.txt", "toolNames": ["Write"], "writeCount": 1},
                {"additions": 3, "deletions": 1, "path": "A.md", "toolNames": ["Bash", "Edit"], "writeCount": 2},
                {"additions": 2, "deletions": 1, "path": "src/b.ts", "toolNames": ["Edit", "Write"], "writeCount": 2},
            ]})
        );
        assert_eq!(
            build_turn_file_change_summary(&RuntimeTurnFileChangeMap::new()),
            None
        );
    }
}
