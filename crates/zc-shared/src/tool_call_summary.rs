//! Port of `packages/shared/src/tool-call-summary.ts`: the compact summary line of a tool call
//! (primary text, input summary, line change statistics) and its status message ids.
//!
//! Differences from the TypeScript: the type guards `isCompactToolCall*State(state): state is
//! CompactToolCallState` return `bool`; [`CompactToolCallState::parse`] gives the narrowed
//! value.

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use zc_json::number::is_js_whitespace;

crate::wire_string_enum! {
    /// The state of a compact tool call.
    pub enum CompactToolCallState {
        /// `"input-available"`
        InputAvailable = "input-available",
        /// `"input-streaming"`
        InputStreaming = "input-streaming",
        /// `"output-available"`
        OutputAvailable = "output-available",
        /// `"output-denied"`
        OutputDenied = "output-denied",
        /// `"output-error"`
        OutputError = "output-error",
    }
}

impl CompactToolCallState {
    /// The state named by `value`, if any.
    pub fn parse(value: &str) -> Option<CompactToolCallState> {
        CompactToolCallState::ALL
            .iter()
            .copied()
            .find(|state| state.as_str() == value)
    }
}

/// What a tool call summary is computed from.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ToolCallSummarySource {
    /// The display title.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    /// The tool kind.
    pub kind: String,
    /// The tool input.
    pub input: Value,
    /// The tool output.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub output: Option<Value>,
    /// The raw payload.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub raw: Option<Value>,
}

/// Lines added and removed by an edit.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ToolCallChangeStat {
    /// Lines added.
    pub added: u64,
    /// Lines removed.
    pub removed: u64,
}

/// The summary of a tool call.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ToolCallSummary {
    /// The primary text.
    pub primary_text: String,
    /// The input summary.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub secondary_text: Option<String>,
    /// The line change statistics of an edit.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub change_stat: Option<ToolCallChangeStat>,
}

fn is_tool_call_running_state(state: CompactToolCallState) -> bool {
    matches!(
        state,
        CompactToolCallState::InputStreaming | CompactToolCallState::InputAvailable
    )
}

fn is_tool_call_finished_state(state: CompactToolCallState) -> bool {
    matches!(
        state,
        CompactToolCallState::OutputAvailable
            | CompactToolCallState::OutputError
            | CompactToolCallState::OutputDenied
    )
}

const fn tool_call_status_message_id(state: CompactToolCallState) -> &'static str {
    match state {
        CompactToolCallState::InputStreaming => "chat.toolCall.status.pending",
        CompactToolCallState::InputAvailable => "chat.toolCall.status.running",
        CompactToolCallState::OutputAvailable => "chat.toolCall.status.completed",
        CompactToolCallState::OutputError => "chat.toolCall.status.failed",
        CompactToolCallState::OutputDenied => "chat.toolCall.status.denied",
    }
}

/// `value.trim().replace(/\s+/g, " ")`.
fn normalize_display_text(value: &str) -> String {
    value
        .split(is_js_whitespace)
        .filter(|part| !part.is_empty())
        .collect::<Vec<_>>()
        .join(" ")
}

fn count_lines(value: &str) -> u64 {
    if value.is_empty() {
        return 0;
    }
    let mut count = 1 + value.bytes().filter(|&byte| byte == b'\n').count() as u64;
    if value.ends_with('\n') {
        count -= 1;
    }
    count
}

fn read_first_string_field<'a>(value: &'a Map<String, Value>, keys: &[&str]) -> Option<&'a str> {
    keys.iter().find_map(|key| match value.get(*key) {
        Some(Value::String(candidate)) => Some(candidate.as_str()),
        _ => None,
    })
}

const BEFORE_KEYS: [&str; 4] = ["old_string", "oldString", "oldText", "before"];
const AFTER_KEYS: [&str; 5] = ["new_string", "newString", "newText", "after", "content"];

fn before_after(record: &Map<String, Value>) -> Option<(String, String)> {
    let before = read_first_string_field(record, &BEFORE_KEYS)?;
    let after = read_first_string_field(record, &AFTER_KEYS)?;
    Some((before.to_string(), after.to_string()))
}

fn extract_before_after_text(source: Option<&Value>) -> Option<(String, String)> {
    let Some(Value::Object(source)) = source else {
        return None;
    };
    if let Some(found) = before_after(source) {
        return Some(found);
    }
    if let Some(Value::Object(metadata)) = source.get("metadata")
        && let Some(Value::Object(file_diff)) = metadata.get("filediff")
        && let Some(found) = before_after(file_diff)
    {
        return Some(found);
    }
    if let Some(Value::Array(content_blocks)) = source.get("content") {
        for block in content_blocks {
            let Value::Object(block) = block else {
                continue;
            };
            if let Some(found) = before_after(block) {
                return Some(found);
            }
        }
    }
    None
}

/// `/(edit|patch|replace|multi.?edit)/i.test(kind)`; `multi.?edit` contains `edit`.
fn is_edit_kind(kind: &str) -> bool {
    let lower = kind.to_lowercase();
    lower.contains("edit") || lower.contains("patch") || lower.contains("replace")
}

fn get_change_stat(
    kind: &str,
    input: &Value,
    output: Option<&Value>,
    raw: Option<&Value>,
) -> Option<ToolCallChangeStat> {
    if !is_edit_kind(kind) {
        return None;
    }
    let (before, after) = extract_before_after_text(Some(input))
        .or_else(|| extract_before_after_text(output))
        .or_else(|| extract_before_after_text(raw))?;
    let removed = count_lines(&before);
    let added = count_lines(&after);
    if added == 0 && removed == 0 {
        return None;
    }
    Some(ToolCallChangeStat { added, removed })
}

fn get_input_summary(input: &Value) -> Option<String> {
    match input {
        Value::String(text) => {
            let summary = normalize_display_text(text);
            (!summary.is_empty()).then_some(summary)
        }
        Value::Object(record) => ["command", "path", "file_path", "filePath", "prompt"]
            .iter()
            .filter_map(|key| match record.get(*key) {
                Some(Value::String(candidate)) => Some(normalize_display_text(candidate)),
                _ => None,
            })
            .find(|summary| !summary.is_empty()),
        _ => None,
    }
}

/// `isCompactToolCallRunningState`.
pub fn is_compact_tool_call_running_state(state: &str) -> bool {
    CompactToolCallState::parse(state).is_some_and(is_tool_call_running_state)
}

/// `isCompactToolCallFinishedState`.
pub fn is_compact_tool_call_finished_state(state: &str) -> bool {
    CompactToolCallState::parse(state).is_some_and(is_tool_call_finished_state)
}

/// `getCompactToolCallStatusMessageId`.
pub fn get_compact_tool_call_status_message_id(state: &str, raw_status: Option<&str>) -> String {
    if raw_status == Some("stopped") {
        return "chat.toolCall.status.stopped".to_string();
    }
    CompactToolCallState::parse(state)
        .map_or("chat.toolCall.status.pending", tool_call_status_message_id)
        .to_string()
}

/// `getCompactToolCallSummary`.
pub fn get_compact_tool_call_summary(source: &ToolCallSummarySource) -> ToolCallSummary {
    let change_stat = get_change_stat(
        &source.kind,
        &source.input,
        source.output.as_ref(),
        source.raw.as_ref(),
    );
    let primary_text = source
        .title
        .as_deref()
        .map(normalize_display_text)
        .filter(|text| !text.is_empty())
        .unwrap_or_else(|| "tool".to_string());
    ToolCallSummary {
        primary_text,
        secondary_text: get_input_summary(&source.input),
        change_stat,
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn summary_reads_title_input_and_change_stat() {
        let summary = get_compact_tool_call_summary(&ToolCallSummarySource {
            title: Some("  Edit \n file ".to_string()),
            kind: "MultiEdit".to_string(),
            input: json!({"file_path": " a\tb ", "old_string": "x\ny\n", "new_string": "x"}),
            output: None,
            raw: None,
        });
        assert_eq!(summary.primary_text, "Edit file");
        assert_eq!(summary.secondary_text.as_deref(), Some("a b"));
        assert_eq!(
            summary.change_stat,
            Some(ToolCallChangeStat {
                added: 1,
                removed: 2
            })
        );
        let nested = get_compact_tool_call_summary(&ToolCallSummarySource {
            title: None,
            kind: "apply_patch".to_string(),
            input: json!("  "),
            output: Some(json!({"metadata": {"filediff": {"before": "", "after": "a\nb"}}})),
            raw: None,
        });
        assert_eq!(nested.primary_text, "tool");
        assert_eq!(nested.secondary_text, None);
        assert_eq!(
            nested.change_stat,
            Some(ToolCallChangeStat {
                added: 2,
                removed: 0
            })
        );
        let read = get_compact_tool_call_summary(&ToolCallSummarySource {
            title: Some("Read".to_string()),
            kind: "read".to_string(),
            input: json!({"command": " ", "path": "/p"}),
            output: None,
            raw: None,
        });
        assert_eq!(read.secondary_text.as_deref(), Some("/p"));
        assert_eq!(read.change_stat, None);
    }

    #[test]
    fn states_and_message_ids() {
        assert!(is_compact_tool_call_running_state("input-streaming"));
        assert!(!is_compact_tool_call_running_state("output-error"));
        assert!(is_compact_tool_call_finished_state("output-denied"));
        assert!(!is_compact_tool_call_finished_state("bogus"));
        assert_eq!(
            get_compact_tool_call_status_message_id("output-error", None),
            "chat.toolCall.status.failed"
        );
        assert_eq!(
            get_compact_tool_call_status_message_id("output-error", Some("stopped")),
            "chat.toolCall.status.stopped"
        );
        assert_eq!(
            get_compact_tool_call_status_message_id("bogus", None),
            "chat.toolCall.status.pending"
        );
    }
}
