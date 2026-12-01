//! Port of `apps/zcode-cli/packages/core/src/agent/read-file-state-hydrator.ts` (200 lines):
//! rebuilds a reopened session's read-file state from the saved read-file states of its
//! completed tool parts, so that an Edit or Write after a resume needs no fresh Read while the
//! file is unchanged. The staleness check is not here: the Edit and Write handlers compare the
//! restored modification time, size and revision with the file (their stale guard).
//!
//! Differences:
//! - The caller selects the active messages (`activeSessionMessages(.., {
//!   includeCompactPreservedSegment: false })`: after the last compaction boundary, without its
//!   preserved segment, on the active branch) and hands in each assistant message's tool parts
//!   as [`HistoricalToolPart`]s in saved order; `session-history-hydrator.ts` is not ported.
//! - The restored entry's `sourceTool` is the port's [`ReadFileStateTool`]: Read, Write, Edit;
//!   the workflow draft tools (no such tool is ported) restore without one.

use serde_json::{Map, Value};

use crate::tool::path_normalization::ToolPathPlatform;
use crate::tool::read_file_state::{
    create_read_file_state_key, normalize_read_file_state_mtime_ms,
};
use crate::tool::read_file_state_metadata::{
    PersistedReadFileStateMetadata, PersistedReadFileStateTool, parse_read_file_state_metadata,
};
use crate::tool::types::{ReadFileStateEntry, ReadFileStateMap, ReadFileStateTool};

/// `ReadFileStateHydrationResult`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct ReadFileStateHydrationResult {
    /// Entries restored.
    pub restored_count: usize,
    /// Range Reads skipped (a range Read is the newest view only inside the run that made it).
    pub skipped_range_read_count: usize,
    /// Never counted (the original declares it and counts nothing).
    pub skipped_unreadable_edit_count: usize,
}

/// One tool part of a saved assistant message.
#[derive(Debug, Clone, Copy)]
pub struct HistoricalToolPart<'a> {
    /// The part id (parts with the same id: the later one counts, in the earlier one's place).
    pub id: &'a str,
    /// The tool.
    pub tool: &'a str,
    /// The part completed with an output (`isCompletedToolPart`).
    pub completed: bool,
    /// The call's input (`state.input`).
    pub input: &'a Value,
    /// The completed part's metadata (`state.metadata`), when saved.
    pub metadata: Option<&'a Value>,
}

/// `hydrateReadFileStateFromSession` over the active assistant messages' tool parts, oldest
/// first: the map is cleared, then every completed Read with a whole-file input and whole-file
/// metadata, and every Write, Edit or workflow draft whose metadata names the same tool, sets
/// the whole-file entry of its path.
pub fn hydrate_read_file_state(
    assistant_messages: &[Vec<HistoricalToolPart<'_>>],
    read_file_state: &mut ReadFileStateMap,
) -> ReadFileStateHydrationResult {
    *read_file_state = ReadFileStateMap::new();
    let mut result = ReadFileStateHydrationResult::default();
    for message in assistant_messages {
        for part in dedupe_parts(message) {
            if !part.completed {
                continue;
            }
            let restored = match part.tool {
                "Read" => restore_read_tool_state(read_file_state, &part, &mut result),
                "Write" => restore_metadata_tool_state(
                    read_file_state,
                    &part,
                    PersistedReadFileStateTool::Write,
                ),
                "Edit" => restore_metadata_tool_state(
                    read_file_state,
                    &part,
                    PersistedReadFileStateTool::Edit,
                ),
                "CreateWorkflow" => restore_metadata_tool_state(
                    read_file_state,
                    &part,
                    PersistedReadFileStateTool::CreateWorkflow,
                ),
                "AmendWorkflow" => restore_metadata_tool_state(
                    read_file_state,
                    &part,
                    PersistedReadFileStateTool::AmendWorkflow,
                ),
                "FillWorkflowHole" => restore_metadata_tool_state(
                    read_file_state,
                    &part,
                    PersistedReadFileStateTool::FillWorkflowHole,
                ),
                _ => false,
            };
            if restored {
                result.restored_count += 1;
            }
        }
    }
    result
}

fn restore_read_tool_state(
    read_file_state: &mut ReadFileStateMap,
    part: &HistoricalToolPart<'_>,
    result: &mut ReadFileStateHydrationResult,
) -> bool {
    let Some(input) = part.input.as_object() else {
        return false;
    };
    if !is_full_window_input(input) {
        result.skipped_range_read_count += 1;
        return false;
    }
    let Some(metadata) = part.metadata.and_then(parse_read_file_state_metadata) else {
        return false;
    };
    if metadata.tool != PersistedReadFileStateTool::Read || !is_full_window(&metadata) {
        return false;
    }
    set_full_read_state(read_file_state, &metadata);
    true
}

fn restore_metadata_tool_state(
    read_file_state: &mut ReadFileStateMap,
    part: &HistoricalToolPart<'_>,
    expected: PersistedReadFileStateTool,
) -> bool {
    let Some(metadata) = part.metadata.and_then(parse_read_file_state_metadata) else {
        return false;
    };
    if metadata.tool != expected || !is_full_window(&metadata) {
        return false;
    }
    set_full_read_state(read_file_state, &metadata);
    true
}

/// `setFullReadState`: the whole-file key of the path; `readAt` is `new Date(readAtMs)`
/// (whole milliseconds toward zero), the modification time floored.
fn set_full_read_state(
    read_file_state: &mut ReadFileStateMap,
    metadata: &PersistedReadFileStateMetadata,
) {
    let source_tool = match metadata.tool {
        PersistedReadFileStateTool::Read => Some(ReadFileStateTool::Read),
        PersistedReadFileStateTool::Write => Some(ReadFileStateTool::Write),
        PersistedReadFileStateTool::Edit => Some(ReadFileStateTool::Edit),
        PersistedReadFileStateTool::CreateWorkflow
        | PersistedReadFileStateTool::AmendWorkflow
        | PersistedReadFileStateTool::FillWorkflowHole => None,
    };
    read_file_state.set(
        create_read_file_state_key(&metadata.path, Some(1), None, ToolPathPlatform::Posix),
        ReadFileStateEntry {
            path: metadata.path.clone(),
            content: metadata.content.clone(),
            offset: None,
            limit: None,
            is_partial_view: metadata.is_partial_view,
            read_at: metadata.read_at_ms.trunc() as i64,
            source_tool,
            revision_id: Some(metadata.revision_id.clone()),
            mtime_ms: normalize_read_file_state_mtime_ms(Some(metadata.mtime_ms)),
            size_bytes: Some(metadata.size_bytes as i64),
        },
    );
}

/// `isHistoricalFullReadWindow` of a Read input: `(offset ?? 1) <= 1` and no `limit` (a
/// present `limit` of any value, `null` included, is a range). A non-number `offset` compares
/// as JavaScript's `<=` does: `null` is the default 1, a boolean 0 or 1, a string its number;
/// an array or object (never a saved Read input: the schema refuses it) counts as a range.
fn is_full_window_input(input: &Map<String, Value>) -> bool {
    let offset_ok = match input.get("offset") {
        None | Some(Value::Null) | Some(Value::Bool(_)) => true,
        Some(Value::Number(number)) => number.as_f64().is_some_and(|offset| offset <= 1.0),
        Some(Value::String(text)) => zc_json::number::parse_js_number(text) <= 1.0,
        Some(Value::Array(_)) | Some(Value::Object(_)) => false,
    };
    offset_ok && !input.contains_key("limit")
}

/// `isHistoricalFullReadWindow` of a parsed record.
fn is_full_window(metadata: &PersistedReadFileStateMetadata) -> bool {
    metadata.offset.unwrap_or(1.0) <= 1.0 && metadata.limit.is_none()
}

/// `dedupeParts`: one part per id, the later one in the earlier one's place.
fn dedupe_parts<'a>(parts: &[HistoricalToolPart<'a>]) -> Vec<HistoricalToolPart<'a>> {
    let mut out: Vec<HistoricalToolPart<'a>> = Vec::new();
    for part in parts {
        match out.iter_mut().find(|kept| kept.id == part.id) {
            Some(kept) => *kept = *part,
            None => out.push(*part),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tool::read_file_state_metadata::{
        create_read_file_state_metadata_from_entry, parse_read_file_state_metadata,
    };
    use serde_json::json;

    /// A saved record as lanes/t3/result_fields_probe.ts part A printed it (key order, the
    /// range Read's offset and limit), with stand-in times.
    fn record(tool: &str, path: &str, content: &str, range: Option<(i64, i64)>) -> Value {
        let mut out = json!({ "schemaVersion": 1, "tool": tool, "path": path, "content": content });
        if let Some((offset, limit)) = range {
            out["offset"] = json!(offset);
            out["limit"] = json!(limit);
        }
        out["isPartialView"] = json!(false);
        out["readAtMs"] = json!(1_796_000_000_123i64);
        out["revisionId"] = json!(format!("mtime:1796000000000:size:{}", content.len()));
        out["mtimeMs"] = json!(1_796_000_000_000i64);
        out["sizeBytes"] = json!(content.len());
        json!({ "readFileState": out })
    }

    /// Part B of the probe: the six parts of part A give 5 restored, 1 range Read skipped, two
    /// whole-file entries in first-set order (a.txt from the Reads, b.txt from the Edit).
    #[test]
    fn the_saved_parts_restore_as_the_original() {
        let (a, b) = ("/w/a.txt", "/w/b.txt");
        let whole = "alpha\nbeta\ngamma\n";
        let metadata = [
            record("Read", a, whole, None),
            record("Read", a, "beta", Some((2, 1))),
            record("Read", a, whole, None),
            record("Write", b, "one\ntwo\n", None),
            record("Edit", b, "one\nthree\n", None),
            record("Read", a, whole, None),
        ];
        let inputs = [
            json!({ "file_path": a }),
            json!({ "file_path": a, "offset": 2, "limit": 1 }),
            json!({ "file_path": a }),
            json!({ "file_path": b, "content": "one\ntwo\n" }),
            json!({ "file_path": b, "old_string": "two", "new_string": "three" }),
            json!({ "file_path": a, "offset": 1 }),
        ];
        let tools = ["Read", "Read", "Read", "Write", "Edit", "Read"];
        let ids = ["p0", "p1", "p2", "p3", "p4", "p5"];
        let parts: Vec<HistoricalToolPart<'_>> = (0..6)
            .map(|index| HistoricalToolPart {
                id: ids[index],
                tool: tools[index],
                completed: true,
                input: &inputs[index],
                metadata: Some(&metadata[index]),
            })
            .collect();
        let mut state = ReadFileStateMap::new();
        let result = hydrate_read_file_state(std::slice::from_ref(&parts), &mut state);
        assert_eq!(
            result,
            ReadFileStateHydrationResult {
                restored_count: 5,
                skipped_range_read_count: 1,
                skipped_unreadable_edit_count: 0,
            }
        );
        let entries: Vec<(&str, &str, Option<ReadFileStateTool>)> = state
            .values()
            .map(|entry| {
                (
                    entry.path.as_str(),
                    entry.content.as_str(),
                    entry.source_tool,
                )
            })
            .collect();
        assert_eq!(
            entries,
            [
                (a, whole, Some(ReadFileStateTool::Read)),
                (b, "one\nthree\n", Some(ReadFileStateTool::Edit)),
            ]
        );
        let entry = state
            .get(&create_read_file_state_key(
                a,
                Some(1),
                None,
                ToolPathPlatform::Posix,
            ))
            .unwrap();
        assert_eq!(
            (
                entry.read_at,
                entry.mtime_ms,
                entry.size_bytes,
                entry.offset,
                entry.limit
            ),
            (
                1_796_000_000_123,
                Some(1_796_000_000_000.0),
                Some(17),
                None,
                None
            )
        );
        assert_eq!(
            entry.revision_id.as_deref(),
            Some("mtime:1796000000000:size:17")
        );

        // A part that did not complete, a Write whose record names Edit, a record without its
        // revision, and a later part with the same id (it counts, in the earlier one's place).
        let wrong = record("Edit", b, "x", None);
        let mut bare = record("Read", a, whole, None);
        bare["readFileState"]["revisionId"] = json!("");
        let replaced = record("Read", a, "replaced", None);
        let more = [
            HistoricalToolPart {
                completed: false,
                ..parts[0]
            },
            HistoricalToolPart {
                metadata: Some(&wrong),
                ..parts[3]
            },
            HistoricalToolPart {
                metadata: Some(&bare),
                ..parts[0]
            },
            HistoricalToolPart {
                metadata: Some(&replaced),
                id: "p9",
                ..parts[0]
            },
            HistoricalToolPart {
                metadata: Some(&metadata[0]),
                id: "p9",
                ..parts[0]
            },
        ];
        let result = hydrate_read_file_state(&[more[..3].to_vec()], &mut state);
        assert_eq!((result.restored_count, state.len()), (0, 0));
        let result = hydrate_read_file_state(&[more[3..].to_vec()], &mut state);
        assert_eq!(
            (
                result.restored_count,
                state.values().next().unwrap().content.as_str()
            ),
            (1, whole)
        );
    }

    /// The record's key order and numbers (probe part A), from an entry and back.
    #[test]
    fn a_record_is_written_and_parsed_as_the_original() {
        let entry = ReadFileStateEntry {
            path: "/w/a.txt".to_string(),
            content: "beta".to_string(),
            offset: Some(2),
            limit: Some(1),
            is_partial_view: false,
            read_at: 5,
            source_tool: Some(ReadFileStateTool::Read),
            revision_id: Some("mtime:1796000000000:size:17".to_string()),
            mtime_ms: Some(1_796_000_000_000.0),
            size_bytes: Some(17),
        };
        let made = create_read_file_state_metadata_from_entry(
            1_796_000_000_123,
            Some(&entry),
            PersistedReadFileStateTool::Read,
        )
        .unwrap();
        let text = zc_json::stringify::to_string(&made.to_value());
        assert_eq!(
            text,
            r#"{"schemaVersion":1,"tool":"Read","path":"/w/a.txt","content":"beta","offset":2,"limit":1,"isPartialView":false,"readAtMs":1796000000123,"revisionId":"mtime:1796000000000:size:17","mtimeMs":1796000000000,"sizeBytes":17}"#
        );
        let parsed = parse_read_file_state_metadata(&json!({ "readFileState": made.to_value() }));
        assert_eq!(parsed, Some(made));
        let unrevised = ReadFileStateEntry {
            revision_id: None,
            ..entry.clone()
        };
        let untimed = ReadFileStateEntry {
            mtime_ms: None,
            ..entry
        };
        for entry in [unrevised, untimed] {
            assert_eq!(
                create_read_file_state_metadata_from_entry(
                    1,
                    Some(&entry),
                    PersistedReadFileStateTool::Read
                ),
                None
            );
        }
        let fill = json!({ "readFileState": { "schemaVersion": 1, "tool": "FillWorkflowHole" } });
        assert_eq!(parse_read_file_state_metadata(&fill), None);
    }
}
