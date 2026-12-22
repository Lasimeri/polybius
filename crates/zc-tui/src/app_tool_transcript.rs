//! Port of `apps/zcode-cli/packages/tui/src/app-tool-transcript.ts`: how a tool call becomes a
//! transcript part (its title and input summary rows) and how tool parts are inserted into and
//! updated in the message list.
//!
//! `applyToolTranscriptEvent` (the session event dispatcher) is [`apply_tool_transcript_event`]
//! over [`crate::app_events::SessionEventHandlers`]; the chat screen of the port also feeds the
//! same transitions from its own agent loop through [`upsert_tool_part`] and
//! [`update_or_append_tool_part`]. `formatFileDiffDisplay` is in `app_tool_diff_display`.

use serde_json::{Map, Value};
use zc_json::number::to_js_string;
use zc_regex::JsRegex;

use crate::app_model::{Message, MessageRole, ToolPartStatus, ToolTranscriptPart, TranscriptPart};
use crate::app_terminal_width::truncate_display;
use crate::app_tool_path_display::format_tool_file_path;

const MAX_DETAIL_LINES: usize = 4;
const MAX_DETAIL_WIDTH: usize = 100;
const LARGE_TEXT_KEYS: [&str; 3] = ["content", "old_string", "new_string"];

/// A tool input as the transcript shows it: summary rows and an optional title.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ToolTranscriptInputProjection {
    /// The summary rows.
    pub detail_lines: Vec<String>,
    /// The title (`Read src/a.rs`).
    pub title: Option<String>,
}

/// The summary rows of a tool input.
pub fn summarize_tool_input(tool_name: &str, input: &Value) -> Vec<String> {
    build_tool_transcript_projection(tool_name, input, None).detail_lines
}

/// The title and summary rows of a tool call.
pub fn build_tool_transcript_projection(
    tool_name: &str,
    input: &Value,
    workspace_directory: Option<&str>,
) -> ToolTranscriptInputProjection {
    let empty = Map::new();
    let record = input.as_object().unwrap_or(&empty);
    let rows = |detail_lines: Vec<String>| ToolTranscriptInputProjection {
        detail_lines,
        title: None,
    };
    match tool_name.to_lowercase().as_str() {
        "bash" => rows(bash_details(record)),
        "read" => file_title_details("Read", record, workspace_directory),
        "write" => rows(file_mutation_details(record)),
        "edit" => file_title_details("Edit", record, workspace_directory),
        "grep" => rows(grep_details(record)),
        "glob" => rows(compact_lines(vec![
            field_line(record, "pattern"),
            field_line(record, "path"),
        ])),
        "webfetch" => rows(compact_lines(vec![
            field_line(record, "url"),
            preview_line(record, "prompt"),
        ])),
        "todowrite" => rows(todo_write_details(record)),
        "todoread" => rows(vec!["todos: read current state".to_string()]),
        "agent" => rows(agent_details(record)),
        "skill" => rows(compact_lines(vec![
            field_line(record, "name"),
            field_line(record, "args"),
        ])),
        _ => rows(generic_input_details(record)),
    }
}

/// Merges `part` into the tool part with the same call id; without one it goes into the message
/// `assistant_message_id` names, else onto the last agent message when that one has parts or is
/// empty, else into a new agent message.
pub fn upsert_tool_part(
    messages: &mut Vec<Message>,
    part: ToolTranscriptPart,
    assistant_message_id: Option<&str>,
) {
    for message in messages.iter_mut() {
        let Some(parts) = message.parts.as_mut() else {
            continue;
        };
        if let Some(existing) = parts.iter_mut().find_map(|item| match item {
            TranscriptPart::Tool(tool) if tool.tool_call_id == part.tool_call_id => Some(tool),
            _ => None,
        }) {
            **existing = part;
            return;
        }
    }
    if let Some(id) = assistant_message_id {
        if let Some(message) = messages
            .iter_mut()
            .find(|message| message.id.as_deref() == Some(id))
        {
            message
                .parts
                .get_or_insert_with(Vec::new)
                .push(TranscriptPart::Tool(Box::new(part)));
            message.stream_projected = Some(true);
            return;
        }
        messages.push(Message {
            content: String::new(),
            id: Some(id.to_string()),
            parts: Some(vec![TranscriptPart::Tool(Box::new(part))]),
            role: MessageRole::Agent,
            stream_projected: Some(true),
            streaming: Some(true),
            timeline: None,
        });
        return;
    }
    if let Some(last) = messages.last_mut()
        && last.role == MessageRole::Agent
        && (last.parts.is_some() || last.content.is_empty())
    {
        last.parts
            .get_or_insert_with(Vec::new)
            .push(TranscriptPart::Tool(Box::new(part)));
        return;
    }
    messages.push(Message {
        content: String::new(),
        id: None,
        parts: Some(vec![TranscriptPart::Tool(Box::new(part))]),
        role: MessageRole::Agent,
        stream_projected: None,
        streaming: None,
        timeline: None,
    });
}

/// `upsertToolPart` with the original's semantics for a scheduled part: an existing part with the
/// same call id takes the new part's keys (`{ ...item, ...part }`: detail lines, status, title,
/// even when absent, call id and tool name) and keeps its own `error`, `output` and
/// `resultDisplay`, which a scheduled part does not carry. Without such a part it inserts like
/// [`upsert_tool_part`].
pub fn upsert_scheduled_tool_part(
    messages: &mut Vec<Message>,
    part: ToolTranscriptPart,
    assistant_message_id: Option<&str>,
) {
    for message in messages.iter_mut() {
        let Some(parts) = message.parts.as_mut() else {
            continue;
        };
        if let Some(existing) = parts.iter_mut().find_map(|item| match item {
            TranscriptPart::Tool(tool) if tool.tool_call_id == part.tool_call_id => Some(tool),
            _ => None,
        }) {
            existing.detail_lines = part.detail_lines;
            existing.status = part.status;
            existing.title = part.title;
            existing.tool_call_id = part.tool_call_id;
            existing.tool_name = part.tool_name;
            return;
        }
    }
    upsert_tool_part(messages, part, assistant_message_id);
}

/// What an update changes on a tool part.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ToolPartPatch {
    /// The new status.
    pub status: Option<ToolPartStatus>,
    /// The error.
    pub error: Option<String>,
    /// The output text.
    pub output: Option<String>,
    /// The result display.
    pub result_display: Option<crate::app_model::ToolResultDisplay>,
}

/// Applies `patch` to the tool part of `tool_call_id`; without one a part is appended (status
/// `pending` unless the patch sets one).
pub fn update_or_append_tool_part(
    messages: &mut Vec<Message>,
    tool_call_id: &str,
    tool_name: &str,
    patch: ToolPartPatch,
    assistant_message_id: Option<&str>,
) {
    for message in messages.iter_mut() {
        let Some(parts) = message.parts.as_mut() else {
            continue;
        };
        if let Some(existing) = parts.iter_mut().find_map(|item| match item {
            TranscriptPart::Tool(tool) if tool.tool_call_id == tool_call_id => Some(tool),
            _ => None,
        }) {
            existing.tool_name = tool_name.to_string();
            apply_patch(existing, patch);
            return;
        }
    }
    let mut part = ToolTranscriptPart {
        detail_lines: Vec::new(),
        error: None,
        output: None,
        result_display: None,
        status: patch.status.unwrap_or(ToolPartStatus::Pending),
        title: None,
        tool_call_id: tool_call_id.to_string(),
        tool_name: tool_name.to_string(),
    };
    part.error = patch.error;
    part.result_display = patch.result_display;
    upsert_tool_part(messages, part, assistant_message_id);
}

/// Applies a patch to one part.
pub fn apply_patch(part: &mut ToolTranscriptPart, patch: ToolPartPatch) {
    if let Some(status) = patch.status {
        part.status = status;
    }
    if patch.error.is_some() {
        part.error = patch.error;
    }
    if patch.output.is_some() {
        part.output = patch.output;
    }
    if patch.result_display.is_some() {
        part.result_display = patch.result_display;
    }
}

fn bash_details(record: &Map<String, Value>) -> Vec<String> {
    let empty = Map::new();
    let argv = record
        .get("argv")
        .and_then(Value::as_object)
        .unwrap_or(&empty);
    let argv_file = string_field(argv, "file");
    let argv_args = string_array_field(argv, "args");
    let argv_line = argv_file.map(|file| {
        let mut words = vec![file.to_string()];
        words.extend(argv_args);
        format!("argv: {}", preview_text(&words.join(" ")))
    });
    compact_lines(vec![
        field_line(record, "command"),
        field_line(record, "cwd"),
        argv_line,
        field_line(record, "timeout"),
        (record.get("run_in_background") == Some(&Value::Bool(true)))
            .then(|| "background: true".to_string()),
        bash_env_line(record),
    ])
}

fn file_title_details(
    verb: &str,
    record: &Map<String, Value>,
    workspace_directory: Option<&str>,
) -> ToolTranscriptInputProjection {
    // The path goes into the title; repeating file_path, replace_all and diff facts squeezed the
    // real change out of narrow terminals.
    let display_path =
        format_tool_file_path(string_field(record, "file_path"), workspace_directory);
    ToolTranscriptInputProjection {
        detail_lines: compact_lines(vec![
            field_line(record, "offset"),
            field_line(record, "limit"),
            field_line(record, "pages"),
        ]),
        title: display_path.map(|path| format!("{verb} {path}")),
    }
}

fn file_mutation_details(record: &Map<String, Value>) -> Vec<String> {
    compact_lines(vec![
        field_line(record, "file_path"),
        field_line(record, "offset"),
        field_line(record, "limit"),
        field_line(record, "pages"),
        field_line(record, "replace_all"),
    ])
}

fn grep_details(record: &Map<String, Value>) -> Vec<String> {
    compact_lines(vec![
        field_line(record, "pattern"),
        field_line(record, "path"),
        field_line(record, "glob"),
        combined_line(
            record,
            "mode",
            &["output_mode", "type", "head_limit", "offset"],
        ),
    ])
}

fn todo_write_details(record: &Map<String, Value>) -> Vec<String> {
    let empty = Map::new();
    let todos: Vec<&Map<String, Value>> = record
        .get("todos")
        .and_then(Value::as_array)
        .map(|todos| {
            todos
                .iter()
                .map(|todo| todo.as_object().unwrap_or(&empty))
                .collect()
        })
        .unwrap_or_default();
    let in_progress = todos
        .iter()
        .find(|todo| string_field(todo, "status") == Some("in_progress"));
    compact_lines(vec![
        Some(format!("todos: {}", todos.len())),
        in_progress.map(|todo| {
            format!(
                "in_progress: {}",
                preview_text(string_field(todo, "content").unwrap_or(""))
            )
        }),
    ])
}

fn agent_details(record: &Map<String, Value>) -> Vec<String> {
    compact_lines(vec![
        field_line(record, "description"),
        field_line(record, "subagent_type"),
        (record.get("run_in_background") == Some(&Value::Bool(true)))
            .then(|| "background: true".to_string()),
        preview_line(record, "prompt"),
    ])
}

fn generic_input_details(record: &Map<String, Value>) -> Vec<String> {
    let mut lines = Vec::new();
    for (key, value) in zc_json::stringify::js_entries(record) {
        if lines.len() >= MAX_DETAIL_LINES {
            break;
        }
        lines.push(format!("{key}: {}", preview_value(key, value)));
    }
    lines
}

fn bash_env_line(record: &Map<String, Value>) -> Option<String> {
    let env = record.get("env").and_then(Value::as_object)?;
    if env.is_empty() {
        return None;
    }
    let set_names: Vec<&str> = env
        .get("set")
        .and_then(Value::as_object)
        .map(|set| set.keys().map(String::as_str).collect())
        .unwrap_or_default();
    let unset_names = string_array_field(env, "unset");
    let changes = compact_lines(vec![
        (!set_names.is_empty()).then(|| format!("set {}", set_names.join(","))),
        (!unset_names.is_empty()).then(|| format!("unset {}", unset_names.join(","))),
    ])
    .join("; ");
    (!changes.is_empty()).then(|| format!("env: {changes}"))
}

fn field_line(record: &Map<String, Value>, key: &str) -> Option<String> {
    let value = record.get(key)?;
    Some(format!("{key}: {}", preview_value(key, value)))
}

fn preview_line(record: &Map<String, Value>, key: &str) -> Option<String> {
    let value = string_field(record, key)?;
    Some(format!("{key}: {}", preview_text(value)))
}

fn combined_line(record: &Map<String, Value>, label: &str, keys: &[&str]) -> Option<String> {
    let fields: Vec<String> = keys
        .iter()
        .filter_map(|key| {
            record
                .get(*key)
                .map(|value| format!("{key}={}", preview_value(key, value)))
        })
        .collect();
    (!fields.is_empty()).then(|| format!("{label}: {}", fields.join(", ")))
}

fn compact_lines(lines: Vec<Option<String>>) -> Vec<String> {
    lines
        .into_iter()
        .flatten()
        .filter(|line| !line.is_empty())
        .map(|line| truncate_display(&line, MAX_DETAIL_WIDTH))
        .take(MAX_DETAIL_LINES)
        .collect()
}

fn preview_value(key: &str, value: &Value) -> String {
    let sensitive = JsRegex::new(
        "token|secret|password|api[_-]?key|authorization|credential|cookie",
        "i",
    )
    .expect("the sensitive key pattern is valid");
    if sensitive.is_match(key) {
        return "[redacted]".to_string();
    }
    match value {
        Value::String(text) => {
            if LARGE_TEXT_KEYS.contains(&key) {
                format!("[{} chars]", zc_json::utf16::len(text))
            } else {
                preview_text(text)
            }
        }
        Value::Number(number) => number
            .as_f64()
            .map_or_else(|| number.to_string(), to_js_string),
        Value::Bool(flag) => flag.to_string(),
        Value::Array(items) => format!("[{} items]", items.len()),
        Value::Object(map) => format!("{{{} keys}}", map.len()),
        Value::Null => "null".to_string(),
    }
}

fn preview_text(value: &str) -> String {
    let whitespace = JsRegex::new(r"\s+", "g").expect("the whitespace pattern is valid");
    let collapsed = whitespace.replace_all(value, " ");
    truncate_display(js_trim(&collapsed), MAX_DETAIL_WIDTH)
}

/// `String.prototype.trim` (JavaScript white space, which includes U+FEFF).
fn js_trim(value: &str) -> &str {
    value.trim_matches(zc_json::number::is_js_whitespace)
}

fn string_field<'a>(record: &'a Map<String, Value>, key: &str) -> Option<&'a str> {
    record
        .get(key)
        .and_then(Value::as_str)
        .filter(|text| !text.is_empty())
}

fn string_array_field(record: &Map<String, Value>, key: &str) -> Vec<String> {
    record
        .get(key)
        .and_then(Value::as_array)
        .map(|items| {
            items
                .iter()
                .filter_map(|item| item.as_str().map(str::to_string))
                .collect()
        })
        .unwrap_or_default()
}

/// `applyToolTranscriptEvent`: a `ToolCall*` session event as a tool part of the transcript
/// (scheduled: the part with its title and summary rows; started or progress: running; result:
/// completed with its file diff; error: failed with its message). The tool's name is remembered
/// by call id; the part goes into the assistant message the stream announced for the call.
///
/// A scheduled part whose call id already has a part is spread over that part
/// ([`upsert_scheduled_tool_part`]), keeping its `error`, `output` and `resultDisplay`, as the
/// original does (pinned by the recorded stream `rescheduled`).
pub fn apply_tool_transcript_event(
    event: &zc_contracts::events::session_events::SessionEvent,
    handlers: &mut dyn crate::app_events::SessionEventHandlers,
) {
    use crate::app_events::SetStateAction;
    use zc_contracts::events::session_events::SessionEventType;

    let payload = crate::state::as_record(&event.payload);
    let Some(tool_call_id) = crate::state::string_field(payload, "toolCallId") else {
        return;
    };
    let tool_call_id = tool_call_id.to_string();

    let tool_name = tool_name_from_payload(payload, handlers.tool_names_by_id());
    handlers
        .tool_names_by_id()
        .insert(tool_call_id.clone(), tool_name.clone());
    let assistant_message_id = handlers
        .assistant_message_ids_by_tool_call_id()
        .get(&tool_call_id)
        .cloned();

    let patch = match event.type_ {
        SessionEventType::ToolCallScheduled => {
            let input = payload.get("input").cloned().unwrap_or(Value::Null);
            let workspace_directory = handlers.workspace_directory();
            let projection = build_tool_transcript_projection(
                &tool_name,
                &input,
                workspace_directory.as_deref(),
            );
            let part = ToolTranscriptPart {
                detail_lines: projection.detail_lines,
                error: None,
                output: None,
                result_display: None,
                status: ToolPartStatus::Pending,
                title: projection.title,
                tool_call_id,
                tool_name,
            };
            handlers.set_messages(SetStateAction::Update(Box::new(move |mut current| {
                upsert_scheduled_tool_part(&mut current, part, assistant_message_id.as_deref());
                current
            })));
            return;
        }
        SessionEventType::ToolCallStarted | SessionEventType::ToolCallProgress => ToolPartPatch {
            status: Some(ToolPartStatus::Running),
            ..ToolPartPatch::default()
        },
        SessionEventType::ToolCallResult => ToolPartPatch {
            result_display: result_display_from_payload(payload),
            status: Some(ToolPartStatus::Completed),
            ..ToolPartPatch::default()
        },
        SessionEventType::ToolCallError => ToolPartPatch {
            error: Some(event_error_message(payload)),
            status: Some(ToolPartStatus::Failed),
            ..ToolPartPatch::default()
        },
        _ => return,
    };
    handlers.set_messages(SetStateAction::Update(Box::new(move |mut current| {
        update_or_append_tool_part(
            &mut current,
            &tool_call_id,
            &tool_name,
            patch,
            assistant_message_id.as_deref(),
        );
        current
    })));
}

fn result_display_from_payload(
    payload: &Map<String, Value>,
) -> Option<crate::app_model::ToolResultDisplay> {
    let result = crate::state::record_field(payload, "result");
    let display = crate::state::record_field(result, "display");
    if string_field(display, "kind") != Some("file_diff") {
        return None;
    }
    Some(crate::app_tool_diff_display::format_file_diff_display(
        display,
    ))
}

fn tool_name_from_payload(
    payload: &Map<String, Value>,
    tool_names_by_id: &std::collections::HashMap<String, String>,
) -> String {
    string_field(payload, "toolName")
        .or_else(|| {
            string_field(payload, "toolCallId")
                .and_then(|id| tool_names_by_id.get(id).map(String::as_str))
        })
        .unwrap_or("tool")
        .to_string()
}

fn event_error_message(payload: &Map<String, Value>) -> String {
    let error = crate::state::record_field(payload, "error");
    string_field(error, "message")
        .or_else(|| string_field(payload, "reason"))
        .unwrap_or("Tool failed")
        .to_string()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn read_and_edit_put_the_path_into_the_title() {
        let projection = build_tool_transcript_projection(
            "Read",
            &json!({"file_path": "/w/src/a.rs", "offset": 10, "limit": 5}),
            Some("/w"),
        );
        assert_eq!(projection.title.as_deref(), Some("Read src/a.rs"));
        assert_eq!(projection.detail_lines, ["offset: 10", "limit: 5"]);
        let edit =
            build_tool_transcript_projection("edit", &json!({"file_path": "/x/b"}), Some("/w"));
        assert_eq!(edit.title.as_deref(), Some("Edit /x/b"));
        assert!(edit.detail_lines.is_empty());
    }

    #[test]
    fn inputs_are_summarized_redacted_and_cut() {
        assert_eq!(
            summarize_tool_input(
                "Bash",
                &json!({"command": "ls   -la\n", "run_in_background": true, "env": {"set": {"A": "1"}, "unset": ["B"]}})
            ),
            ["command: ls -la", "background: true", "env: set A; unset B"]
        );
        assert_eq!(
            summarize_tool_input("Write", &json!({"file_path": "/a", "content": "hello"})),
            ["file_path: /a"]
        );
        assert_eq!(
            summarize_tool_input(
                "Other",
                &json!({"api_key": "x", "content": "abc", "n": 1.5, "list": [1, 2], "o": {"a": 1}, "f": false})
            ),
            [
                "api_key: [redacted]",
                "content: [3 chars]",
                "n: 1.5",
                "list: [2 items]"
            ]
        );
        assert_eq!(
            summarize_tool_input(
                "TodoWrite",
                &json!({"todos": [{"content": "a", "status": "pending"}, {"content": "do  it", "status": "in_progress"}]})
            ),
            ["todos: 2", "in_progress: do it"]
        );
        let long = "x".repeat(150);
        assert_eq!(
            summarize_tool_input("Glob", &json!({"pattern": long})),
            [format!("pattern: {}...", "x".repeat(88))]
        );
    }

    /// One call of every tool the chat screen offers and the edge cases of the generic summary;
    /// the expected title and rows are what the original printed under bun
    /// (lanes/t3/tool_transcript_probe.ts). A tool without a title is drawn as
    /// `Tool <name> <status>` by `app_tool_components`.
    #[test]
    fn every_tool_is_projected_as_the_original_projects_it() {
        let long = "word ".repeat(30);
        let x150 = "x".repeat(150);
        let cases = [
            (
                "Bash",
                json!({"command": "ls   -la\n  /w", "description": "List files", "timeout": 5000, "run_in_background": true, "env": {"set": {"A": "1", "B": "2"}, "unset": ["C"]}}),
                json!([
                    null,
                    [
                        "command: ls -la /w",
                        "timeout: 5000",
                        "background: true",
                        "env: set A,B; unset C"
                    ]
                ]),
            ),
            (
                "Bash",
                json!({"command": "echo hi", "argv": {"file": "/bin/echo", "args": ["a", "b"]}, "cwd": "/w/sub"}),
                json!([
                    null,
                    ["command: echo hi", "cwd: /w/sub", "argv: /bin/echo a b"]
                ]),
            ),
            (
                "Bash",
                json!({"description": "only a description"}),
                json!([null, []]),
            ),
            (
                "Read",
                json!({"file_path": "/w/src/a.rs", "offset": 10, "limit": 20}),
                json!(["Read src/a.rs", ["offset: 10", "limit: 20"]]),
            ),
            (
                "Read",
                json!({"file_path": "/elsewhere/b.txt", "pages": "1-2"}),
                json!(["Read /elsewhere/b.txt", ["pages: 1-2"]]),
            ),
            ("Read", json!({}), json!([null, []])),
            (
                "Write",
                json!({"file_path": "/w/new.txt", "content": "hello\nworld"}),
                json!([null, ["file_path: /w/new.txt"]]),
            ),
            (
                "Edit",
                json!({"file_path": "/w/src/a.rs", "old_string": "a", "new_string": "bb", "replace_all": true}),
                json!(["Edit src/a.rs", []]),
            ),
            (
                "Edit",
                json!({"file_path": "relative/c.rs", "old_string": "x", "new_string": "y"}),
                json!(["Edit relative/c.rs", []]),
            ),
            (
                "TodoWrite",
                json!({"todos": [{"content": "write   the\ntests", "status": "in_progress"}, {"content": "y", "status": "pending"}]}),
                json!([null, ["todos: 2", "in_progress: write the tests"]]),
            ),
            (
                "TodoWrite",
                json!({"todos": []}),
                json!([null, ["todos: 0"]]),
            ),
            (
                "TodoRead",
                json!({}),
                json!([null, ["todos: read current state"]]),
            ),
            (
                "AskUserQuestion",
                json!({"questions": [{"question": "Which?", "header": "Pick", "options": [{"label": "a", "description": "A"}], "multiSelect": false}]}),
                json!([null, ["questions: [1 items]"]]),
            ),
            (
                "Agent",
                json!({"description": "find things", "subagent_type": "general-purpose", "prompt": "search   the\n tree", "run_in_background": true}),
                json!([
                    null,
                    [
                        "description: find things",
                        "subagent_type: general-purpose",
                        "background: true",
                        "prompt: search the tree"
                    ]
                ]),
            ),
            (
                "Skill",
                json!({"name": "pdf", "args": "x y"}),
                json!([null, ["name: pdf", "args: x y"]]),
            ),
            (
                "WebFetch",
                json!({"url": "https://example.com/a", "prompt": "summarize\n  this"}),
                json!([
                    null,
                    ["url: https://example.com/a", "prompt: summarize this"]
                ]),
            ),
            ("EnterPlanMode", json!({}), json!([null, []])),
            (
                "ExitPlanMode",
                json!({"plan": "1. do\n2. done"}),
                json!([null, ["plan: 1. do 2. done"]]),
            ),
            (
                "ReadSessionContext",
                json!({"query": "earlier", "limit": 5}),
                json!([null, ["query: earlier", "limit: 5"]]),
            ),
            (
                "ReplyToChannel",
                json!({"text": "hello there", "channel": "c1"}),
                json!([null, ["text: hello there", "channel: c1"]]),
            ),
            (
                "SendMessage",
                json!({"to": "agent-1", "message": "hi", "api_key": "secret-value", "auth_token": "t"}),
                json!([
                    null,
                    [
                        "to: agent-1",
                        "message: hi",
                        "api_key: [redacted]",
                        "auth_token: [redacted]"
                    ]
                ]),
            ),
            (
                "TaskOutput",
                json!({"task_id": "t1", "block": true, "timeout": 1000}),
                json!([null, ["task_id: t1", "block: true", "timeout: 1000"]]),
            ),
            (
                "TaskStop",
                json!({"task_id": "t1"}),
                json!([null, ["task_id: t1"]]),
            ),
            (
                "Grep",
                json!({"pattern": "fn main", "path": "/w", "glob": "*.rs", "output_mode": "content", "head_limit": 5, "type": "rust"}),
                json!([
                    null,
                    [
                        "pattern: fn main",
                        "path: /w",
                        "glob: *.rs",
                        "mode: output_mode=content, type=rust, head_limit=5"
                    ]
                ]),
            ),
            (
                "Glob",
                json!({"pattern": "**/*.rs", "path": "/w/src"}),
                json!([null, ["pattern: **/*.rs", "path: /w/src"]]),
            ),
            (
                "Mystery",
                json!({"a": long, "b": [1, 2, 3], "c": {"x": 1, "y": 2}, "d": null, "e": true, "f": 2.5, "g": "more"}),
                json!([
                    null,
                    [
                        "a: word word word word word word word word word word word word word word word word word word word wo...",
                        "b: [3 items]",
                        "c: {2 keys}",
                        "d: null"
                    ]
                ]),
            ),
            (
                "Mystery",
                json!({"content": "abcdef", "old_string": x150, "password": 12}),
                json!([
                    null,
                    [
                        "content: [6 chars]",
                        "old_string: [150 chars]",
                        "password: [redacted]"
                    ]
                ]),
            ),
            ("Mystery", json!("not an object"), json!([null, []])),
        ];
        for (name, input, expected) in cases {
            let projection = build_tool_transcript_projection(name, &input, Some("/w"));
            assert_eq!(
                json!([projection.title, projection.detail_lines]),
                expected,
                "{name} {input}"
            );
        }
    }

    #[test]
    fn tool_parts_are_inserted_and_updated_in_place() {
        let mut messages = vec![Message {
            content: String::new(),
            id: None,
            parts: None,
            role: MessageRole::Agent,
            stream_projected: None,
            streaming: None,
            timeline: None,
        }];
        let part = ToolTranscriptPart {
            detail_lines: Vec::new(),
            error: None,
            output: None,
            result_display: None,
            status: ToolPartStatus::Pending,
            title: Some("Read a".to_string()),
            tool_call_id: "c1".to_string(),
            tool_name: "Read".to_string(),
        };
        upsert_tool_part(&mut messages, part, None);
        assert_eq!(messages.len(), 1);
        update_or_append_tool_part(
            &mut messages,
            "c1",
            "Read",
            ToolPartPatch {
                status: Some(ToolPartStatus::Failed),
                error: Some("File does not exist.".to_string()),
                ..ToolPartPatch::default()
            },
            None,
        );
        let Some(TranscriptPart::Tool(tool)) = messages[0].parts.as_ref().and_then(|p| p.first())
        else {
            panic!("the tool part is in the first message");
        };
        assert_eq!(tool.status, ToolPartStatus::Failed);
        assert_eq!(tool.title.as_deref(), Some("Read a"));
        update_or_append_tool_part(
            &mut messages,
            "c2",
            "Bash",
            ToolPartPatch::default(),
            Some("m9"),
        );
        assert_eq!(messages.len(), 2);
        assert_eq!(messages[1].id.as_deref(), Some("m9"));
    }
}
