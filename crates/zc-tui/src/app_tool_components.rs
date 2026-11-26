//! Port of `apps/zcode-cli/packages/tui/src/app-tool-components.tsx`: how one tool call is drawn.
//!
//! The React component becomes its rows: [`tool_transcript_part_rows`] returns the text of each
//! row and the palette role it is drawn in, and the screen paints them (one empty row above, as
//! the component's `marginTop: 1`). A structured patch is drawn through its display lines here;
//! the side-by-side Shiki diff view of wide terminals is not carried (no highlighter in the port).

use crate::app_model::{
    ToolPartStatus, ToolResultDisplayLine, ToolResultDisplayTone, ToolTranscriptPart,
};
use crate::app_terminal_width::truncate_display;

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
    let output_lines = part
        .output
        .as_deref()
        .map(|output| restored_output_lines(output, terminal_width))
        .unwrap_or_default();
    if !output_lines.is_empty() {
        rows.push(ToolRow {
            text: format!("{TOOL_DETAIL_INDENT}output:"),
            tone: ToolRowTone::Muted,
        });
        for line in output_lines {
            rows.push(ToolRow {
                text: format!("{TOOL_OUTPUT_LINE_INDENT}{line}"),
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
}
