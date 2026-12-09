//! Port of `apps/zcode-cli/packages/core/src/session-context/parts.ts` (104 lines): the text a
//! stored message part contributes to a session context, and the part deduplication.
//!
//! Deviation from one to one: `"input" in part.state` holds for every tool state of the
//! contracts (each carries `input`), so the input line is always written, as in the original.

use std::collections::HashMap;
use std::sync::OnceLock;

use zc_contracts::interfaces::session_store_port::{
    FilePart, FilePartSource, MessagePart, ToolPart, ToolState,
};
use zc_regex::JsRegex;

use super::utils::{safe_json, truncate_text};

/// `SYSTEM_REMINDER_PATTERN`.
fn system_reminder_pattern() -> &'static JsRegex {
    static PATTERN: OnceLock<JsRegex> = OnceLock::new();
    PATTERN.get_or_init(|| {
        JsRegex::new(r"<\/?system-reminder\b", "i")
            .expect("the original's pattern is a valid regular expression")
    })
}

const TOOL_INPUT_PREVIEW_CHARS: usize = 900;
const TOOL_OUTPUT_PREVIEW_CHARS: usize = 1600;
const TEXT_PART_PREVIEW_CHARS: usize = 3000;
const FILE_PREVIEW_CHARS: usize = 1600;

const SKIPPED_SYNTHETIC_TEXT_SOURCES: [&str; 11] = [
    "background_task",
    "subagent_message",
    "diagnostics",
    "goal_state_change",
    "hook_context",
    "memory_update",
    "model_anomaly",
    "queued_system_notification",
    "relevant_memory",
    "runtime_mode",
    "todo_reminder",
];

/// `formatPartForContext(part)`: the part's context text, `None` for a part left out.
pub fn format_part_for_context(part: &MessagePart) -> Option<String> {
    match part {
        MessagePart::Text(part) => {
            if part.ignored == Some(true) {
                return None;
            }
            if system_reminder_pattern().is_match(&part.text) {
                return None;
            }
            if part.synthetic == Some(true)
                && should_skip_synthetic_text_part(
                    part.metadata
                        .as_ref()
                        .and_then(|metadata| metadata.get("source")),
                )
            {
                return None;
            }
            Some(truncate_text(&part.text, TEXT_PART_PREVIEW_CHARS))
        }
        MessagePart::File(part) => Some(format_file_part(part)),
        MessagePart::Agent(part) => Some(format!("[Selected agent: {}]", part.name)),
        MessagePart::Subtask(part) => {
            let lines: Vec<String> = [
                Some(format!("[Subtask: {}]", part.description)),
                part.command
                    .as_ref()
                    .filter(|command| !command.is_empty())
                    .map(|command| format!("command: {command}")),
                Some(format!(
                    "prompt: {}",
                    truncate_text(&part.prompt, TEXT_PART_PREVIEW_CHARS)
                )),
            ]
            .into_iter()
            .flatten()
            .filter(|line| !line.is_empty())
            .collect();
            Some(lines.join("\n"))
        }
        MessagePart::Tool(part) => Some(format_tool_part(part)),
        MessagePart::Patch(part) => Some(format!("Patch files: {}", part.files.join(", "))),
        MessagePart::Compaction(part) => part.timeline_text.clone().or_else(|| part.reason.clone()),
        MessagePart::Retry(part) => Some(format!("Retry {}: {}", part.attempt, part.error.name)),
        MessagePart::StepFinish(part) => Some(format!("Step finished: {}", part.reason)),
        MessagePart::Reasoning(_)
        | MessagePart::Snapshot(_)
        | MessagePart::StepStart(_)
        | MessagePart::Timeline(_) => None,
    }
}

/// `dedupeParts(parts)`: one part per id, at the place of the id's first part, holding its
/// last part (a `Map` built from the list).
pub fn dedupe_parts(parts: Vec<MessagePart>) -> Vec<MessagePart> {
    let mut index_by_id: HashMap<String, usize> = HashMap::new();
    let mut deduped: Vec<MessagePart> = Vec::new();
    for part in parts {
        let id = part.ids().0.clone();
        match index_by_id.get(&id) {
            Some(&index) => deduped[index] = part,
            None => {
                index_by_id.insert(id, deduped.len());
                deduped.push(part);
            }
        }
    }
    deduped
}

fn should_skip_synthetic_text_part(source: Option<&serde_json::Value>) -> bool {
    source
        .and_then(serde_json::Value::as_str)
        .is_some_and(|source| SKIPPED_SYNTHETIC_TEXT_SOURCES.contains(&source))
}

fn format_file_part(part: &FilePart) -> String {
    let path = file_source_path(part);
    let preview = part
        .metadata
        .as_ref()
        .and_then(|metadata| metadata.preview.as_ref())
        .and_then(|preview| preview.text.clone())
        .or_else(|| {
            part.source
                .as_ref()
                .map(|source| source_text(source).to_string())
        });
    let header = [
        Some("File attachment".to_string()),
        part.filename
            .as_ref()
            .filter(|filename| !filename.is_empty())
            .map(|filename| format!("filename={filename}")),
        Some(format!("mime={}", part.mime)),
        path.filter(|path| !path.is_empty())
            .map(|path| format!("path={path}")),
    ]
    .into_iter()
    .flatten()
    .collect::<Vec<_>>()
    .join(" ");

    match preview.filter(|preview| !preview.is_empty()) {
        None => header,
        Some(preview) => [header, truncate_text(&preview, FILE_PREVIEW_CHARS)].join("\n"),
    }
}

/// `part.source.text.value`.
fn source_text(source: &FilePartSource) -> &str {
    match source {
        FilePartSource::File { text, .. }
        | FilePartSource::Symbol { text, .. }
        | FilePartSource::Resource { text, .. } => &text.value,
    }
}

fn file_source_path(part: &FilePart) -> Option<&str> {
    match part.source.as_ref()? {
        FilePartSource::Resource { uri, .. } => Some(uri),
        FilePartSource::File { path, .. } | FilePartSource::Symbol { path, .. } => Some(path),
    }
}

fn format_tool_part(part: &ToolPart) -> String {
    let (status, input) = match &part.state {
        ToolState::Pending(state) => ("pending", &state.input),
        ToolState::Running(state) => ("running", &state.input),
        ToolState::Completed(state) => ("completed", &state.input),
        ToolState::Error(state) => ("error", &state.input),
    };
    let mut lines = vec![format!("Tool {} {status}", part.tool)];
    let input = serde_json::Value::Object(input.clone());
    lines.push(format!(
        "input: {}",
        truncate_text(
            &safe_json(Some(&input)).unwrap_or_default(),
            TOOL_INPUT_PREVIEW_CHARS
        )
    ));
    match &part.state {
        ToolState::Completed(state) => lines.push(format!(
            "output: {}",
            truncate_text(&state.output, TOOL_OUTPUT_PREVIEW_CHARS)
        )),
        ToolState::Error(state) => lines.push(format!(
            "error: {}",
            truncate_text(&state.error, TOOL_OUTPUT_PREVIEW_CHARS)
        )),
        ToolState::Pending(state) => lines.push(format!(
            "raw: {}",
            truncate_text(&state.raw, TOOL_INPUT_PREVIEW_CHARS)
        )),
        ToolState::Running(_) => {}
    }
    lines.join("\n")
}

#[cfg(test)]
mod tests {
    //! Expected values pinned by `lanes/t8/step24_probe.ts` against the original; `CASES` is
    //! its JSON line verbatim (label, part, result).
    use super::*;
    use serde_json::{Value, json};

    const CASES: &str = r#"[["text",{"id":"p1","messageID":"m","sessionID":"s","type":"text","text":"hello"},"hello"],["text_ignored",{"id":"p2","messageID":"m","sessionID":"s","type":"text","ignored":true,"text":"x"},null],["text_reminder",{"id":"p3","messageID":"m","sessionID":"s","type":"text","text":"a </System-Reminder> b"},null],["text_reminder_word",{"id":"p3b","messageID":"m","sessionID":"s","type":"text","text":"<system-reminders>"},"<system-reminders>"],["text_synth_skip",{"id":"p4","messageID":"m","sessionID":"s","type":"text","metadata":{"source":"todo_reminder"},"synthetic":true,"text":"x"},null],["text_synth_keep",{"id":"p5","messageID":"m","sessionID":"s","type":"text","metadata":{"source":"other"},"synthetic":true,"text":"kept"},"kept"],["file_plain",{"id":"p7","messageID":"m","sessionID":"s","type":"file","mime":"image/png","url":"u"},"File attachment mime=image/png"],["file_full",{"id":"p8","messageID":"m","sessionID":"s","type":"file","filename":"a.txt","mime":"text/plain","source":{"path":"/w/a.txt","text":{"end":1,"start":0,"value":"src text"},"type":"file"},"url":"u"},"File attachment filename=a.txt mime=text/plain path=/w/a.txt\nsrc text"],["file_preview",{"id":"p9","messageID":"m","sessionID":"s","type":"file","filename":"","metadata":{"preview":{"text":"preview text"}},"mime":"text/plain","source":{"clientName":"c","text":{"end":0,"start":0,"value":"v"},"type":"resource","uri":"res://x"},"url":"u"},"File attachment mime=text/plain path=res://x\npreview text"],["file_empty_value",{"id":"p10","messageID":"m","sessionID":"s","type":"file","mime":"text/plain","source":{"path":"","text":{"end":0,"start":0,"value":""},"type":"file"},"url":"u"},"File attachment mime=text/plain"],["agent",{"id":"p11","messageID":"m","sessionID":"s","type":"agent","name":"Explore"},"[Selected agent: Explore]"],["subtask",{"id":"p12","messageID":"m","sessionID":"s","type":"subtask","agent":"a","command":"","description":"Do it","prompt":"go"},"[Subtask: Do it]\nprompt: go"],["subtask_cmd",{"id":"p13","messageID":"m","sessionID":"s","type":"subtask","agent":"a","command":"/x","description":"D","prompt":"p"},"[Subtask: D]\ncommand: /x\nprompt: p"],["tool_pending",{"id":"p14","messageID":"m","sessionID":"s","type":"tool","callID":"c","state":{"input":{"a":1},"raw":"{\"a\":1","status":"pending"},"tool":"Read"},"Tool Read pending\ninput: {\"a\":1}\nraw: {\"a\":1"],["tool_running",{"id":"p15","messageID":"m","sessionID":"s","type":"tool","callID":"c","state":{"input":{},"status":"running","time":{"start":1}},"tool":"Bash"},"Tool Bash running\ninput: {}"],["tool_done",{"id":"p16","messageID":"m","sessionID":"s","type":"tool","callID":"c","state":{"input":{"q":"z"},"metadata":{},"output":"out","status":"completed","time":{"end":2,"start":1},"title":"t"},"tool":"Grep"},"Tool Grep completed\ninput: {\"q\":\"z\"}\noutput: out"],["tool_error",{"id":"p17","messageID":"m","sessionID":"s","type":"tool","callID":"c","state":{"error":"bad","input":{},"status":"error","time":{"end":2,"start":1}},"tool":"Edit"},"Tool Edit error\ninput: {}\nerror: bad"],["patch",{"id":"p18","messageID":"m","sessionID":"s","type":"patch","files":["a","b"],"hash":"h"},"Patch files: a, b"],["compaction_text",{"id":"p19","messageID":"m","sessionID":"s","type":"compaction","auto":true,"reason":"r","timelineText":""},""],["compaction_reason",{"id":"p20","messageID":"m","sessionID":"s","type":"compaction","auto":true,"reason":"why"},"why"],["compaction_none",{"id":"p21","messageID":"m","sessionID":"s","type":"compaction","auto":false},null],["retry",{"id":"p22","messageID":"m","sessionID":"s","type":"retry","attempt":2,"error":{"name":"APIError"},"time":{"created":1}},"Retry 2: APIError"],["reasoning",{"id":"p23","messageID":"m","sessionID":"s","type":"reasoning","text":"t","time":{"start":1}},null]]"#;

    fn part(value: Value) -> MessagePart {
        serde_json::from_value(value).expect("message part")
    }

    #[test]
    fn format_part_for_context_matches_the_original() {
        let cases: Vec<(String, Value, Option<String>)> =
            serde_json::from_str(CASES).expect("cases");
        assert_eq!(cases.len(), 23);
        for (label, value, want) in cases {
            assert_eq!(format_part_for_context(&part(value)), want, "{label}");
        }
        let long = format_part_for_context(&part(json!({"id": "p6", "messageID": "m",
            "sessionID": "s", "type": "text", "text": "y".repeat(3005)})))
        .expect("text");
        assert_eq!(long.encode_utf16().count(), 2997);
        assert_eq!(long.find('\n'), Some(2982));
        assert!(long.ends_with("y\n...[truncated]"));
    }

    #[test]
    fn dedupe_parts_matches_the_original() {
        let text = |id: &str, text: &str| {
            part(
                json!({"id": id, "messageID": "m", "sessionID": "s", "type": "text",
                "text": text}),
            )
        };
        let got: Vec<String> = dedupe_parts(vec![text("a", "1"), text("b", "2"), text("a", "3")])
            .into_iter()
            .map(|part| match part {
                MessagePart::Text(part) => format!("{}{}", part.id, part.text),
                _ => String::new(),
            })
            .collect();
        assert_eq!(got, vec!["a3", "b2"]);
    }
}
