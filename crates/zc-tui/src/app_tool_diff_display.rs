//! Port of `apps/zcode-cli/packages/tui/src/app-tool-diff-display.ts`: the file diff of a tool
//! result (`kind: "file_diff"` display payload) as the rows of the tool row: up to twelve diff
//! lines with one column of line numbers (the new number on an added line, the old one
//! otherwise), each cut to 100 columns, and `... diff truncated` when lines were left out; plus
//! the unified patch text and the hunks for the wide diff view.

use serde_json::{Map, Value};

use crate::app_model::{
    ToolResultDisplay, ToolResultDisplayHunk, ToolResultDisplayLine, ToolResultDisplayTone,
};
use crate::app_terminal_width::truncate_display;

const MAX_DIFF_LINES: usize = 12;
const MAX_DIFF_LINE_WIDTH: usize = 100;

/// The tool-row display of a file diff payload (its JSON object).
pub fn format_file_diff_display(display: &Map<String, Value>) -> ToolResultDisplay {
    let structured_patch = structured_patch_field(display);
    let mut lines = format_unified_diff_lines(&structured_patch);
    let source_line_count = diff_source_line_count(&structured_patch);
    let truncated = display.get("truncated").and_then(Value::as_bool) == Some(true)
        || source_line_count > lines.len();
    if truncated {
        append_truncation_line(&mut lines);
    }
    ToolResultDisplay {
        diff: format_unified_patch(display),
        file_path: string_field(display, "filePath").map(str::to_string),
        filetype: None,
        lines,
        structured_patch: Some(structured_patch),
        title: None,
        truncated: Some(truncated),
    }
}

fn append_diff_line(
    lines: &mut Vec<ToolResultDisplayLine>,
    text: &str,
    tone: ToolResultDisplayTone,
) {
    if lines.len() >= MAX_DIFF_LINES {
        return;
    }
    lines.push(ToolResultDisplayLine {
        text: truncate_display(text, MAX_DIFF_LINE_WIDTH),
        tone,
    });
}

fn format_unified_diff_lines(
    structured_patch: &[ToolResultDisplayHunk],
) -> Vec<ToolResultDisplayLine> {
    let mut lines = Vec::new();
    for hunk in structured_patch {
        let mut old_line = hunk.old_start;
        let mut new_line = hunk.new_start;
        for raw_line in &hunk.lines {
            let marker = diff_marker(raw_line);
            let line_label = if marker == '+' { new_line } else { old_line };
            // One column of line numbers only: old and new numbers side by side would push the
            // text out of a narrow terminal.
            append_diff_line(
                &mut lines,
                &format!("{line_label:>4} {raw_line}"),
                tone_for_diff_marker(marker),
            );
            if marker != '+' {
                old_line += 1;
            }
            if marker != '-' {
                new_line += 1;
            }
        }
    }
    lines
}

fn append_truncation_line(lines: &mut Vec<ToolResultDisplayLine>) {
    if lines.len() >= MAX_DIFF_LINES {
        lines[MAX_DIFF_LINES - 1] = ToolResultDisplayLine {
            text: "... diff truncated".to_string(),
            tone: ToolResultDisplayTone::Meta,
        };
        return;
    }
    append_diff_line(lines, "... diff truncated", ToolResultDisplayTone::Meta);
}

fn diff_marker(line: &str) -> char {
    if line.starts_with('+') {
        '+'
    } else if line.starts_with('-') {
        '-'
    } else {
        ' '
    }
}

fn tone_for_diff_marker(marker: char) -> ToolResultDisplayTone {
    match marker {
        '+' => ToolResultDisplayTone::Addition,
        '-' => ToolResultDisplayTone::Deletion,
        _ => ToolResultDisplayTone::Context,
    }
}

fn diff_source_line_count(structured_patch: &[ToolResultDisplayHunk]) -> usize {
    structured_patch.iter().map(|hunk| hunk.lines.len()).sum()
}

fn format_unified_patch(display: &Map<String, Value>) -> Option<String> {
    let hunks = array_field(display, "structuredPatch");
    if hunks.is_empty() {
        return None;
    }
    let file_path = sanitize_patch_path(string_field(display, "filePath").unwrap_or("file"));
    let mut patch_lines = vec![format!("--- {file_path}"), format!("+++ {file_path}")];
    let empty = Map::new();
    for hunk in hunks {
        let record = hunk.as_object().unwrap_or(&empty);
        let number = |key: &str| number_field(record, key).unwrap_or(0.0);
        patch_lines.push(format!(
            "@@ -{},{} +{},{} @@",
            zc_json::number::to_js_string(number("oldStart")),
            zc_json::number::to_js_string(number("oldLines")),
            zc_json::number::to_js_string(number("newStart")),
            zc_json::number::to_js_string(number("newLines")),
        ));
        patch_lines.extend(string_array_field(record, "lines"));
    }
    Some(patch_lines.join("\n"))
}

fn sanitize_patch_path(file_path: &str) -> String {
    file_path.replace(['\r', '\n'], " ")
}

fn structured_patch_field(record: &Map<String, Value>) -> Vec<ToolResultDisplayHunk> {
    let empty = Map::new();
    array_field(record, "structuredPatch")
        .iter()
        .filter_map(|hunk| {
            let record = hunk.as_object().unwrap_or(&empty);
            Some(ToolResultDisplayHunk {
                lines: string_array_field(record, "lines"),
                new_lines: number_field(record, "newLines")? as i64,
                new_start: number_field(record, "newStart")? as i64,
                old_lines: number_field(record, "oldLines")? as i64,
                old_start: number_field(record, "oldStart")? as i64,
            })
        })
        .collect()
}

fn array_field<'a>(record: &'a Map<String, Value>, key: &str) -> &'a [Value] {
    record
        .get(key)
        .and_then(Value::as_array)
        .map_or(&[], Vec::as_slice)
}

fn string_array_field(record: &Map<String, Value>, key: &str) -> Vec<String> {
    array_field(record, key)
        .iter()
        .filter_map(|item| item.as_str().map(str::to_string))
        .collect()
}

/// `stringField`: a non-empty string.
fn string_field<'a>(record: &'a Map<String, Value>, key: &str) -> Option<&'a str> {
    record
        .get(key)
        .and_then(Value::as_str)
        .filter(|text| !text.is_empty())
}

/// `numberField`: a finite number.
fn number_field(record: &Map<String, Value>, key: &str) -> Option<f64> {
    record
        .get(key)
        .and_then(Value::as_f64)
        .filter(|number| number.is_finite())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn rows(display: &ToolResultDisplay) -> Value {
        json!(
            display
                .lines
                .iter()
                .map(|line| json!({"text": line.text, "tone": line.tone}))
                .collect::<Vec<_>>()
        )
    }

    /// The rows the original printed (lanes/t3/file_tools_probe.ts, `lines` of W4, E5, W8).
    #[test]
    fn the_rows_are_the_originals() {
        let display = json!({"kind": "file_diff", "filePath": "/w/b.txt", "additions": 2, "deletions": 1, "structuredPatch": [{"oldStart": 1, "oldLines": 2, "newStart": 1, "newLines": 3, "lines": [" one", "-two", "+2", "+three"]}], "truncated": false});
        let formatted = format_file_diff_display(display.as_object().unwrap());
        assert_eq!(
            rows(&formatted),
            json!([{"text": "   1  one", "tone": "context"}, {"text": "   2 -two", "tone": "deletion"}, {"text": "   2 +2", "tone": "addition"}, {"text": "   3 +three", "tone": "addition"}])
        );
        assert_eq!(formatted.file_path.as_deref(), Some("/w/b.txt"));
        assert_eq!(formatted.truncated, Some(false));
        assert_eq!(
            formatted.diff.as_deref(),
            Some("--- /w/b.txt\n+++ /w/b.txt\n@@ -1,2 +1,3 @@\n one\n-two\n+2\n+three")
        );

        let replace_all = json!({"filePath": "/w/e.txt", "structuredPatch": [{"oldStart": 1, "oldLines": 3, "newStart": 1, "newLines": 3, "lines": ["-alpha beta", "-gamma beta", "+alpha B", "+gamma B", " DELTA"]}], "truncated": false});
        assert_eq!(
            rows(&format_file_diff_display(replace_all.as_object().unwrap())),
            json!([{"text": "   1 -alpha beta", "tone": "deletion"}, {"text": "   2 -gamma beta", "tone": "deletion"}, {"text": "   1 +alpha B", "tone": "addition"}, {"text": "   2 +gamma B", "tone": "addition"}, {"text": "   3  DELTA", "tone": "context"}])
        );

        let mut lines = vec![" line 1".to_string()];
        for n in 2..=30 {
            if n % 2 == 0 {
                lines.push(format!("-line {n}"));
                lines.push(format!("+LINE {n}"));
            } else {
                lines.push(format!(" line {n}"));
            }
        }
        let long = json!({"filePath": "/w/long.txt", "structuredPatch": [{"oldStart": 1, "oldLines": 30, "newStart": 1, "newLines": 30, "lines": lines}], "truncated": false});
        let formatted = format_file_diff_display(long.as_object().unwrap());
        assert_eq!(
            rows(&formatted),
            json!([
                {"text": "   1  line 1", "tone": "context"}, {"text": "   2 -line 2", "tone": "deletion"},
                {"text": "   2 +LINE 2", "tone": "addition"}, {"text": "   3  line 3", "tone": "context"},
                {"text": "   4 -line 4", "tone": "deletion"}, {"text": "   4 +LINE 4", "tone": "addition"},
                {"text": "   5  line 5", "tone": "context"}, {"text": "   6 -line 6", "tone": "deletion"},
                {"text": "   6 +LINE 6", "tone": "addition"}, {"text": "   7  line 7", "tone": "context"},
                {"text": "   8 -line 8", "tone": "deletion"}, {"text": "... diff truncated", "tone": "meta"}
            ])
        );
        assert_eq!(formatted.truncated, Some(true));
    }
}
