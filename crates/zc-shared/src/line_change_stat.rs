//! Port of `packages/shared/src/lineChangeStat.ts`: the number of lines an edit really adds and
//! removes.

use serde::{Deserialize, Serialize};

const MAX_LCS_CELLS: usize = 400_000;

fn split_into_logical_lines(content: Option<&str>) -> Vec<&str> {
    let Some(content) = content.filter(|content| !content.is_empty()) else {
        return Vec::new();
    };
    let mut lines: Vec<&str> = content.split('\n').collect();
    if lines.last() == Some(&"") {
        lines.pop();
    }
    lines
}

/// Added and removed lines.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct LineChangeStat {
    /// Lines added.
    pub added: u64,
    /// Lines removed.
    pub removed: u64,
}

fn count(n: usize) -> u64 {
    u64::try_from(n).unwrap_or(u64::MAX)
}

/// The line changes from `before_content` (`None` for a new file) to `after_content`.
pub fn compute_line_change_stat(
    before_content: Option<&str>,
    after_content: &str,
) -> LineChangeStat {
    let before_lines = split_into_logical_lines(before_content);
    let after_lines = split_into_logical_lines(Some(after_content));

    let mut prefix_index = 0;
    while prefix_index < before_lines.len()
        && prefix_index < after_lines.len()
        && before_lines[prefix_index] == after_lines[prefix_index]
    {
        prefix_index += 1;
    }

    let mut before_end = before_lines.len();
    let mut after_end = after_lines.len();
    while before_end > prefix_index
        && after_end > prefix_index
        && before_lines[before_end - 1] == after_lines[after_end - 1]
    {
        before_end -= 1;
        after_end -= 1;
    }

    let trimmed_before = &before_lines[prefix_index..before_end];
    let trimmed_after = &after_lines[prefix_index..after_end];

    if trimmed_before.is_empty() {
        return LineChangeStat {
            added: count(trimmed_after.len()),
            removed: 0,
        };
    }
    if trimmed_after.is_empty() {
        return LineChangeStat {
            added: 0,
            removed: count(trimmed_before.len()),
        };
    }

    // The edit card of the UI and the task summary both need the "real changed line counts";
    // the total before / after line counts must not be shown as +/-. One line-level LCS count is
    // made here and every end reuses the result, so different entries never show different
    // numbers.
    //
    // A full LCS of a very large file makes lists and the message panel stutter, so above the
    // threshold the conservative estimate is used, keeping interaction smooth.
    if trimmed_before.len().saturating_mul(trimmed_after.len()) > MAX_LCS_CELLS {
        return LineChangeStat {
            added: count(trimmed_after.len()),
            removed: count(trimmed_before.len()),
        };
    }

    let mut lcs = vec![0usize; trimmed_after.len() + 1];
    for before_line in trimmed_before {
        let mut previous_diagonal = 0;
        for after_index in 1..=trimmed_after.len() {
            let previous_row = lcs[after_index];
            if *before_line == trimmed_after[after_index - 1] {
                lcs[after_index] = previous_diagonal + 1;
            } else {
                lcs[after_index] = lcs[after_index].max(lcs[after_index - 1]);
            }
            previous_diagonal = previous_row;
        }
    }

    let unchanged_line_count = lcs[trimmed_after.len()];
    LineChangeStat {
        added: count(trimmed_after.len() - unchanged_line_count),
        removed: count(trimmed_before.len() - unchanged_line_count),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn stat(added: u64, removed: u64) -> LineChangeStat {
        LineChangeStat { added, removed }
    }

    #[test]
    fn counts_real_changes() {
        let cases = [
            (None, "a\nb\n", stat(2, 0)),
            (Some("a\nb\n"), "a\nb\n", stat(0, 0)),
            (Some("a\nb\nc\n"), "a\nc\n", stat(0, 1)),
            (Some("a\nb\nc"), "a\nx\nc", stat(1, 1)),
            (Some("a\nb\nc\nd"), "a\nc\nb\nd", stat(1, 1)),
            (Some(""), "", stat(0, 0)),
            (Some("x\ny"), "", stat(0, 2)),
        ];
        for (before, after, expected) in cases {
            assert_eq!(
                compute_line_change_stat(before, after),
                expected,
                "{before:?}"
            );
        }
    }

    #[test]
    fn large_inputs_use_the_estimate() {
        let before: String = (0..700).map(|i| format!("b{i}\n")).collect();
        let after: String = (0..700).map(|i| format!("a{i}\n")).collect();
        assert_eq!(
            compute_line_change_stat(Some(&before), &after),
            stat(700, 700)
        );
    }
}
