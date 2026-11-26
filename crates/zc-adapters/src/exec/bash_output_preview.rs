//! Port of `apps/zcode-cli/packages/adapters/src/exec/bash-output-preview.ts`: the progress
//! preview of a running Bash command (its last 5 and last 100 lines, and a line count that is
//! estimated when only the tail of the file was read). Positions are UTF-16 units, as in the
//! original.

use zc_contracts::interfaces::execution_port::ExecutionOutputPreview;

const SHORT_PREVIEW_LINES: usize = 5;
const FULL_PREVIEW_LINES: usize = 100;

/// The preview of a bounded tail read: `text` is the decoded tail, `bytes_read` its raw size,
/// `total_bytes` the size of the file, `previous_lines` the line count of the previous preview.
pub fn build_bash_output_preview(
    text: &str,
    bytes_read: i64,
    total_bytes: i64,
    previous_lines: i64,
) -> ExecutionOutputPreview {
    let units: Vec<u16> = zc_json::utf16::code_units(text).collect();
    let mut cursor = units.len() as i64;
    let mut short_start = 0usize;
    let mut full_start = 0usize;
    let mut lines = 0usize;
    while cursor > 0 {
        cursor = last_newline_at_or_before(&units, cursor - 1);
        lines += 1;
        let start = if cursor <= 0 { 0 } else { cursor as usize + 1 };
        if lines == SHORT_PREVIEW_LINES {
            short_start = start;
        }
        if lines == FULL_PREVIEW_LINES {
            full_start = start;
        }
    }
    let lines_estimated = bytes_read > 0 && bytes_read < total_bytes;
    let total_lines = if bytes_read == 0 {
        previous_lines
    } else if lines_estimated {
        let estimate = js_round(total_bytes as f64 / bytes_read as f64 * lines as f64);
        previous_lines.max(estimate as i64)
    } else {
        lines as i64
    };
    ExecutionOutputPreview {
        text: zc_json::utf16::from_code_units(&units[short_start..]),
        full_text: zc_json::utf16::from_code_units(&units[full_start..]),
        total_lines,
        total_bytes,
        lines_estimated,
    }
}

/// `text.lastIndexOf("\n", from)`: the last line feed at or before `from`, or -1.
fn last_newline_at_or_before(units: &[u16], from: i64) -> i64 {
    if from < 0 {
        return -1;
    }
    let end = (from as usize).min(units.len().saturating_sub(1));
    units[..=end]
        .iter()
        .rposition(|unit| *unit == u16::from(b'\n'))
        .map_or(-1, |index| index as i64)
}

fn js_round(value: f64) -> f64 {
    let floor = value.floor();
    if value - floor >= 0.5 {
        floor + 1.0
    } else {
        floor
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // Expected values printed by the original: ./x js lanes/t2/exec_probe.ts
    // (`# buildBashOutputPreview`).

    fn lines(count: usize, trailing_newline: bool) -> String {
        let body = (0..count)
            .map(|i| format!("l{i}"))
            .collect::<Vec<_>>()
            .join("\n");
        if trailing_newline {
            format!("{body}\n")
        } else {
            body
        }
    }

    fn check(text: &str, read: i64, total: i64, previous: i64, expected: (&str, &str, i64, bool)) {
        let preview = build_bash_output_preview(text, read, total, previous);
        assert_eq!(
            (
                preview.text.as_str(),
                preview.full_text.as_str(),
                preview.total_lines,
                preview.lines_estimated
            ),
            expected,
            "{text:?}"
        );
        assert_eq!(preview.total_bytes, total);
    }

    #[test]
    fn previews_equal_the_original() {
        check("", 0, 0, 0, ("", "", 0, false));
        check("", 0, 50, 7, ("", "", 7, false));
        check("abc", 3, 3, 0, ("abc", "abc", 1, false));
        check("abc\n", 4, 4, 0, ("abc\n", "abc\n", 2, false));
        check("a\nb\nc", 5, 5, 0, ("a\nb\nc", "a\nb\nc", 3, false));
        let six = lines(6, true);
        check(&six, 18, 18, 0, ("l2\nl3\nl4\nl5\n", &six, 7, false));
        let six_bare = lines(6, false);
        check(
            &six_bare,
            17,
            17,
            0,
            ("l1\nl2\nl3\nl4\nl5", &six_bare, 6, false),
        );
        let many = lines(120, true);
        let full = format!(
            "{}\n",
            (21..120)
                .map(|i| format!("l{i}"))
                .collect::<Vec<_>>()
                .join("\n")
        );
        check(
            &many,
            600,
            600,
            0,
            ("l116\nl117\nl118\nl119\n", &full, 121, false),
        );
        let ten = lines(10, true);
        check(&ten, 40, 4000, 3, ("l6\nl7\nl8\nl9\n", &ten, 1100, true));
        check(&ten, 40, 41, 900, ("l6\nl7\nl8\nl9\n", &ten, 900, true));
        check("\n\nx", 3, 3, 0, ("\n\nx", "\n\nx", 2, false));
        check("\n", 1, 1, 0, ("\n", "\n", 1, false));
        check(
            "a\u{1f600}\nb",
            7,
            7,
            0,
            ("a\u{1f600}\nb", "a\u{1f600}\nb", 2, false),
        );
    }
}
