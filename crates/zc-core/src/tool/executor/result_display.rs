//! Port of `apps/zcode-cli/packages/core/src/tool/executor/result-display.ts`: the display
//! payload a tool result carries next to its model content (the UI's view of the result).
//!
//! Ported: the dispatcher's file-diff branch, which every file-changing tool reaches (an output
//! with a string `filePath` and a `structuredPatch` of hunks), with its bounds (at most 8 hunks and
//! 160 lines, then `truncated`). Not ported yet, so [`create_tool_result_display`] answers `None`
//! for them: Bash (`createBashResultDisplay`, bash-result-display.ts of the command lane), the
//! computer-use, node REPL, workflow, MCP, SendMessage, TaskStop, TaskOutput and
//! RespondToCoordinator displays. The terminal UI draws only the file diff of these
//! (`resultDisplayFromPayload` reads `kind: "file_diff"` alone), so the chat screen loses nothing
//! by their absence.

use serde_json::Value;
use zc_contracts::tools::tool_result_metadata::{
    FileDiffToolResultDisplayPayload, ToolResultDisplayDiffHunk, ToolResultDisplayPayload,
};
use zc_contracts::tools::write::DiffHunk;

use crate::tool::diff::count_patch_lines;

const MAX_DISPLAY_DIFF_HUNKS: usize = 8;
const MAX_DISPLAY_DIFF_LINES: usize = 160;

/// The display payload of a successful call of `tool_name` with `output`, when it has one.
pub fn create_tool_result_display(
    tool_name: &str,
    output: &Value,
) -> Option<ToolResultDisplayPayload> {
    if tool_name == "Bash" {
        // createBashResultDisplay: not ported yet (see the module text).
        return None;
    }
    let record = output.as_object()?;
    let file_path = record.get("filePath")?.as_str()?;
    let structured_patch = record.get("structuredPatch")?.as_array()?;
    let hunks: Vec<DiffHunk> = structured_patch.iter().filter_map(diff_hunk).collect();
    if hunks.is_empty() {
        return None;
    }
    let (additions, deletions) = count_patch_lines(&hunks);
    let (patch, truncated) = bound_diff_hunks(&hunks);
    Some(ToolResultDisplayPayload::FileDiff(
        FileDiffToolResultDisplayPayload {
            file_path: file_path.to_string(),
            additions: additions as i64,
            deletions: deletions as i64,
            structured_patch: patch,
            truncated: Some(truncated),
        },
    ))
}

/// `isDiffHunk`: numeric positions and counts and string lines (anything else is skipped).
fn diff_hunk(value: &Value) -> Option<DiffHunk> {
    let record = value.as_object()?;
    let number = |key: &str| record.get(key)?.as_f64().map(|n| n as i64);
    let lines = record
        .get("lines")?
        .as_array()?
        .iter()
        .map(|line| line.as_str().map(str::to_string))
        .collect::<Option<Vec<String>>>()?;
    Some(DiffHunk {
        old_start: number("oldStart")?,
        old_lines: number("oldLines")?,
        new_start: number("newStart")?,
        new_lines: number("newLines")?,
        lines,
    })
}

/// At most [`MAX_DISPLAY_DIFF_HUNKS`] hunks and [`MAX_DISPLAY_DIFF_LINES`] lines in all; a cut
/// hunk is the last one.
fn bound_diff_hunks(hunks: &[DiffHunk]) -> (Vec<ToolResultDisplayDiffHunk>, bool) {
    let mut bounded = Vec::new();
    let mut remaining_lines = MAX_DISPLAY_DIFF_LINES;
    let mut truncated = hunks.len() > MAX_DISPLAY_DIFF_HUNKS;
    for hunk in hunks.iter().take(MAX_DISPLAY_DIFF_HUNKS) {
        if remaining_lines == 0 {
            truncated = true;
            break;
        }
        let lines: Vec<String> = hunk.lines.iter().take(remaining_lines).cloned().collect();
        let cut = lines.len() < hunk.lines.len();
        remaining_lines -= lines.len();
        bounded.push(ToolResultDisplayDiffHunk {
            old_start: hunk.old_start,
            old_lines: hunk.old_lines,
            new_start: hunk.new_start,
            new_lines: hunk.new_lines,
            lines,
        });
        if cut {
            truncated = true;
            break;
        }
    }
    (bounded, truncated)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn a_file_change_becomes_a_bounded_file_diff() {
        // lanes/t3/file_tools_probe.ts, W4: the display the original made.
        let output = json!({"type": "update", "filePath": "/w/b.txt", "content": "one\n2\nthree\n", "structuredPatch": [{"oldStart": 1, "oldLines": 2, "newStart": 1, "newLines": 3, "lines": [" one", "-two", "+2", "+three"]}], "originalFile": "one\ntwo\n", "userModified": false});
        assert_eq!(
            serde_json::to_value(create_tool_result_display("Write", &output)).unwrap(),
            json!({"kind": "file_diff", "filePath": "/w/b.txt", "additions": 2, "deletions": 1, "structuredPatch": [{"oldStart": 1, "oldLines": 2, "newStart": 1, "newLines": 3, "lines": [" one", "-two", "+2", "+three"]}], "truncated": false})
        );
        // A created file has no hunks, so no display (W1).
        let created = json!({"type": "create", "filePath": "/w/a.txt", "structuredPatch": []});
        assert_eq!(create_tool_result_display("Write", &created), None);
        assert_eq!(create_tool_result_display("Bash", &output), None);
        assert_eq!(create_tool_result_display("Read", &json!("text")), None);
        // 9 hunks of 30 lines: 8 hunks would be 240 lines, so the sixth is cut at 160.
        let hunk = json!({"oldStart": 1, "oldLines": 30, "newStart": 1, "newLines": 30, "lines": vec!["+x"; 30]});
        let many = json!({"filePath": "/w/m", "structuredPatch": vec![hunk; 9]});
        let Some(ToolResultDisplayPayload::FileDiff(display)) =
            create_tool_result_display("Edit", &many)
        else {
            panic!("a file diff");
        };
        assert_eq!(display.additions, 270);
        assert_eq!(display.structured_patch.len(), 6);
        assert_eq!(display.structured_patch[5].lines.len(), 10);
        assert_eq!(display.truncated, Some(true));
    }
}
