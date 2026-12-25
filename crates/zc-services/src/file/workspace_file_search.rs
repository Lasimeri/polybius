//! Port of `packages/services/src/file/workspaceFileSearch.ts` (41 lines): the file search of the
//! host, over the packed list of a workspace's files, in batches.
//!
//! Differences:
//! - The original gives the event loop back after each batch (`setImmediate`, lines 20 and 38).
//!   These functions run on the caller's thread and never wait. The batches of a search stay, for
//!   they decide the answer to an odd limit. The longest of the 72 recorded searches, over at most
//!   12,000 files, took 46 ms in one run of the test below, which is built without optimisation.
//! - A batch of the packed list is measured in bytes and not in UTF-16 units. It ends behind a
//!   line, so that the answer does not depend on it.
//!
//! Proven by the rows `build` (4) and `search` (72) of lanes/t26/file_search_probe.out (node
//! 26.15.0; 24.14.0, which the original pins, is not measured); both sides make the lists from one
//! rule.

use zc_shared::protocol::WorkspaceFileEntry;
use zc_shared::workspace_file_entries_codec::unpack_workspace_file_entries;
use zc_shared::workspace_file_search::{
    FilterWorkspaceFileSearchCandidatesOptions, WorkspaceFileSearchCandidate,
    filter_workspace_file_search_candidates, map_workspace_file_entries_to_search_candidates,
};

/// A batch of the packed list goes on from here to the end of the line.
const PACKED_BATCH: usize = 128_000;
/// The candidates looked at in one batch.
const SEARCH_BATCH: usize = 2048;

/// Makes the candidates of a packed list, whose paths lie below `root_path`.
pub fn build_host_file_search_candidates(
    packed: &str,
    root_path: &str,
) -> Vec<WorkspaceFileSearchCandidate> {
    let mut candidates = Vec::new();
    let mut rest = packed;
    while !rest.is_empty() {
        let after = rest.as_bytes().iter().skip(PACKED_BATCH);
        let end = after
            .copied()
            .position(|byte| byte == b'\n')
            .map_or(rest.len(), |at| PACKED_BATCH + at + 1);
        let (batch, behind) = rest.split_at(end);
        let entries = unpack_workspace_file_entries(batch, root_path);
        candidates.extend(map_workspace_file_entries_to_search_candidates(&entries));
        rest = behind;
    }
    candidates
}

/// The files that fit, the best first. The best of the batches so far go into the next one ahead of
/// it, so that the order is the one of a single search.
pub fn search_host_file_candidates(
    candidates: &[WorkspaceFileSearchCandidate],
    query: &str,
    limit: f64,
) -> Vec<WorkspaceFileEntry> {
    let options = FilterWorkspaceFileSearchCandidatesOptions {
        limit: Some(limit),
        require_query: false,
    };
    let mut best: Vec<&WorkspaceFileSearchCandidate> = Vec::new();
    for batch in candidates.chunks(SEARCH_BATCH) {
        let pass = best.into_iter().chain(batch);
        best = filter_workspace_file_search_candidates(pass, query, &options);
    }
    best.into_iter()
        .map(|candidate| WorkspaceFileEntry {
            name: candidate.name.clone(),
            path: candidate.path.clone(),
            relative_path: candidate.relative_path.clone(),
            type_: candidate.type_,
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use std::time::{Duration, Instant};

    use serde_json::{Value, json};
    use zc_shared::protocol::FileEntryType;
    use zc_shared::workspace_file_entries_codec::pack_workspace_file_entries;

    use super::*;

    const RECORD: &str = include_str!("../../../../lanes/t26/file_search_probe.out");

    fn rows(kind: &str, count: usize) -> Vec<Value> {
        let rows: Vec<Value> = RECORD
            .lines()
            .map(|line| serde_json::from_str::<Value>(line).expect("a row is JSON"))
            .filter(|row| row["kind"] == kind)
            .collect();
        assert_eq!(rows.len(), count);
        rows
    }

    /// Entry `at` of a list, by the rule of the probe.
    fn nth(at: usize) -> WorkspaceFileEntry {
        let mark = if at.is_multiple_of(11) {
            "\u{e4}\n"
        } else {
            ""
        };
        let number = (at * 7919) % 4001;
        let name = format!("{}f{number}{mark}.ts", "ab c".repeat(at % 5));
        let relative_path = format!("d{}/{name}", at % 13);
        WorkspaceFileEntry {
            name,
            path: format!("/r/{relative_path}"),
            relative_path,
            type_: if at.is_multiple_of(7) {
                FileEntryType::Directory
            } else {
                FileEntryType::File
            },
        }
    }

    fn packed(row: &Value) -> String {
        let count = row["count"].as_u64().expect("a count");
        let entries: Vec<WorkspaceFileEntry> = (0..count)
            .map(|at| nth(usize::try_from(at).expect("a place")))
            .collect();
        pack_workspace_file_entries(&entries)
    }

    /// FNV-1a over the bytes of every text and a zero byte behind it, 32 bits.
    fn sum<'a>(texts: impl IntoIterator<Item = &'a str>) -> u32 {
        texts
            .into_iter()
            .flat_map(|text| text.bytes().chain([0]))
            .fold(0x811c_9dc5, |hash: u32, byte| {
                (hash ^ u32::from(byte)).wrapping_mul(0x0100_0193)
            })
    }

    fn type_name(type_: FileEntryType) -> &'static str {
        match type_ {
            FileEntryType::File => "file",
            FileEntryType::Directory => "directory",
        }
    }

    #[test]
    fn a_packed_list_becomes_the_candidates_of_the_original() {
        for row in rows("build", 4) {
            let packed = packed(&row);
            assert_eq!(row["units"], packed.encode_utf16().count());
            let made = build_host_file_search_candidates(&packed, "/r");
            assert_eq!(row["made"], made.len());
            let hash = sum(made.iter().flat_map(|it| {
                let texts = [&it.id, &it.name, &it.path, &it.lowercase_path];
                let texts = texts.map(String::as_str);
                texts.into_iter().chain([type_name(it.type_)])
            }));
            assert_eq!(row["hash"], hash, "{} entries", made.len());
        }
    }

    #[test]
    fn a_search_in_batches_finds_what_the_original_finds() {
        let mut longest = Duration::ZERO;
        let mut lists: Vec<(Value, Vec<WorkspaceFileSearchCandidate>)> = Vec::new();
        for row in rows("search", 72) {
            if lists.last().is_none_or(|(count, _)| *count != row["count"]) {
                let made = build_host_file_search_candidates(&packed(&row), "/r");
                lists.push((row["count"].clone(), made));
            }
            let candidates = &lists.last().expect("a list").1;
            let query = row["query"].as_str().expect("a query");
            let limit = row["limit"].as_f64().unwrap_or(f64::INFINITY);
            let start = Instant::now();
            let found = search_host_file_candidates(candidates, query, limit);
            longest = longest.max(start.elapsed());
            let case = format!("{} {query:?} {limit}", row["count"]);
            assert_eq!(row["found"], found.len(), "{case}");
            let first = &found[..found.len().min(3)];
            assert_eq!(row["first"], json!(first), "{case}");
            let hash = sum(found.iter().flat_map(|it| {
                let texts = [&it.name, &it.path, &it.relative_path].map(String::as_str);
                texts.into_iter().chain([type_name(it.type_)])
            }));
            assert_eq!(row["hash"], hash, "{case}");
        }
        println!("the longest search took {longest:?}");
    }
}
