//! Port of `apps/zcode-cli/packages/core/src/tool/executor/display-text.ts` (38 lines): the byte
//! bound of display text. Split out of result-display.ts: the observation workflow displays
//! (workflow-observation-display.ts) and the existing payload builders share one truncation
//! rule, and the two files importing each other would form a cycle, so the helper lives in a
//! third place both can depend on.
//!
//! Differences: none in behaviour. `Buffer.byteLength(value, "utf8")` is the byte length of the
//! Rust string; `Array.from(value)` (code points) is `chars()`. A lone surrogate cannot live in a
//! Rust string, so the case where JavaScript counts it as 3 bytes does not arise.

const DISPLAY_TRUNCATION_SUFFIX: &str = "\n...[truncated]";

/// What [`bound_display_text`] returns.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BoundDisplayText {
    /// The text, cut to fit with the truncation suffix appended when it did not fit.
    pub value: String,
    /// Whether it was cut.
    pub truncated: bool,
}

/// `boundDisplayText`: `value` when it fits in `max_bytes` UTF-8 bytes, else its longest prefix
/// of whole code points that fits together with `\n...[truncated]`.
pub fn bound_display_text(value: &str, max_bytes: usize) -> BoundDisplayText {
    if value.len() <= max_bytes {
        return BoundDisplayText {
            value: value.to_string(),
            truncated: false,
        };
    }

    let suffix_bytes = DISPLAY_TRUNCATION_SUFFIX.len() as i64;
    let prefix = fit_utf8_prefix(value, max_bytes as i64 - suffix_bytes);
    BoundDisplayText {
        value: format!("{prefix}{DISPLAY_TRUNCATION_SUFFIX}"),
        truncated: true,
    }
}

fn fit_utf8_prefix(value: &str, max_bytes: i64) -> String {
    let code_points: Vec<char> = value.chars().collect();
    let mut low = 0usize;
    let mut high = code_points.len();

    while low < high {
        let mid = (low + high).div_ceil(2);
        let candidate_bytes: usize = code_points[..mid].iter().map(|c| c.len_utf8()).sum();
        if candidate_bytes as i64 <= max_bytes {
            low = mid;
        } else {
            high = mid - 1;
        }
    }

    code_points[..low].iter().collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    // Every expected value below was printed by the original (lanes/t7/batch1_probe.ts).
    #[test]
    fn display_text_is_cut_on_code_points_with_the_suffix() {
        let cases = [
            ("hello", 10, "hello", false),
            (
                "abcdefghijklmnopqrstuvwxyz",
                20,
                "abcde\n...[truncated]",
                true,
            ),
            (
                "\u{4e2d}\u{6587}\u{4e2d}\u{6587}\u{4e2d}\u{6587}",
                20,
                "\u{4e2d}\u{6587}\u{4e2d}\u{6587}\u{4e2d}\u{6587}",
                false,
            ),
            (
                "\u{4e2d}\u{6587}\u{4e2d}\u{6587}\u{4e2d}\u{6587}\u{4e2d}\u{6587}",
                20,
                "\u{4e2d}\n...[truncated]",
                true,
            ),
            (
                "\u{1F600}\u{1F600}\u{1F600}\u{1F600}\u{1F600}\u{1F600}",
                23,
                "\u{1F600}\u{1F600}\n...[truncated]",
                true,
            ),
            ("hello world", 5, "\n...[truncated]", true),
        ];
        for (value, max, expected, truncated) in cases {
            assert_eq!(
                bound_display_text(value, max),
                BoundDisplayText {
                    value: expected.to_string(),
                    truncated
                },
                "{value:?} {max}"
            );
        }
    }
}
