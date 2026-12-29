//! Port of `packages/services/src/storage/domain/cleanPlan.ts` (80 lines).
//!
//! The plan of a cleaning: of the files that were found for one category, which may be deleted and
//! how many are left alone. A pure function: it deletes nothing, opens nothing and holds no lock;
//! the adapters delete what it names.
//!
//! THE PRINCIPLE OF THE PORT: A PATH THAT IS NOT PLAIN CAN PROTECT A FILE, IT CAN NEVER BE DELETED.
//! The class of a path is told by its text, and a `..` lets a file of one category pass for a file
//! of another. A path is plain when no segment between its separators is empty, `.` or `..` (so it
//! is not empty and has no separator at its front or its end) and it holds no backslash.
//!
//! TWO RECORDED DEVIATIONS, both narrower than the original:
//! - A CANDIDATE THAT IS NOT PLAIN IS NEVER A TARGET; it is counted as skipped. The original
//!   targets such paths, among them `v2/logs/../sessions/a.json` as a log and the site of a live
//!   crash as `v2/crash/./live/a` (the rows `two-leaves-the-category-0` and
//!   `two-protected-hidden-37`). The catalogue reads a backslash as a separator, the file system of
//!   this platform as a letter of a name. THE COST: a log whose own name holds a backslash stays on
//!   the disk (row `two-backslash-47`).
//! - A FRESH FILE WHOSE PATH IS NOT PLAIN PROTECTS THE SESSION THAT THE PATH REACHES. The original
//!   takes the session from the first three segments of the text alone, so
//!   `cli/agents/./sess_a/x/output.txt` protects nothing there (row `two-neighbour-50`). Here such
//!   a path counts for the session of its text, as in the original (row `two-neighbour-53`), AND
//!   for the session of its cleaned form (`posix_path::normalize`, a separator in front dropped).
//!   A path whose cleaned form begins with `..` reaches no session (row `three-above-the-root`),
//!   and a backslash is a letter of a name here: that neighbour is another file and protects
//!   nothing, the original's own answer (row `two-neighbour-52`).
//!
//! A TIME THAT IS NO NUMBER is kept as the original keeps it: a log is a target (row
//! `log-no-date`), a transcript is skipped, also when only a file beside it has such a time (rows
//! `agents-no-date` and `agents-no-date-beside-it`). `Math.max` hands NaN on where `f64::max` drops
//! it, which would make a target of that transcript; [`latest_of`] hands it on.
//!
//! The zone of the user, which the original takes from its process, is handed in.
//!
//! No Debug: [`StorageCleanCandidate`], [`StorageCleanPlan`] and [`PlanStorageCleanParams`] hold
//! the paths of a user's files.
//!
//! Proven by the 140 `plan` rows of lanes/t26/clean_plan_probe.out, clean_plan_two_probe.out and
//! clean_plan_three_probe.out (node 26.15.0; 24.14.0, which the original pins, is not measured).

use std::collections::HashMap;

use zc_json::date::MAX_TIME_MS;
use zc_libs::posix_path;
use zc_libs::tz::Tz;
use zc_shared::storage::{StorageCategoryId, StorageCleanability};

use super::storage_catalog::{
    StorageCatalogContext, classify_storage_path, get_storage_category_cleanability,
    is_protected_storage_path,
};

/// A file that a cleaning found.
#[derive(Clone, PartialEq)]
pub struct StorageCleanCandidate {
    /// The path below the data root.
    pub relative_path: String,
    pub bytes: u64,
    pub mtime_ms: f64,
}

/// What a cleaning may delete.
#[derive(Clone, PartialEq)]
pub struct StorageCleanPlan {
    /// The files to delete, in the order of the candidates.
    pub targets: Vec<StorageCleanCandidate>,
    /// How many candidates are left alone.
    pub skipped_count: usize,
}

/// The outputs of subagents: a session whose directory changed within the last 24 hours is skipped
/// as a whole, so that the transcript of a running subagent is not deleted.
pub const SUBAGENT_ACTIVE_WINDOW_MS: i64 = 24 * 60 * 60 * 1000;

/// What [`plan_storage_clean`] is asked.
pub struct PlanStorageCleanParams<'a> {
    pub category_id: StorageCategoryId,
    pub candidates: &'a [StorageCleanCandidate],
    pub context: StorageCatalogContext,
    /// The present, in milliseconds since the epoch.
    pub now: f64,
    /// The zone of the user, which says where a day begins.
    pub zone: &'a Tz,
}

/// Decides which of the candidates of a category may be deleted.
pub fn plan_storage_clean(params: &PlanStorageCleanParams) -> StorageCleanPlan {
    let PlanStorageCleanParams {
        category_id,
        candidates,
        context,
        now,
        zone,
    } = *params;
    if get_storage_category_cleanability(category_id) == StorageCleanability::None {
        return StorageCleanPlan {
            targets: Vec::new(),
            skipped_count: candidates.len(),
        };
    }
    // The candidates were listed by prefix, so files of other categories can stand among them (the
    // cache below cli/plugins): only those of this category that nothing protects are kept.
    let mut targets: Vec<&StorageCleanCandidate> = candidates
        .iter()
        .filter(|candidate| {
            let path = &candidate.relative_path;
            is_plain(path)
                && classify_storage_path(path, &context).category_id == category_id
                && !is_protected_storage_path(path)
        })
        .collect();
    match category_id {
        StorageCategoryId::Logs => {
            let today = local_day(now, zone);
            targets.retain(|candidate| {
                let day = local_day(candidate.mtime_ms, zone);
                day.is_none() || day != today
            });
        }
        StorageCategoryId::SubagentTranscripts => {
            // The targets alone, which are transcripts, would hide a metadata or output file that
            // was written a moment ago beside them: the activity is taken from all candidates.
            let latest = latest_by_session(candidates);
            targets.retain(|candidate| {
                let key = session_key(&candidate.relative_path);
                let latest = latest.get(&key).copied().unwrap_or(0.0);
                now - latest > SUBAGENT_ACTIVE_WINDOW_MS as f64
            });
        }
        _ => {}
    }
    StorageCleanPlan {
        skipped_count: candidates.len() - targets.len(),
        targets: targets.into_iter().cloned().collect(),
    }
}

/// Whether the text of a path says where the path leads (see the head of this file).
fn is_plain(path: &str) -> bool {
    !path.contains('\\')
        && path
            .split('/')
            .all(|segment| !matches!(segment, "" | "." | ".."))
}

/// The day of a time in `zone`; None for a time that is no date.
fn local_day(ms: f64, zone: &Tz) -> Option<(i64, u32, u32)> {
    // A comparison with NaN is false, so a time that is no number is no date either.
    let is_date = ms.abs() <= MAX_TIME_MS as f64;
    is_date.then(|| {
        // As `new Date` does it, the part of a millisecond is cut off towards zero.
        let civil = zone.civil_at(ms as i64);
        (civil.year, civil.month, civil.day)
    })
}

/// The latest change of each session among all candidates.
fn latest_by_session(candidates: &[StorageCleanCandidate]) -> HashMap<String, f64> {
    let mut latest = HashMap::new();
    for candidate in candidates {
        let path = &candidate.relative_path;
        let reached = if is_plain(path) {
            None
        } else {
            reached_session_key(path)
        };
        for key in [Some(session_key(path)), reached].into_iter().flatten() {
            let entry = latest.entry(key).or_insert(0.0);
            *entry = latest_of(*entry, candidate.mtime_ms);
        }
    }
    latest
}

/// The directory of a session: the first three segments of a path (cli/agents/sess_x).
fn session_key(path: &str) -> String {
    path.split('/').take(3).collect::<Vec<_>>().join("/")
}

/// The session that a path which is not plain reaches on the disk; None when it leaves the root.
fn reached_session_key(path: &str) -> Option<String> {
    let cleaned = posix_path::normalize(path);
    let relative = cleaned.strip_prefix('/').unwrap_or(&cleaned);
    (relative.split('/').next() != Some("..")).then(|| session_key(relative))
}

/// `Math.max(a, b)`: NaN when one of the two is NaN.
fn latest_of(a: f64, b: f64) -> f64 {
    if a.is_nan() || b.is_nan() {
        f64::NAN
    } else {
        a.max(b)
    }
}

#[cfg(test)]
mod tests {
    use serde_json::Value;
    use zc_shared::storage::StorageRootId;

    use super::*;

    const RECORDS: [&str; 3] = [
        include_str!("../../../../../lanes/t26/clean_plan_probe.out"),
        include_str!("../../../../../lanes/t26/clean_plan_two_probe.out"),
        include_str!("../../../../../lanes/t26/clean_plan_three_probe.out"),
    ];

    const TRANSCRIPT: &str = "cli/agents/sess_a/x/transcript.jsonl";

    /// THE RECORDED DEVIATIONS: the rows by their names, each with the paths that the original
    /// targets and the port leaves alone.
    const WITHHELD: [(&str, &[&str]); 38] = [
        // The path itself is not plain. (Two rows have the name `mixed-logs`.)
        ("mixed-logs", &["/v2/logs/b.log", "v2/logs/../logs/d.log"]),
        (
            "mixed-logs-data-base-dir",
            &["/v2/logs/b.log", "v2/logs/../logs/d.log"],
        ),
        ("two-leaves-the-category-0", &["v2/logs/../sessions/a.json"]),
        ("two-leaves-the-category-3", &["v2/logs/../config.json"]),
        ("two-leaves-the-category-4", &["v2/logs/x/../../db.sqlite"]),
        (
            "two-leaves-the-category-5",
            &["backup/../v2/sessions/a.json"],
        ),
        (
            "two-leaves-the-category-6",
            &["feedback/../cli/db/db.sqlite"],
        ),
        (
            "two-leaves-the-category-7",
            &["cli/agents/sess_a/../transcript.jsonl"],
        ),
        (
            "two-leaves-the-category-8",
            &["cli/agents/../db/transcript.jsonl"],
        ),
        ("two-leaves-the-root-9", &["v2/logs/../../../x.log"]),
        ("two-leaves-the-root-12", &["backup/../../a"]),
        ("two-absolute-14", &["//v2/logs/a.log"]),
        ("two-absolute-15", &["/backup/a"]),
        ("two-absolute-16", &["/feedback/a"]),
        (
            "two-absolute-17",
            &["/cli/agents/sess_a/x/transcript.jsonl"],
        ),
        ("two-empty-segment-18", &["v2/logs//a.log"]),
        ("two-empty-segment-19", &["v2/logs/a.log/"]),
        ("two-dot-segment-21", &["v2/logs/./a.log"]),
        ("two-dot-segment-23", &["v2/logs/."]),
        (
            "two-dot-segment-24",
            &["cli/agents/sess_a/./transcript.jsonl"],
        ),
        ("two-protected-hidden-33", &["v2/logs/credentials.json/."]),
        ("two-protected-hidden-35", &["v2/crash/../crash/live/a"]),
        ("two-protected-hidden-36", &["v2/crash/x/../live/a"]),
        ("two-protected-hidden-37", &["v2/crash/./live/a"]),
        ("two-protected-hidden-38", &["v2/crash//live/a"]),
        ("two-backslash-2", &[r"v2\logs\a.log"]),
        ("two-backslash-44", &[r"\v2\logs\a.log"]),
        ("two-backslash-45", &[r"v2\logs\..\sessions\a.json"]),
        ("two-backslash-46", &[r"v2/logs/..\sessions\a.json"]),
        ("two-backslash-47", &[r"v2/logs/a\b.log"]),
        (
            "two-backslash-49",
            &[r"cli\agents\sess_a\x\transcript.jsonl"],
        ),
        // The path is plain, and a fresh file that is not plain protects its session.
        ("two-neighbour-50", &[TRANSCRIPT]),
        ("two-neighbour-51", &[TRANSCRIPT]),
        ("three-empty-segment", &[TRANSCRIPT]),
        ("three-through-another-session", &[TRANSCRIPT]),
        ("three-out-and-back", &[TRANSCRIPT]),
        ("three-above-the-root-from-a-slash", &[TRANSCRIPT]),
        ("three-no-date", &[TRANSCRIPT]),
    ];

    struct Row {
        name: String,
        candidates: Vec<StorageCleanCandidate>,
        original: StorageCleanPlan,
        port: StorageCleanPlan,
    }

    /// A time of a record: null stands for NaN.
    fn time(value: &Value) -> f64 {
        value.as_f64().unwrap_or(f64::NAN)
    }

    fn candidates(value: &Value) -> Vec<StorageCleanCandidate> {
        let list = value.as_array().expect("a list of candidates");
        list.iter()
            .map(|entry| StorageCleanCandidate {
                relative_path: entry["relativePath"].as_str().expect("a path").to_string(),
                bytes: entry["bytes"].as_u64().expect("a size"),
                mtime_ms: time(&entry["mtimeMs"]),
            })
            .collect()
    }

    fn records() -> impl Iterator<Item = Value> {
        RECORDS
            .into_iter()
            .flat_map(str::lines)
            .map(|line| serde_json::from_str(line).expect("a row is JSON"))
    }

    /// Every `plan` row with the original's plan and the port's.
    fn rows() -> Vec<Row> {
        let zone = Tz::named("Europe/Berlin").expect("the zone of the records");
        records()
            .filter(|row| row["kind"] == "plan")
            .map(|row| {
                let found = candidates(&row["candidates"]);
                let context = &row["context"];
                let root_id: StorageRootId =
                    serde_json::from_value(context["rootId"].clone()).expect("a root");
                let port = plan_storage_clean(&PlanStorageCleanParams {
                    category_id: serde_json::from_value(row["categoryId"].clone())
                        .expect("a category"),
                    candidates: &found,
                    context: StorageCatalogContext {
                        root_id,
                        has_custom_data_base_dir: context["hasCustomDataBaseDir"] == true,
                    },
                    now: time(&row["now"]),
                    zone: &zone,
                });
                let skipped = row["answer"]["skippedCount"].as_u64().expect("a count");
                Row {
                    name: row["name"].as_str().expect("a name").to_string(),
                    candidates: found,
                    original: StorageCleanPlan {
                        targets: candidates(&row["answer"]["targets"]),
                        skipped_count: usize::try_from(skipped).expect("a small count"),
                    },
                    port,
                }
            })
            .collect()
    }

    /// Equal as files, a time that is no number included.
    fn same(a: &StorageCleanCandidate, b: &StorageCleanCandidate) -> bool {
        a.relative_path == b.relative_path
            && a.bytes == b.bytes
            && a.mtime_ms.to_bits() == b.mtime_ms.to_bits()
    }

    #[test]
    fn every_row_is_planned_as_by_the_original_but_for_the_deviations() {
        let rows = rows();
        assert_eq!(rows.len(), 140);
        let mut wrong = Vec::new();
        let mut deviating = 0;
        for row in &rows {
            let withheld = WITHHELD
                .iter()
                .find(|(name, _)| *name == row.name)
                .map_or(&[][..], |(_, paths)| *paths);
            deviating += usize::from(!withheld.is_empty());
            // The original's side of the deviation: it does target each of these paths.
            let (left, kept): (Vec<_>, Vec<_>) = row
                .original
                .targets
                .iter()
                .partition(|target| withheld.contains(&target.relative_path.as_str()));
            let targets = &row.port.targets;
            let right = left.len() == withheld.len()
                && targets.len() == kept.len()
                && targets.iter().zip(kept).all(|(a, b)| same(a, b))
                && row.port.skipped_count == row.original.skipped_count + withheld.len()
                && row.port.skipped_count + targets.len() == row.candidates.len();
            if !right {
                wrong.push(row.name.as_str());
            }
        }
        assert!(wrong.is_empty(), "wrong rows: {wrong:?}");
        assert_eq!(deviating, 39);
    }

    #[test]
    fn no_row_targets_what_the_original_skips() {
        let mut wrong = Vec::new();
        for row in rows() {
            // The port's targets stand among the original's, in the same order.
            let mut original = row.original.targets.iter();
            let within = row
                .port
                .targets
                .iter()
                .all(|target| original.any(|other| same(target, other)));
            if !within {
                wrong.push(row.name);
            }
        }
        assert!(wrong.is_empty(), "targets beyond the original's: {wrong:?}");
    }

    #[test]
    fn the_window_is_the_originals() {
        let meta = records().next().expect("the first row");
        assert_eq!(meta["window"], SUBAGENT_ACTIVE_WINDOW_MS);
    }
}
