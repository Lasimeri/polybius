//! Port of `apps/zcode-cli/packages/core/src/tool/diff.ts`: the structured patch of a file change
//! (jsdiff's `structuredPatch` with three lines of context and a five-second limit, through
//! `zc_libs::diff`) and its added and removed line counts.

use std::time::Duration;

use zc_contracts::tools::write::DiffHunk;
use zc_libs::diff::{DiffOptions, PatchOptions, structured_patch_with};
use zc_rt::{CancelToken, SystemClock};

const CONTEXT_LINES: usize = 3;
const DIFF_TIMEOUT_MS: u64 = 5_000;

/// The hunks that turn `old_content` into `new_content`; none when the diff took longer than the
/// limit (jsdiff then answers `undefined`, and the TypeScript `?.hunks ?? []`).
pub fn create_structured_patch(
    file_path: &str,
    new_content: &str,
    old_content: &str,
) -> Vec<DiffHunk> {
    let (deadline, _timer) = CancelToken::new()
        .with_deadline(&SystemClock::new(), Duration::from_millis(DIFF_TIMEOUT_MS));
    let options = PatchOptions {
        context: CONTEXT_LINES,
        diff: DiffOptions {
            cancel: Some(deadline),
            ..DiffOptions::default()
        },
        ..PatchOptions::default()
    };
    structured_patch_with(file_path, file_path, old_content, new_content, &options)
        .map(|patch| {
            patch
                .hunks
                .into_iter()
                .map(|hunk| DiffHunk {
                    old_start: hunk.old_start as i64,
                    old_lines: hunk.old_lines as i64,
                    new_start: hunk.new_start as i64,
                    new_lines: hunk.new_lines as i64,
                    lines: hunk.lines,
                })
                .collect()
        })
        .unwrap_or_default()
}

/// The `+` and `-` lines of the hunks.
pub fn count_patch_lines(structured_patch: &[DiffHunk]) -> (usize, usize) {
    let mut additions = 0;
    let mut deletions = 0;
    for hunk in structured_patch {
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

#[cfg(test)]
mod tests {
    use super::*;

    /// Hunks printed by the original (lanes/t3/file_tools_probe.ts, W2, W4, E5 and E8).
    #[test]
    fn hunks_and_counts_are_the_originals() {
        let hunk = |old_start, old_lines, new_start, new_lines, lines: &[&str]| DiffHunk {
            old_start,
            old_lines,
            new_start,
            new_lines,
            lines: lines.iter().map(|line| line.to_string()).collect(),
        };
        assert_eq!(
            create_structured_patch("a.txt", "hello\nthere\nworld\n", "hello\nworld\n"),
            [hunk(1, 2, 1, 3, &[" hello", "+there", " world"])]
        );
        let replaced = create_structured_patch("b", "one\n2\nthree\n", "one\ntwo\n");
        assert_eq!(
            replaced,
            [hunk(1, 2, 1, 3, &[" one", "-two", "+2", "+three"])]
        );
        assert_eq!(count_patch_lines(&replaced), (2, 1));
        assert_eq!(
            create_structured_patch(
                "e",
                "alpha B\ngamma B\nDELTA\n",
                "alpha beta\ngamma beta\nDELTA\n"
            ),
            [hunk(
                1,
                3,
                1,
                3,
                &[
                    "-alpha beta",
                    "-gamma beta",
                    "+alpha B",
                    "+gamma B",
                    " DELTA"
                ]
            )]
        );
        assert_eq!(
            create_structured_patch("n", "fresh\n", ""),
            [hunk(1, 0, 1, 1, &["+fresh"])]
        );
        assert_eq!(create_structured_patch("same", "x\n", "x\n"), []);
    }
}
