//! Port of `apps/zcode-cli/packages/tui/src/app-tool-components.tsx`: how one tool call is drawn.
//!
//! The React component becomes its rows: [`tool_transcript_part_rows`] returns the text of each
//! row and the palette role it is drawn in, and the screen paints them (one empty row above, as
//! the component's `marginTop: 1`). A structured patch is drawn through its display lines here;
//! the side-by-side Shiki diff view of wide terminals is not carried (no highlighter in the port).
//!
//! Deviation ordered by the user (BRIEF-24, 2026-12-02): the screen draws the rows of the tools
//! of [`shows_full_output`] (Bash, TaskOutput) with [`screen_tool_part_rows`], which puts EVERY
//! line of the part's output under `output:`, wrapped by cluster to the width with the output
//! indent on each continuation row, blank lines kept. The original's component
//! ([`tool_transcript_part_rows`], [`restored_output_lines`]) shows the first eight lines, each
//! cut to the width with `...`, blank ones dropped, then `[truncated N lines]`, and offers no key
//! or click to unfold them (lanes/t3/bash_output_probe.ts R1: `seq 1 500` reopened shows 1 to 8
//! and `[truncated 492 lines]`). Every other tool keeps the original's rows.

use zc_term::wrap::{self, Span, WrapMode, WrapOptions};

use crate::app_model::{
    ToolPartStatus, ToolResultDisplayLine, ToolResultDisplayTone, ToolTranscriptPart,
};
use crate::app_terminal_width::truncate_display;

/// The tools whose rows show their whole output on the screen (the user's order, BRIEF-24).
pub const FULL_OUTPUT_TOOLS: [&str; 2] = ["Bash", "TaskOutput"];

const MAX_OUTPUT_LINES: usize = 8;
const OUTPUT_LINE_INDENT_WIDTH: usize = 4;
const TOOL_DETAIL_INDENT: &str = "  ";
const TOOL_OUTPUT_LINE_INDENT: &str = "    ";

/// The palette role of a row.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ToolRowTone {
    /// `palette.muted`.
    Muted,
    /// `palette.success` (a completed call without a title).
    Success,
    /// `palette.danger` (a failed call, the error row).
    Danger,
    /// `palette.accent` (a running call without a title).
    Accent,
    /// `palette.warning` (a pending call without a title).
    Warning,
    /// A diff row: added.
    DiffAdded,
    /// A diff row: removed.
    DiffRemoved,
    /// A diff row: header or hunk line.
    DiffMeta,
    /// A diff row: context.
    DiffContext,
}

/// One drawn row.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ToolRow {
    /// The text.
    pub text: String,
    /// The role.
    pub tone: ToolRowTone,
}

/// The rows of a tool part at `terminal_width` columns: the title (muted when the part has one,
/// else `Tool <name> <status>` in the status colour), the detail rows, the result display, up to
/// eight output rows under `output:`, and the error.
pub fn tool_transcript_part_rows(part: &ToolTranscriptPart, terminal_width: usize) -> Vec<ToolRow> {
    let output_rows = part
        .output
        .as_deref()
        .map(|output| restored_output_lines(output, terminal_width))
        .unwrap_or_default()
        .into_iter()
        .map(|line| format!("{TOOL_OUTPUT_LINE_INDENT}{line}"))
        .collect();
    rows_with_output(part, output_rows)
}

/// Whether the screen shows every line of `tool_name`'s output ([`FULL_OUTPUT_TOOLS`]).
pub fn shows_full_output(tool_name: &str) -> bool {
    FULL_OUTPUT_TOOLS.contains(&tool_name)
}

/// The rows the screen draws for a tool part: [`tool_transcript_part_rows`], except that a tool
/// of [`shows_full_output`] shows its whole output ([`full_output_rows`]; the user's order,
/// see the module text). Every row fits `terminal_width` columns except the title, detail,
/// result and error rows, which the screen wraps as before.
pub fn screen_tool_part_rows(part: &ToolTranscriptPart, terminal_width: usize) -> Vec<ToolRow> {
    if !shows_full_output(&part.tool_name) {
        return tool_transcript_part_rows(part, terminal_width);
    }
    let output_rows = part
        .output
        .as_deref()
        .map(|output| full_output_rows(output, terminal_width))
        .unwrap_or_default();
    rows_with_output(part, output_rows)
}

/// Every line of `output`, each under the output indent and wrapped by cluster at
/// `terminal_width` columns (the indent repeated on each continuation row; nothing trimmed or
/// cut; tabs expanded to stops of four columns from the row's start, control characters dropped
/// as the grid requires). A final newline ends the last line and opens no row; an output of
/// blank lines only has no rows, as the original's component draws none for it.
pub fn full_output_rows(output: &str, terminal_width: usize) -> Vec<String> {
    let width = terminal_width
        .saturating_sub(OUTPUT_LINE_INDENT_WIDTH)
        .max(1);
    let mut lines: Vec<&str> = output
        .split('\n')
        .map(|line| line.strip_suffix('\r').unwrap_or(line))
        .collect();
    if lines.last() == Some(&"") {
        lines.pop();
    }
    if lines.iter().all(|line| line.trim().is_empty()) {
        return Vec::new();
    }
    let options = WrapOptions {
        mode: WrapMode::Char,
        tab_width: OUTPUT_LINE_INDENT_WIDTH,
        trim_wrapped: false,
    };
    let mut rows = Vec::with_capacity(lines.len());
    for line in lines {
        for piece in wrap::wrap_with(&[Span::plain(line)], width, &options) {
            rows.push(format!("{TOOL_OUTPUT_LINE_INDENT}{}", piece.text()));
        }
    }
    rows
}

/// The rows of `part` with `output_rows` (whole row texts, indent included) under `output:`.
fn rows_with_output(part: &ToolTranscriptPart, output_rows: Vec<String>) -> Vec<ToolRow> {
    let mut rows = Vec::new();
    let title = part
        .title
        .clone()
        .unwrap_or_else(|| format!("Tool {} {}", part.tool_name, part.status.as_str()));
    rows.push(ToolRow {
        text: title,
        tone: if part.title.is_some() {
            ToolRowTone::Muted
        } else {
            color_for_status(part.status)
        },
    });
    for line in &part.detail_lines {
        rows.push(ToolRow {
            text: format!("{TOOL_DETAIL_INDENT}{line}"),
            tone: ToolRowTone::Muted,
        });
    }
    if let Some(display) = &part.result_display {
        if let Some(title) = &display.title {
            rows.push(ToolRow {
                text: format!("{TOOL_DETAIL_INDENT}{title}"),
                tone: ToolRowTone::Muted,
            });
        }
        for line in &display.lines {
            rows.push(ToolRow {
                text: format!("{TOOL_DETAIL_INDENT}{}", line.text),
                tone: tone_for_diff_line(line),
            });
        }
    }
    if !output_rows.is_empty() {
        rows.push(ToolRow {
            text: format!("{TOOL_DETAIL_INDENT}output:"),
            tone: ToolRowTone::Muted,
        });
        for text in output_rows {
            rows.push(ToolRow {
                text,
                tone: ToolRowTone::Muted,
            });
        }
    }
    if let Some(error) = &part.error {
        rows.push(ToolRow {
            text: error.clone(),
            tone: ToolRowTone::Danger,
        });
    }
    rows
}

/// The colour of a status.
pub fn color_for_status(status: ToolPartStatus) -> ToolRowTone {
    match status {
        ToolPartStatus::Completed => ToolRowTone::Success,
        ToolPartStatus::Failed => ToolRowTone::Danger,
        ToolPartStatus::Running => ToolRowTone::Accent,
        ToolPartStatus::Pending => ToolRowTone::Warning,
    }
}

fn tone_for_diff_line(line: &ToolResultDisplayLine) -> ToolRowTone {
    match line.tone {
        ToolResultDisplayTone::Addition => ToolRowTone::DiffAdded,
        ToolResultDisplayTone::Deletion => ToolRowTone::DiffRemoved,
        ToolResultDisplayTone::Meta => ToolRowTone::DiffMeta,
        ToolResultDisplayTone::Context => ToolRowTone::DiffContext,
    }
}

/// The first eight output lines cut to the width, a `[truncated N lines]` row when there are
/// more, blank rows dropped.
pub fn restored_output_lines(output: &str, terminal_width: usize) -> Vec<String> {
    let width = terminal_width
        .saturating_sub(OUTPUT_LINE_INDENT_WIDTH)
        .max(20);
    let lines: Vec<&str> = output
        .split('\n')
        .map(|line| line.strip_suffix('\r').unwrap_or(line))
        .collect();
    let mut visible: Vec<String> = lines
        .iter()
        .take(MAX_OUTPUT_LINES)
        .map(|line| truncate_display(line, width))
        .collect();
    if lines.len() > MAX_OUTPUT_LINES {
        visible.push(format!(
            "[truncated {} lines]",
            lines.len() - MAX_OUTPUT_LINES
        ));
    }
    visible
        .into_iter()
        .filter(|line| !line.trim().is_empty())
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn part(title: Option<&str>, status: ToolPartStatus) -> ToolTranscriptPart {
        ToolTranscriptPart {
            detail_lines: vec!["offset: 3".to_string()],
            error: None,
            output: None,
            result_display: None,
            status,
            title: title.map(str::to_string),
            tool_call_id: "c".to_string(),
            tool_name: "Read".to_string(),
        }
    }

    #[test]
    fn a_titled_row_is_muted_and_an_untitled_one_shows_its_status() {
        let rows = tool_transcript_part_rows(&part(Some("Read a.rs"), ToolPartStatus::Running), 80);
        assert_eq!(
            rows[0],
            ToolRow {
                text: "Read a.rs".to_string(),
                tone: ToolRowTone::Muted
            }
        );
        assert_eq!(rows[1].text, "  offset: 3");
        let mut failed = part(None, ToolPartStatus::Failed);
        failed.error = Some("File does not exist.".to_string());
        let rows = tool_transcript_part_rows(&failed, 80);
        assert_eq!(rows[0].text, "Tool Read failed");
        assert_eq!(rows[0].tone, ToolRowTone::Danger);
        assert_eq!(rows.last().unwrap().text, "File does not exist.");
    }

    #[test]
    fn output_shows_eight_lines_and_a_truncation_row() {
        let output: Vec<String> = (1..=10).map(|n| format!("line {n}")).collect();
        let lines = restored_output_lines(&output.join("\n"), 80);
        assert_eq!(lines.len(), 9);
        assert_eq!(lines[8], "[truncated 2 lines]");
        assert_eq!(restored_output_lines("a\n\n  \nb", 80), ["a", "b"]);
    }

    fn bash(output: &str) -> ToolTranscriptPart {
        ToolTranscriptPart {
            detail_lines: vec!["command: seq 1 500".to_string()],
            error: None,
            output: Some(output.to_string()),
            result_display: None,
            status: ToolPartStatus::Completed,
            title: None,
            tool_call_id: "c".to_string(),
            tool_name: "Bash".to_string(),
        }
    }

    /// The user's order (BRIEF-24), not the original: every line of a Bash output, where the
    /// original's component shows eight and `[truncated 492 lines]`.
    #[test]
    fn a_bash_row_on_the_screen_shows_every_line_of_its_output() {
        let lines: Vec<String> = (1..=500).map(|n| n.to_string()).collect();
        let part = bash(&lines.join("\n"));
        let original = tool_transcript_part_rows(&part, 100);
        assert_eq!(original.len(), 2 + 1 + 9);
        assert_eq!(original.last().unwrap().text, "    [truncated 492 lines]");
        let rows = screen_tool_part_rows(&part, 100);
        let texts: Vec<&str> = rows.iter().map(|row| row.text.as_str()).collect();
        assert_eq!(texts.len(), 2 + 1 + 500);
        assert_eq!(
            texts[..4],
            [
                "Tool Bash completed",
                "  command: seq 1 500",
                "  output:",
                "    1"
            ]
        );
        assert_eq!(texts[502], "    500");
        assert!(
            rows.iter()
                .skip(2)
                .all(|row| row.tone == ToolRowTone::Muted)
        );
        // TaskOutput is drawn the same way; Read keeps the original's rows.
        let mut task = part.clone();
        task.tool_name = "TaskOutput".to_string();
        assert_eq!(screen_tool_part_rows(&task, 100).len(), 503);
        let mut read = part;
        read.tool_name = "Read".to_string();
        assert_eq!(
            screen_tool_part_rows(&read, 100),
            tool_transcript_part_rows(&read, 100)
        );
    }

    #[test]
    fn full_output_rows_wrap_long_lines_and_keep_every_character() {
        let long: String = (1..=60).map(|n| format!("w{n:03} ")).collect();
        let long = long.trim_end().to_string();
        assert_eq!(long.len(), 299);
        let rows = full_output_rows(&long, 100);
        assert_eq!(rows.len(), 4);
        assert!(rows.iter().all(|row| row.starts_with("    ")));
        assert_eq!(rows[0].len(), 100);
        let joined: String = rows.iter().map(|row| &row[4..]).collect();
        assert_eq!(joined, long);
        // Blank lines inside stay, a final newline opens no row, CR LF ends a line.
        assert_eq!(full_output_rows("a\n\nb\n", 80), ["    a", "    ", "    b"]);
        assert_eq!(full_output_rows("a\r\nb", 80), ["    a", "    b"]);
        assert!(full_output_rows("", 80).is_empty());
        assert!(full_output_rows("\n  \n", 80).is_empty());
        // Tabs expand to stops of four from the row's start; a narrow screen still has a column.
        assert_eq!(full_output_rows("a\tb", 80), ["    a   b"]);
        assert_eq!(full_output_rows("abc", 3), ["    a", "    b", "    c"]);
    }
}
