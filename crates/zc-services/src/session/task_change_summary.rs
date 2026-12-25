//! Port of `packages/services/src/session/taskChangeSummary.ts` (138 lines): which files a task
//! changed and by how many lines, for each turn and for the whole task.
//!
//! No type of its own; the summaries hold paths and counts, never a file's content.
//!
//! Differences:
//! - The original also takes an absent list and answers as for an empty one; here the caller hands
//!   in an empty slice.
//! - The original's `Map` from a turn to its summary is a list of pairs in the order of that map.
//! - The loops of its two functions are one here, `summarize`: a turn is a task of one turn.
//!
//! Proven by the 11 `task-changes` rows of lanes/t26/group_d_probe.out, the 6 cases of the
//! original's own test among them (node 26.15.0; 24.14.0, which the original pins, is not
//! measured).

use std::collections::HashMap;

use zc_libs::locale_compare::{CompareOptions, locale_compare};
use zc_shared::line_change_stat::compute_line_change_stat;
use zc_shared::zcode_task_types_core::{
    ZCodePersistedFileChange, ZCodeTaskChangeSummary, ZCodeTaskChangedFileSummary,
};

/// The writes of one file: what stood before the first and what stands after the last.
struct AggregatedFileChange<'a> {
    path: &'a str,
    original_content: Option<&'a str>,
    final_content: &'a str,
    write_count: u64,
    last_turn_index: u64,
}

/// One entry for each file that `turns` wrote, in the order of the paths; `None` without a file.
fn summarize(turns: &[ZCodePersistedFileChange]) -> Option<ZCodeTaskChangeSummary> {
    let mut places: HashMap<&str, usize> = HashMap::new();
    let mut changed: Vec<AggregatedFileChange> = Vec::new();
    for turn in turns {
        for snapshot in &turn.snapshots {
            if let Some(&place) = places.get(snapshot.path.as_str()) {
                let file = &mut changed[place];
                file.final_content = &snapshot.after_content;
                file.write_count += snapshot.write_count;
                file.last_turn_index = turn.turn_index;
                continue;
            }
            places.insert(&snapshot.path, changed.len());
            changed.push(AggregatedFileChange {
                path: &snapshot.path,
                original_content: snapshot.before_content.as_deref(),
                final_content: &snapshot.after_content,
                write_count: snapshot.write_count,
                last_turn_index: turn.turn_index,
            });
        }
    }
    if changed.is_empty() {
        return None;
    }

    let mut files: Vec<ZCodeTaskChangedFileSummary> = changed
        .iter()
        .map(|file| {
            let stat = compute_line_change_stat(file.original_content, file.final_content);
            ZCodeTaskChangedFileSummary {
                path: file.path.to_owned(),
                added: stat.added,
                removed: stat.removed,
                write_count: file.write_count,
                last_turn_index: file.last_turn_index,
            }
        })
        .collect();
    files.sort_by(|left, right| locale_compare(&left.path, &right.path, CompareOptions::default()));
    Some(ZCodeTaskChangeSummary {
        file_count: files.len() as u64,
        added: files.iter().map(|file| file.added).sum(),
        removed: files.iter().map(|file| file.removed).sum(),
        files,
    })
}

/// The summary of each turn that wrote a file, shown below the assistant's message of that turn.
/// A turn that stands twice keeps its first place and its last summary.
pub fn build_per_turn_change_summaries(
    file_changes: &[ZCodePersistedFileChange],
) -> Vec<(u64, ZCodeTaskChangeSummary)> {
    let mut summaries: Vec<(u64, ZCodeTaskChangeSummary)> = Vec::new();
    for turn in file_changes {
        let Some(summary) = summarize(std::slice::from_ref(turn)) else {
            continue;
        };
        match summaries
            .iter_mut()
            .find(|(turn_index, _)| *turn_index == turn.turn_index)
        {
            Some((_, standing)) => *standing = summary,
            None => summaries.push((turn.turn_index, summary)),
        }
    }
    summaries
}

/// The summary of the whole task; `None` when no file was written.
pub fn build_task_change_summary(
    file_changes: &[ZCodePersistedFileChange],
) -> Option<ZCodeTaskChangeSummary> {
    summarize(file_changes)
}

#[cfg(test)]
mod tests {
    use serde_json::Value;

    use super::*;

    /// Each row's number, its changes and the row. A failure names the number and no content.
    fn rows() -> Vec<(usize, Vec<ZCodePersistedFileChange>, Value)> {
        let rows: Vec<_> = include_str!("../../../../lanes/t26/group_d_probe.out")
            .lines()
            .map(|line| serde_json::from_str::<Value>(line).expect("a row"))
            .filter(|row| row["kind"] == "task-changes")
            .enumerate()
            .map(|(index, row)| {
                let changes = row.get("changes").map_or_else(Vec::new, |changes| {
                    serde_json::from_value(changes.clone()).expect("the changes of a row")
                });
                (index, changes, row)
            })
            .collect();
        assert_eq!(rows.len(), 11);
        rows
    }

    #[test]
    fn each_turn_is_summed_as_the_rows_say() {
        for (index, changes, row) in rows() {
            let answer = serde_json::to_value(build_per_turn_change_summaries(&changes))
                .expect("a list of pairs");
            assert_eq!(row["perTurn"], answer, "row {index}");
        }
    }

    #[test]
    fn a_task_is_summed_as_the_rows_say() {
        for (index, changes, row) in rows() {
            let answer =
                serde_json::to_value(build_task_change_summary(&changes)).expect("a summary");
            assert_eq!(row["whole"], answer, "row {index}");
        }
    }
}
